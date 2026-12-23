// geometry_load.rs -----------------------------------------------------------------------------------------------------------

//! Bounded background import queue. Heist executes each job off the application thread.
use crate::fenst::geometry::{ GeometryAsset, LoadGeometryFromPath };
use crate::fascia::output::WorkTiming;
use crate::heist::Atelier;
use std::time::Instant;
use iced::futures::channel::oneshot;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};

// Background geometry-loading jobs and completion delivery to the workbench.

//-----------------------------------------------------------------------------------------------------------------------------

type LoadResult = Result<Arc<GeometryAsset>, String>;
/// Owns the work and completion state of one background geometry load.
struct LoadJob
{
    _Path:      PathBuf,
    _Cask:      bool,
    _ViewBox:   Option<crate::fenst::cask_scene::ViewBox>,
    _Palette:   Option<crate::fascia::theme::ThemePalette>,
    _Cancelled: Arc<AtomicBool>,
    _Queued:    Instant,
    _Reply:     oneshot::Sender< ( LoadResult, WorkTiming)>,
}

//-----------------------------------------------------------------------------------------------------------------------------

// Queue the prepared work
fn Queue() -> &'static Result<mpsc::SyncSender<LoadJob>, String> {
    static QUEUE: OnceLock<Result<mpsc::SyncSender<LoadJob>, String>> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<LoadJob>(8);
        std::thread::Builder::new()
            .name("geometry-import".into())
            .spawn(move || {
                let     atelier = Atelier::New( 1);
                while let Ok( job) = receiver.recv() {
                    atelier.MainMaestro().Post( move |_| {
                        // A parser failure belongs to this request. Keep the import worker available.
                        let     reply = WorkTiming::Measure( job._Queued, || {
                            std::panic::catch_unwind( std::panic::AssertUnwindSafe( || Read( &job)))
                                .unwrap_or_else( |_| Err( "The geometry parser rejected this file.".into()))
                        });
                        let _ = job._Reply.send( reply);
                    });
                    atelier.DoLaunch();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(sender)
    })
}

//-----------------------------------------------------------------------------------------------------------------------------

// Read from the input source
fn Read( job: &LoadJob) -> LoadResult
{
    let check = || {
        if job._Cancelled.load(Ordering::Acquire) {
            Err("Loading cancelled.".to_string())
        } else {
            Ok(())
        }
    };
    check()?;
    if job._Cask {
        let scene = crate::fenst::cask_scene::CaskScene::Read( &job._Path, &job._Cancelled)?;
        check()?;
        let pal = job._Palette.as_ref();
        if let Some( ref vb) = job._ViewBox {
            return crate::fascia::cask_scene::BuildWithViewBoxAndPalette( scene, vb, pal, &job._Cancelled).map( Arc::new);
        }
        return crate::fascia::cask_scene::BuildWithPalette( scene, pal, &job._Cancelled).map( Arc::new);
    }
    let     asset = LoadGeometryFromPath( &job._Path, &job._Cancelled)?;
    check()?;
    Ok(Arc::new(asset))
}

//-----------------------------------------------------------------------------------------------------------------------------

// Load the requested resource
pub async fn Load( path: PathBuf, cancelled: Arc<AtomicBool>) -> LoadResult
{
    Reload( path, cancelled, false).await
}

// Load cask
#[allow(dead_code)]
pub async fn LoadCask( path: PathBuf, cancelled: Arc<AtomicBool>) -> LoadResult
{
    Reload( path, cancelled, true).await
}

// Load cask with palette
#[allow(dead_code)]
pub async fn LoadCaskWithPalette(
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    palette: Option<crate::fascia::theme::ThemePalette>,
) -> LoadResult
{
    ReloadWithViewBoxAndPalette( path, cancelled, true, None, palette).await
}

// Reload the current geometry resource
pub async fn Reload( path: PathBuf, cancelled: Arc<AtomicBool>, isCask: bool) -> LoadResult
{
    return ReloadWithViewBox( path, cancelled, isCask, None).await;
}

// Reload with view box
pub async fn ReloadWithViewBox(
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    isCask: bool,
    viewbox: Option<crate::fenst::cask_scene::ViewBox>,
) -> LoadResult
{
    return ReloadWithViewBoxAndPalette( path, cancelled, isCask, viewbox, None).await;
}

// Reload with view box and palette
pub async fn ReloadWithViewBoxAndPalette(
    path: PathBuf,
    cancelled: Arc<AtomicBool>,
    isCask: bool,
    viewbox: Option<crate::fenst::cask_scene::ViewBox>,
    palette: Option<crate::fascia::theme::ThemePalette>,
) -> LoadResult
{
    Import( path, cancelled, isCask, viewbox, palette).await.map( |( asset, _)| asset)
}

/// Measure the same file queue and parser used by the workbench.
pub async fn  LoadGeometryMeasured( path: PathBuf, cancelled: Arc< AtomicBool>)
    -> Result< ( Arc< GeometryAsset>, WorkTiming), String>
{
    Import( path, cancelled, false, None, None).await
}

// Submit one request and retain the worker's timing through the reply handoff
async fn  Import( path: PathBuf, cancelled: Arc< AtomicBool>, isCask: bool,
                 viewbox: Option< crate::fenst::cask_scene::ViewBox>,
                 palette: Option< crate::fascia::theme::ThemePalette>)
    -> Result< ( Arc< GeometryAsset>, WorkTiming), String>
{
    if cancelled.load( Ordering::Acquire) {
        return Err( "Loading cancelled.".into());
    }
    let (reply, receiver) = oneshot::channel();
    Queue()
        .as_ref()
        .map_err(Clone::clone)?
        .try_send(LoadJob {
            _Queued: Instant::now(),
            _Path: path,
            _Cask: isCask,
            _ViewBox: viewbox,
            _Palette: palette,
            _Cancelled: cancelled.clone(),
            _Reply: reply,
        })
        .map_err(|_| {
            "The import queue is busy. Close this tab and try again shortly.".to_string()
        })?;
    let     ( result, timing) = receiver.await.map_err( |_| "The import worker stopped.".to_string())?;
    if cancelled.load( Ordering::Acquire) {
        return Err( "Loading cancelled.".into());
    }
    result.map( |asset| ( asset, timing))
}

//-------------------------------------------------------------------------------------------------
