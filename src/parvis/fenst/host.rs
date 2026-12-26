// host.rs ----------------------------------------------------------------------------------------
//! In-process CPU-headless host service and versioned request/response transport for Fresco
//! inspection and Rube/Karst/Labyrinth job execution with bounded event replay and deduplication.

use crate::fleck::{
    BoreProposal, CrankSlider, CrankSliderSample, GeometryAsset, SketchDocument, SketchExtrude,
    SketchHistory, Trajectory, WallReport,
};
use crate::fresco::{EvalWorkspace, ExprRepos};
use crate::series::AggregateSeries;
use crate::shelf::{ ShelfInput, ShelfRun };
use crate::traffic::{ RoadInput, RoadNetworkInput, RoadNetworkRun, RoadRun };
use crate::rube::{AndGate, Layout, ModuleId, SimEngine};
use crate::silo::{ Arr, ISortedPairs, Stash, USeg };
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

#[cfg( feature = "tests")]
mod _eval_tests;
#[cfg( feature = "tests")]
mod _tests;

pub const K_HOST_PROTOCOL_VERSION: u16 = 1;
const K_MAX_FRAME_PAYLOAD: usize = 4 * 1024 * 1024;

//-------------------------------------------------------------------------------------------------

/// Match the document, units and revision before reading a measurement or staging a change.
#[derive( Clone, Debug, PartialEq)]
pub struct WallRule
{
    pub model_id:   u64,
    pub revision:   u64,
    pub minimum:    f64,
    pub units:      String,
}

/// Typed request sent to the CPU-headless Trellis host.
#[derive(Debug, Clone, PartialEq)]
pub enum HostRequest
{
    Ping,
    InspectFresco { formula: String, x: f64 },
    InspectWalls( WallRule),
    PreviewBoreRadius { rule: WallRule, bore: u32, radius: f64 },
    ApplyBore { rule: WallRule, preview_id: u64 },
    UndoBore( WallRule),
    RunRoad( RoadInput),
    RunRoadNetwork( RoadNetworkInput),
    RunShelf( ShelfInput),
    EvalCrankSlider { crank_radius: f64, rod_length: f64, angle_rad: f64 },
    PairDistances { trajectory: Trajectory, atom_a: u32, atom_b: u32 },
    SeriesCoverage { series: AggregateSeries, observed: Vec< ( f64, f64)> },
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
    Walls( WallReport),
    Road( RoadRun),
    RoadNetwork( RoadNetworkRun),
    Shelf( ShelfRun),
    CrankSlider( CrankSliderSample),
    PairDistances( crate::silo::Buff< ( f64, f64)>),
    SeriesCoverage( f64),
    BorePreview {
        preview_id:     u64,
        base_revision:  u64,
        before:         WallReport,
        candidate:      WallReport,
        can_apply:      bool,
    },
    StaleModel { model_id: u64, revision: u64 },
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
const K_MAX_RETAINED_JOBS: u32 = 64;

/// The worker and the host use the same lock to publish events and retire a job.
struct HostJobShared
{
    _RequestId: u64,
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

/// Only the most recent preview can be approved. The reports sent to clients are copies.
struct PendingBore
{
    _Id:        u64,
    _Proposal:  BoreProposal,
    _Asset:     GeometryAsset,
}

/// The host keeps one validated model with the exact sketch used to generate it.
struct HostExtrusion
{
    _Id:        u64,
    _Sketch:    SketchDocument,
    _Asset:     GeometryAsset,
    _History:   SketchHistory,
    _Pending:   Option< PendingBore>,
}

impl HostExtrusion
{
    // Rebuild privately and bind the returned handle to the exact mesh and patch.
    fn  Preview( &mut self, minimum: f64, bore: u32, radius: f64, id: u64) -> Result< HostResponse, String>
    {
        self._Pending = None;
        let     model = self._Asset.Extrusion().unwrap();
        let     ( proposal, asset) = BoreProposal::Prepare( &self._Sketch, model, self._Id, minimum, bore, radius)?;
        let     response = HostResponse::BorePreview {
            preview_id: id, base_revision: model.Revision(), before: proposal.Before().clone(),
            candidate: proposal.After().clone(), can_apply: proposal.CanApply(),
        };
        self._Pending = Some( PendingBore { _Id: id, _Proposal: proposal, _Asset: asset });
        Ok( response)
    }

