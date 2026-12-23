// host.rs ----------------------------------------------------------------------------------------
//! In-process CPU-headless host service and versioned request/response transport for Fresco
//! inspection and Rube/Karst/Labyrinth job execution with bounded event replay and deduplication.

use crate::fresco::{EvalWorkspace, ExprRepos};
use crate::heist::CancellationToken;
use crate::rube::{AndGate, Layout, ModuleId, SimEngine};
use crate::silo::Arr;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

pub const K_HOST_PROTOCOL_VERSION: u16 = 1;
const K_MAX_FRAME_PAYLOAD: usize = 4 * 1024 * 1024;

//-------------------------------------------------------------------------------------------------

/// Typed request sent to the CPU-headless Trellis host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostRequest
{
    Ping,
    InspectFresco { formula: String, x: f64 },
    RunRubeCycle { request_id: u64, cycles: u32 },
    PollJob { job_id: u64, since_seq: u64 },
    CancelJob { job_id: u64 },
}

/// Lifecycle state of a host-managed job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostJobState
{
    Running,
    Completed,
    Cancelled,
}

/// Typed response emitted by the CPU-headless Trellis host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostResponse
{
    Pong { protocol_version: u16 },
    FrescoValue(f64),
    JobAccepted { job_id: u64, deduplicated: bool },
    JobSnapshot { job_id: u64, state: HostJobState, events: Vec<(u64, String)> },
    Cancelled { job_id: u64, acknowledged: bool },
    Rejected { reason: String },
}

struct HostJobShared
{
    state:  HostJobState,
    events: VecDeque<(u64, String)>,
}

struct HostJobEntry
{
    shared: Arc<Mutex<HostJobShared>>,
    cancel: CancellationToken,
}

/// In-process CPU-headless host coordinating Fresco evaluation and async Rube jobs.
pub struct HeadlessHost
{
    _NextJobId:    u64,
    _MaxReplay:    usize,
    _DedupByReqId: HashMap<u64, u64>,
    _Jobs:         HashMap<u64, HostJobEntry>,
}

impl Default for HeadlessHost
{
    fn default() -> Self { return Self::New(); }
}

impl HeadlessHost
{
    // Construct HeadlessHost with bounded per-job event replay
    pub fn New() -> Self
    {
        return Self {
            _NextJobId:    1,
            _MaxReplay:    64,
            _DedupByReqId: HashMap::new(),
            _Jobs:         HashMap::new(),
        };
    }

