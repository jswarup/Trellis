// sketch_job.rs ----------------------------------------------------------------------------------

//! Bounded background job execution for heavy sketch operations (extrude, revolve, wireframe, SVG, save).
use crate::fenst::geometry::GeometryAsset;
use crate::fenst::sketch::SketchDocument;
use crate::flux::FluxValue;
use crate::heist::Atelier;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

// Owned sketch snapshots and bounded background save/export/modeling jobs.

//-------------------------------------------------------------------------------------------------

/// Owned immutable snapshot of a sketch document for background processing.
#[derive(Clone, Debug)]
pub struct SketchDocumentSnapshot
{
    pub doc:      Arc<SketchDocument>,
    pub revision: u64,
    pub metadata: Option<FluxValue>,
    pub path:     Option<PathBuf>,
    pub title:    String,
}

impl SketchDocumentSnapshot
{
    // Construct SketchDocumentSnapshot
    pub fn New(
        doc: &SketchDocument,
        metadata: Option<&FluxValue>,
        path: Option<PathBuf>,
        title: String,
    ) -> Self
    {
        Self {
            doc:      Arc::new(doc.clone()),
            revision: doc.Revision(),
            metadata: metadata.cloned(),
            path,
            title,
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Read one document for the duration of a geometry operation. Only the
/// background caller needs to share the resulting asset across threads.
pub trait ISketchGeometry
{
    fn  Sketch( &self) -> &SketchDocument;

    // Project the workplane and entities with the same defaults in both paths
    fn  Wireframe( &self) -> Result< GeometryAsset, String>
    {
        crate::fleck::Sketch3dProjection::ProjectDocument( self.Sketch(), Default::default())
    }

    // Use the source document's units
    fn  Extrude( &self, depth: f64) -> Result< GeometryAsset, String>
    {
        crate::fleck::SketchExtrude::ExtrudeDocument( self.Sketch(), depth)
    }

    // Use one tessellation policy for both preview sources
    fn  Revolve( &self, axis: crate::fleck::RevolveAxis, angleDeg: f64) -> Result< GeometryAsset, String>
    {
        let     options = crate::fleck::SketchRevolveOptions { axis, angle_deg: angleDeg, segments: 36 };
        crate::fleck::SketchRevolve::RevolveDocument( self.Sketch(), options)
    }
}

//-------------------------------------------------------------------------------------------------
impl ISketchGeometry for SketchDocumentSnapshot
{
    fn  Sketch( &self) -> &SketchDocument { &self.doc }
}

//-------------------------------------------------------------------------------------------------
/// The immutable source and checked result travel together until the user accepts or closes the review.
#[derive( Debug)]
pub struct BoreReview
{
    pub source:     Arc< SketchDocument>,
    pub proposal:   crate::fleck::BoreProposal,
    pub asset:      Arc< GeometryAsset>,
}

//-------------------------------------------------------------------------------------------------

/// Kind of background job to execute.
#[derive(Clone, Debug)]
pub enum SketchJobKind
{
    Wireframe,
    Extrude(f64),
    PreviewBore {
        base:       Arc< GeometryAsset>,
        model_id:   u64,
        bore:       u32,
        radius:     f64,
        minimum:    f64,
    },
    Revolve
    {
        axis:      crate::fleck::RevolveAxis,
        angle_deg: f64,
    },
    ExportSvg(PathBuf),
    Save(PathBuf),
}

//-------------------------------------------------------------------------------------------------

impl SketchJobKind
{
    // Keep the worker activity and output history on the same revision
    pub(super) fn  Title( &self, snapshot: &SketchDocumentSnapshot) -> String
    {
        let     operation = match self {
            Self::Wireframe => "Wireframe",
            Self::Extrude( _) => "Extrude",
            Self::PreviewBore { .. } => "Review bore",
            Self::Revolve { .. } => "Revolve",
            Self::ExportSvg( _) => "Export SVG",
            Self::Save( _) => "Save sketch",
        };
        format!( "{operation} · {} · revision {}", snapshot.title, snapshot.revision)
    }
}

//-------------------------------------------------------------------------------------------------

/// Recording jobs carry only the file path and the optional bounded trace.
pub(crate) enum RoadFileJob
{
    Save( PathBuf, crate::traffic::RoadRun),
    Load( PathBuf),
}

impl RoadFileJob
{
    // A previous run has its own revision, independent of the live sketch.
    pub fn  Title( &self) -> String
    {
        match self
        {
            Self::Save( _, run) => format!( "Save road #{} · revision {}", run.Input().road_id, run.Input().revision),
            Self::Load( path) => format!( "Open road run · {}", path.display()),
        }
    }

    // Perform all encoding, file access and replay on the worker.
    pub fn  Run( self) -> SketchJobOutcome
    {
        match self
        {
            Self::Save( path, run) => SketchJobOutcome::RoadSaved( run.SaveNew( &path).map( |()| path)),
            Self::Load( path) => SketchJobOutcome::RoadLoaded( crate::traffic::RoadRun::Open( &path).map( Box::new)),
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Structured outcome of a background sketch job.
#[derive(Clone, Debug)]
pub enum SketchJobOutcome
{
    Wireframe(Result<Arc<GeometryAsset>, String>),
    Bore( Result< Arc< BoreReview>, String>),
    Extrude
    {
        depth: f64,
        asset: Result<Arc<GeometryAsset>, String>,
    },
    Revolve
    {
        angle_deg: f64,
        asset:     Result<Arc<GeometryAsset>, String>,
    },
    ExportSvg(Result<PathBuf, String>),
    RoadSaved( Result< PathBuf, String>),
    RoadLoaded( Result< Box< crate::traffic::RoadRun>, String>),
    Save
    {
        path:     PathBuf,
        metadata: Result<FluxValue, String>,
    },
    Failed( String),
    Cancelled,
}

//-------------------------------------------------------------------------------------------------

/// Execute a heavy sketch operation on the shared persistent Heist worker runtime.
pub fn RunSketchJobOnHeist(
    runtime: &crate::fascia::heist_bridge::HeistUiRuntime,
    job_id: crate::fascia::output::JobId,
    tab_id: crate::fascia::tabs::TabId,
    generation: u64,
    snapshot: SketchDocumentSnapshot,
    kind: SketchJobKind,
    cancelled: Arc<AtomicBool>,
) -> crate::heist::token::CancellationToken
{
    let     title = kind.Title( &snapshot);
    let     source = crate::fascia::output::SketchOrigin { tab: tab_id, generation, revision: snapshot.revision };
    SubmitSketchWork( runtime, job_id, source, title, cancelled, move |flag| RunChecked( &snapshot, kind, flag))
}

// Use the same generation and cancellation checks for both geometry and independent recording files.
pub(super) fn  SubmitSketchWork(
    runtime:    &crate::fascia::heist_bridge::HeistUiRuntime,
    job_id:     crate::fascia::output::JobId,
    source:     crate::fascia::output::SketchOrigin,
    title:      String,
    cancelled:  Arc< AtomicBool>,
    work:       impl FnOnce( &AtomicBool) -> SketchJobOutcome + Send + 'static,
) -> crate::heist::token::CancellationToken
{
    let     crate::fascia::output::SketchOrigin { tab: tab_id, generation, revision: snapshot_rev } = source;
    let     queued = std::time::Instant::now();
    return runtime.Submit(
        job_id,
        crate::heist::scheduler::JobPriority::High,
        title,
        move |token, reporter| {
            let     ( outcome, timing) = crate::fascia::output::WorkTiming::Measure( queued, || {
                if cancelled.load( Ordering::Acquire) || token.IsCancelled() {
                    return SketchJobOutcome::Cancelled;
                }
                reporter.ReportProgress( 0.2, "Running sketch job");
                work( &cancelled)
            });
            reporter.Emit( crate::fascia::heist_bridge::HeistUiEvent::SketchCompleted {
                job_id,
                tab_id,
                generation,
                snapshot_rev,
                timing,
                cancellation: cancelled,
                outcome,
            });
        },
    );
}

/// Execute a heavy sketch operation in a bounded Heist worker off the UI thread.
pub async fn ExecuteSketchJob(
    snapshot: SketchDocumentSnapshot,
    kind: SketchJobKind,
    cancelled: Arc<AtomicBool>,
) -> SketchJobOutcome
{
    if cancelled.load(Ordering::Acquire) {
        return SketchJobOutcome::Cancelled;
    }

    let (reply, receiver) = iced::futures::channel::oneshot::channel();
    let thread_token = cancelled.clone();

    let worker = std::thread::Builder::new()
        .name("sketch-job".into())
        .spawn(move || {
            let atelier = Atelier::New(1);
            atelier.MainMaestro().Post(move |_| {
                let _ = reply.send( RunChecked( &snapshot, kind, &thread_token));
            });
            atelier.DoLaunch();
        });

    if let Err(e) = worker {
        return SketchJobOutcome::Failed( format!( "Could not spawn worker thread: {e}"));
    }

    receiver.await.unwrap_or(SketchJobOutcome::Cancelled)
}

//-------------------------------------------------------------------------------------------------

// Preserve a worker failure without attributing it to an unrelated operation
fn  RunChecked( snapshot: &SketchDocumentSnapshot, kind: SketchJobKind, cancelled: &AtomicBool) -> SketchJobOutcome
{
    std::panic::catch_unwind( std::panic::AssertUnwindSafe( || RunJobInternal( snapshot, kind, cancelled)))
        .unwrap_or_else( |_| SketchJobOutcome::Failed( "Sketch worker panicked".into()))
}

// Run job internal
fn RunJobInternal(
    snapshot: &SketchDocumentSnapshot,
    kind: SketchJobKind,
    cancelled: &AtomicBool,
) -> SketchJobOutcome
{
    if cancelled.load(Ordering::Acquire) {
        return SketchJobOutcome::Cancelled;
    }

    match kind {
        SketchJobKind::Wireframe => SketchJobOutcome::Wireframe( snapshot.Wireframe().map( Arc::new)),
        SketchJobKind::PreviewBore { base, model_id, bore, radius, minimum } => {
            let     result = base.Extrusion().ok_or_else( || "Missing source extrusion".to_string())
                .and_then( |model| crate::fleck::BoreProposal::Prepare(
                    &snapshot.doc, model, model_id, minimum, bore, radius))
                .map( |( proposal, asset)| Arc::new( BoreReview {
                    source: snapshot.doc.clone(), proposal, asset: Arc::new( asset),
                }));
            SketchJobOutcome::Bore( result)
        }
        SketchJobKind::Extrude( depth) => SketchJobOutcome::Extrude {
            depth,
            asset: snapshot.Extrude( depth).map( Arc::new),
        },
        SketchJobKind::Revolve { axis, angle_deg } => SketchJobOutcome::Revolve {
            angle_deg,
            asset: snapshot.Revolve( axis, angle_deg).map( Arc::new),
        },
        SketchJobKind::ExportSvg(target_path) => {
            let svg = crate::fleck::SketchIo::ExportSvg(&snapshot.doc);
            if cancelled.load(Ordering::Acquire) {
                return SketchJobOutcome::Cancelled;
            }
            let res = std::fs::write(&target_path, svg)
                .map(|()| target_path)
                .map_err(|e| e.to_string());
            SketchJobOutcome::ExportSvg(res)
        }
        SketchJobKind::Save(target_path) => {
            let file = crate::fleck::SketchFlux::File(
                &snapshot.doc,
                snapshot.metadata.as_ref(),
            );
            if cancelled.load(Ordering::Acquire) {
                return SketchJobOutcome::Cancelled;
            }
            let outcome_meta = file.and_then(|file| PublishSketchFile(file, &target_path));
            SketchJobOutcome::Save {
                path: target_path,
                metadata: outcome_meta,
            }
        }
    }
}

// Save sketch snapshot
pub(super) fn SaveSketchSnapshot(snapshot: &SketchDocumentSnapshot, path: &std::path::Path)
                               -> Result<FluxValue, String>
{
    let     file = crate::fleck::SketchFlux::File(&snapshot.doc, snapshot.metadata.as_ref())?;
    return PublishSketchFile(file, path);
}

// Publish sketch file
fn PublishSketchFile(file: crate::flux::FluxFile, path: &std::path::Path) -> Result<FluxValue, String>
{
    file.Save(path).map_err(|error| error.to_string())?;
    return Ok(file.Metadata().clone());
}

//-------------------------------------------------------------------------------------------------