    // A successful approval publishes the checked asset and consumes its handle once.
    fn  Apply( &mut self, minimum: f64, id: u64) -> Result< HostResponse, String>
    {
        let     pending = self._Pending.as_ref().ok_or( "No bore preview is pending")?;
        if pending._Id != id || pending._Proposal.Before().minimum != minimum {
            return Err( "The preview or its wall rule changed".into());
        }
        pending._Proposal.Apply( &mut self._Sketch, &mut self._History)?;
        let     approved = self._Pending.take().unwrap();
        self._Asset = approved._Asset;
        Ok( HostResponse::Walls( approved._Proposal.After().clone()))
    }

    // Validate the inverse before consuming the history entry or replacing the published model.
    fn  Undo( &mut self, minimum: f64) -> Result< HostResponse, String>
    {
        let     draft = self._History.PreviewUndo( &self._Sketch)?;
        let     depth = self._Asset.Extrusion().unwrap().Depth();
        let     asset = SketchExtrude::ExtrudeDocument( &draft, depth)?;
        let     report = asset.Extrusion().unwrap().CheckWalls( self._Id, minimum)?;
        self._History.Undo( &mut self._Sketch)?;
        self._Pending = None;
        self._Asset = asset;
        Ok( HostResponse::Walls( report))
    }
}

//-------------------------------------------------------------------------------------------------

/// In-process CPU-headless host coordinating geometry, Fresco evaluation and async Rube jobs.
pub struct HeadlessHost
{
    _NextJobId:      u64,
    _MaxJobs:        u32,
    _Model:          Option< Box< HostExtrusion>>,
    _NextPreview:    u64,
    _DedupByReqId:   Stash< ( u64, CycleRequest)>,
    _Jobs:           Stash< ( u64, Arc< Mutex< HostJobShared>>)>,
}

impl Default for HeadlessHost
{
    fn default() -> Self { return Self::New(); }
}

impl HeadlessHost
{
    // Construct HeadlessHost with bounded per-job event replay and retained job history
    pub fn New() -> Self
    {
        return Self::WithJobLimit( K_MAX_RETAINED_JOBS);
    }

    // Bound job records and retry IDs together. A full host keeps all live handles.
    // Job IDs increase monotonically so an expired handle can never resolve to a newer job.
    pub fn  WithJobLimit( maxJobs: u32) -> Self
    {
        return Self {
            _NextJobId:    1,
            _MaxJobs:      maxJobs.max( 1),
            _Model:        None,
            _NextPreview:  1,
            _DedupByReqId: Stash::New(),
            _Jobs:         Stash::New(),
        };
    }

    // The caller supplies a session-unique model ID, such as the workbench sketch tab ID.
    // Keep the previous asset available until the replacement has passed extrusion checks.
    pub fn  OpenExtrusion( &mut self, modelId: u64, doc: SketchDocument, depth: f64) -> Result< (), String>
    {
        if self._Model.as_ref().is_some_and( |m| m._Id == modelId && doc.Revision() <= m._Sketch.Revision()) {
            return Err( "Expected a newer revision of the loaded model".into());
        }
        let     asset = SketchExtrude::ExtrudeDocument( &doc, depth)?;
        self._Model = Some( Box::new( HostExtrusion {
            _Id: modelId, _Sketch: doc, _Asset: asset, _History: SketchHistory::default(), _Pending: None,
        }));
        Ok(())
    }