    // Handle one typed host request
    pub fn Handle(&mut self, req: HostRequest) -> HostResponse
    {
        match req {
            HostRequest::Ping => {
                return HostResponse::Pong { protocol_version: K_HOST_PROTOCOL_VERSION };
            }
            HostRequest::InspectFresco { formula, x } => {
                let mut repos = ExprRepos::New();
                let x_id = repos.VarCreate("x".into(), true);
                let root = match repos.ParseExpr(&formula) {
                    Ok(id) => id,
                    Err(e) => return HostResponse::Rejected { reason: e.to_string() },
                };
                let mut ws = EvalWorkspace::New();
                let mut env = vec![0.0f64; x_id as usize + 1];
                env[x_id as usize] = x;
                return match ws.Evaluate(&repos, root, env.as_slice().into()) {
                    Ok(val) => HostResponse::FrescoValue(val),
                    Err(e) => HostResponse::Rejected { reason: e.to_string() },
                };
            }
            HostRequest::RunRubeCycle { request_id, cycles } => {
                if let Some(&existing) = self._DedupByReqId.get(&request_id) {
                    return HostResponse::JobAccepted { job_id: existing, deduplicated: true };
                }
                let job_id = self._NextJobId;
                self._NextJobId += 1;
                let cycles = cycles.clamp(1, 256);
                let max_replay = self._MaxReplay;
                let cancel = CancellationToken::New();
                let shared = Arc::new(Mutex::new(HostJobShared {
                    state:  HostJobState::Running,
                    events: VecDeque::with_capacity(max_replay),
                }));
                let shared_bg = Arc::clone(&shared);
                let cancel_bg = cancel.clone();
                let _ = std::thread::Builder::new()
                    .name(format!("trellis-host-job-{job_id}"))
                    .spawn(move || {
                        let mut layout = Layout::New();
                        let top = layout.AddModule("host_top", ModuleId::None(), &[], &[], crate::rube::module::KernelKind::None);
                        let gate = AndGate::WithParent(&mut layout, "host_top.and0", top);
                        layout.SealModule(top);
                        layout.Freeze();
                        let mut engine = SimEngine::Create(&layout);
                        for c in 0..cycles {
                            if cancel_bg.IsCancelled() {
                                if let Ok(mut guard) = shared_bg.lock() {
                                    guard.state = HostJobState::Cancelled;
                                }
                                return;
                            }
                            engine.SetBool(gate.In1(), (c & 1) == 1);
                            engine.SetBool(gate.In2(), (c & 2) == 2);
                            engine.StepCycle();
                            let out = engine.GetBool(gate.Out());
                            if let Ok(mut guard) = shared_bg.lock() {
                                if guard.events.len() >= max_replay {
                                    guard.events.pop_front();
                                }
                                guard.events.push_back((u64::from(c) + 1, format!("cycle={} out={}", c + 1, out)));
                            }
                        }
                        if let Ok(mut guard) = shared_bg.lock()
                            && guard.state == HostJobState::Running
                        {
                            guard.state = HostJobState::Completed;
                        }
                    });

                self._DedupByReqId.insert(request_id, job_id);
                self._Jobs.insert(job_id, HostJobEntry { shared, cancel });
                return HostResponse::JobAccepted { job_id, deduplicated: false };
            }
            HostRequest::PollJob { job_id, since_seq } => {
                let Some(entry) = self._Jobs.get(&job_id) else {
                    return HostResponse::Rejected { reason: format!("Stale or unknown job handle {job_id}") };
                };
                let Ok(guard) = entry.shared.lock() else {
                    return HostResponse::Rejected { reason: "Host job state lock poisoned".into() };
                };
                let events = guard.events.iter().filter(|(seq, _)| *seq > since_seq).cloned().collect();
                return HostResponse::JobSnapshot { job_id, state: guard.state, events };
            }
            HostRequest::CancelJob { job_id } => {
                let Some(entry) = self._Jobs.get(&job_id) else {
                    return HostResponse::Rejected { reason: format!("Stale or unknown job handle {job_id}") };
                };
                entry.cancel.Cancel();
                if let Ok(mut guard) = entry.shared.lock() {
                    guard.state = HostJobState::Cancelled;
                }
                return HostResponse::Cancelled { job_id, acknowledged: true };
            }
        }
    }
}

// Frame a host message with version header: [u16 version_le][u32 len_le][payload]
pub fn EncodeFrame(payload: &[u8]) -> Vec<u8>
{
    let mut out = Vec::with_capacity(6 + payload.len());
    out.extend_from_slice(&K_HOST_PROTOCOL_VERSION.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    return out;
}

// Decode a versioned host frame, rejecting mismatched protocol versions or truncated payloads
pub fn DecodeFrame(frame: Arr<'_, u8>) -> Result<&[u8], String>
{
    let bytes: &[u8] = frame.into();
    if bytes.len() < 6 {
        return Err("Truncated host frame header".into());
    }
    let version = u16::from_le_bytes([bytes[0], bytes[1]]);
    if version != K_HOST_PROTOCOL_VERSION {
        return Err(format!("Unsupported host protocol version {version}"));
    }
    let len = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]) as usize;
    if len > K_MAX_FRAME_PAYLOAD || bytes.len() < 6 + len {
        return Err("Truncated or oversized host frame payload".into());
    }
    return Ok(&bytes[6..6 + len]);
}

// Write one versioned frame to a blocking stream (TCP / named pipe)
pub fn WriteFrame(stream: &mut impl Write, payload: &[u8]) -> std::io::Result<()>
{
    let frame = EncodeFrame(payload);
    stream.write_all(&frame)?;
    return stream.flush();
}

// Read one versioned frame from a blocking stream (TCP / named pipe)
pub fn ReadFrame(stream: &mut impl Read) -> Result<Vec<u8>, String>
{
    let mut hdr = [0u8; 6];
    stream.read_exact(&mut hdr).map_err(|e| e.to_string())?;
    let version = u16::from_le_bytes([hdr[0], hdr[1]]);
    if version != K_HOST_PROTOCOL_VERSION {
        return Err(format!("Unsupported host protocol version {version}"));
    }
    let len = u32::from_le_bytes([hdr[2], hdr[3], hdr[4], hdr[5]]) as usize;
    if len > K_MAX_FRAME_PAYLOAD {
        return Err(format!("Oversized host frame payload ({len} bytes)"));
    }
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).map_err(|e| e.to_string())?;
    return Ok(payload);
}

//-------------------------------------------------------------------------------------------------
