// host.rs ----------------------------------------------------------------------------------------
//! In-process CPU-headless host service and versioned request/response transport for Fresco
//! inspection and Rube/Karst/Labyrinth job execution with bounded event replay and deduplication.

use crate::fresco::{EvalWorkspace, ExprRepos};
use crate::rube::{AndGate, Layout, ModuleId, SimEngine};
use crate::silo::{ Arr, ISortedPairs, Stash, USeg };
use std::collections::VecDeque;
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
    Failed,
}

/// Typed response emitted by the CPU-headless Trellis host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostResponse
{
    Pong { protocol_version: u16 },
    FrescoValue(f64),
    JobAccepted { job_id: u64, deduplicated: bool },
    JobSnapshot
    {
        job_id:         u64,
        state:          HostJobState,
        oldest_seq:     Option< u64>,
        missed_events:  u64,
        events:         Vec<(u64, String)>,
    },
    Cancelled { job_id: u64, acknowledged: bool },
    Rejected { reason: String },
}

//-------------------------------------------------------------------------------------------------

const K_REPLAY_LIMIT: usize = 64;

/// The worker and the host use the same lock to publish events and retire a job.
struct HostJobShared
{
    _State:     HostJobState,
    _Events:    VecDeque< ( u64, String)>,
}

impl HostJobShared
{
    // Commit a cycle and its completion together. Cancellation closes the stream.
    fn  Publish( &mut self, seq: u64, event: String, last: bool) -> bool
    {
        if self._State != HostJobState::Running {
            return false;
        }
        if self._Events.len() == K_REPLAY_LIMIT {
            self._Events.pop_front();
        }
        self._Events.push_back( ( seq, event));
        if last {
            self._State = HostJobState::Completed;
        }
        !last
    }

    // A repeated cancellation acknowledges the existing state without changing it
    fn  Cancel( &mut self) -> bool
    {
        if self._State == HostJobState::Running {
            self._State = HostJobState::Cancelled;
        }
        self._State == HostJobState::Cancelled
    }

    // The cursor names the last event already consumed, starting at zero
    fn  Snapshot( &self, jobId: u64, since: u64) -> HostResponse
    {
        let     oldest = self._Events.front().map( |entry| entry.0);
        let     missed = oldest.map_or( 0, |seq| ( seq - 1).saturating_sub( since));
        let     events = self._Events.iter().filter( |( seq, _)| *seq > since).cloned().collect();
        HostResponse::JobSnapshot {
            job_id:         jobId,
            state:          self._State,
            oldest_seq:     oldest,
            missed_events:  missed,
            events,
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Input retained for exact retry matching and the associated job ID.
struct CycleRequest
{
    cycles:     u32,
    jobId:      u64,
}

/// In-process CPU-headless host coordinating Fresco evaluation and async Rube jobs.
pub struct HeadlessHost
{
    _NextJobId:    u64,
    _DedupByReqId: Stash< ( u64, CycleRequest)>,
    _Jobs:         Stash< ( u64, Arc< Mutex< HostJobShared>>)>,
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
            _DedupByReqId: Stash::New(),
            _Jobs:         Stash::New(),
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
            HostRequest::RunRubeCycle { request_id, cycles } => self.StartCycles( request_id, cycles),
            HostRequest::PollJob { job_id, since_seq } => {
                self.WithJob( job_id, |job| job.Snapshot( job_id, since_seq))
            }
            HostRequest::CancelJob { job_id } => {
                self.WithJob( job_id, |job| HostResponse::Cancelled { job_id, acknowledged: job.Cancel() })
            }
        }
    }

    // Polling and cancellation see one consistent state and event window
    fn  WithJob( &self, id: u64, action: impl FnOnce( &mut HostJobShared) -> HostResponse) -> HostResponse
    {
        let Some( job) = self._Jobs.Value( &id) else {
            return HostResponse::Rejected { reason: format!( "Stale or unknown job handle {id}") };
        };
        let mut guard = job.lock().unwrap_or_else( std::sync::PoisonError::into_inner);
        action( &mut guard)
    }

    // Register a request only after a worker exists to deliver its result
    fn  StartCycles( &mut self, requestId: u64, cycles: u32) -> HostResponse
    {
        if let Some( previous) = self._DedupByReqId.Value( &requestId) {
            if previous.cycles != cycles {
                return HostResponse::Rejected {
                    reason: format!( "Request {requestId} already specifies {} cycles, received {cycles}", previous.cycles),
                };
            }
            return HostResponse::JobAccepted { job_id: previous.jobId, deduplicated: true };
        }
        if !( 1..=256).contains( &cycles) {
            return HostResponse::Rejected { reason: "Expected 1 to 256 cycles".into() };
        }
        let     jobId = self._NextJobId;
        let     job = Arc::new( Mutex::new( HostJobShared {
            _State:     HostJobState::Running,
            _Events:    VecDeque::with_capacity( K_REPLAY_LIMIT),
        }));
        let     worker = job.clone();
        let     launch = std::thread::Builder::new().name( format!( "trellis-host-job-{jobId}")).spawn( move || {
            let     run = std::panic::catch_unwind( || RunCycles( &worker, cycles));
            if run.is_err() {
                let mut guard = worker.lock().unwrap_or_else( std::sync::PoisonError::into_inner);
                if guard._State == HostJobState::Running {
                    guard._State = HostJobState::Failed;
                }
            }
        });
        if let Err( error) = launch {
            return HostResponse::Rejected { reason: format!( "Could not start cycle worker: {error}") };
        }
        self._NextJobId += 1;
        self._DedupByReqId.InsertKey( requestId, CycleRequest { cycles, jobId });
        self._Jobs.InsertKey( jobId, job);
        HostResponse::JobAccepted { job_id: jobId, deduplicated: false }
    }
}

//-------------------------------------------------------------------------------------------------

// Compute outside the shared lock. A cancelled job can discard at most one in-flight cycle.
fn  RunCycles( job: &Mutex< HostJobShared>, cycles: u32)
{
    let mut layout = Layout::New();
    let     top = layout.AddModule( "host_top", ModuleId::None(), &[], &[], crate::rube::module::KernelKind::None);
    let     gate = AndGate::WithParent( &mut layout, "host_top.and0", top);
    layout.SealModule( top);
    layout.Freeze();
    let mut engine = SimEngine::Create( &layout);
    USeg::FromLen( cycles).Span( |c| {
        engine.SetBool( gate.In1(), ( c & 1) == 1);
        engine.SetBool( gate.In2(), ( c & 2) == 2);
        engine.StepCycle();
        let     seq = c + 1;
        let     event = format!( "cycle={seq} out={}", engine.GetBool( gate.Out()));
        job.lock().unwrap().Publish( u64::from( seq), event, seq == cycles)
    });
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