    // Handle one typed host request
    pub fn Handle(&mut self, req: HostRequest) -> HostResponse
    {
        match req {
            HostRequest::Ping => {
                return HostResponse::Pong { protocol_version: K_HOST_PROTOCOL_VERSION };
            }
            HostRequest::InspectWalls( rule) => self.WithModel( rule, |m, minimum| {
                m._Asset.Extrusion().unwrap().CheckWalls( m._Id, minimum).map( HostResponse::Walls)
            }),
            HostRequest::PreviewBoreRadius { rule, bore, radius } => {
                let     id = self._NextPreview;
                self._NextPreview += 1;
                self.WithModel( rule, |m, minimum| m.Preview( minimum, bore, radius, id))
            }
            HostRequest::ApplyBore { rule, preview_id } =>
                self.WithModel( rule, |m, minimum| m.Apply( minimum, preview_id)),
            HostRequest::UndoBore( rule) => self.WithModel( rule, HostExtrusion::Undo),
            HostRequest::RunRoad( input) => RoadRun::Run( input).map( HostResponse::Road)
                .unwrap_or_else( |reason| HostResponse::Rejected { reason }),
            HostRequest::RunRoadNetwork( input) => RoadNetworkRun::Run( input).map( HostResponse::RoadNetwork)
                .unwrap_or_else( |reason| HostResponse::Rejected { reason }),
            HostRequest::RunShelf( input) => ShelfRun::Run( input).map( HostResponse::Shelf)
                .unwrap_or_else( |reason| HostResponse::Rejected { reason }),
            HostRequest::EvalCrankSlider { crank_radius, rod_length, angle_rad } => {
                CrankSlider::New( crank_radius, rod_length)
                    .and_then( |m| m.Eval( angle_rad))
                    .map( HostResponse::CrankSlider)
                    .unwrap_or_else( |reason| HostResponse::Rejected { reason })
            }
            HostRequest::PairDistances { trajectory, atom_a, atom_b } => {
                trajectory.PairDistanceSeries( atom_a, atom_b)
                    .map( HostResponse::PairDistances)
                    .unwrap_or_else( |reason| HostResponse::Rejected { reason })
            }
            HostRequest::SeriesCoverage { series, observed } => {
                series.Coverage( Arr::from( observed.as_slice()))
                    .map( HostResponse::SeriesCoverage)
                    .unwrap_or_else( |reason| HostResponse::Rejected { reason })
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

    // Reads, approvals and undo must address the same published revision and units.
    fn  WithModel( &mut self, rule: WallRule,
                   action: impl FnOnce( &mut HostExtrusion, f64) -> Result< HostResponse, String>) -> HostResponse
    {
        let Some( model) = self._Model.as_mut() else {
            return HostResponse::Rejected { reason: "No extrusion is open".into() };
        };
        let     revision = model._Sketch.Revision();
        if model._Id != rule.model_id || revision != rule.revision {
            return HostResponse::StaleModel { model_id: model._Id, revision };
        }
        if model._Sketch.Units() != rule.units {
            return HostResponse::Rejected { reason: format!( "Expected wall minimum in {}", model._Sketch.Units()) };
        }
        action( model, rule.minimum).unwrap_or_else( |reason| HostResponse::Rejected { reason })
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

    // Monotonic job IDs already put the sorted registry in submission order.
    fn  OldestFinished( &self) -> Option< ( u64, u64)>
    {
        let mut expired = None;
        self._Jobs.USeg().Span( |i| {
            let     ( id, job) = &self._Jobs[i];
            let     guard = job.lock().unwrap_or_else( std::sync::PoisonError::into_inner);
            if guard._State != HostJobState::Running
            {
                expired = Some( ( *id, guard._RequestId));
                return false;
            }
            true
        });
        expired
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
        let Some( nextId) = jobId.checked_add( 1) else {
            return HostResponse::Rejected { reason: "Job ID space exhausted".into() };
        };
        let     expired = if self._Jobs.Size() >= self._MaxJobs
        {
            let Some( entry) = self.OldestFinished() else {
                return HostResponse::Rejected { reason: "All job slots are running. Retry after completion.".into() };
            };
            Some( entry)
        }
        else
        {
            None
        };
        let     job = Arc::new( Mutex::new( HostJobShared {
            _RequestId: requestId,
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
        // A failed launch leaves both the previous result and its retry key available.
        if let Some( ( oldJob, oldRequest)) = expired
        {
            self._Jobs.RemoveKey( &oldJob);
            self._DedupByReqId.RemoveKey( &oldRequest);
        }
        self._NextJobId = nextId;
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
