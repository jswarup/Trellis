// geometry_flow.rs --------------------------------------------------------------------------------
#![cfg( all( feature = "desktop", feature = "tests"))]
#![allow( non_snake_case)]

use iced::futures::executor::block_on;
use std::alloc::{ GlobalAlloc, Layout, System };
use std::io::{ BufWriter, Write };
use std::path::{ Path, PathBuf };
use std::sync::Arc;
use std::sync::atomic::{ AtomicBool, AtomicUsize, Ordering };
use std::time::{ Duration, Instant };
use trellislib::fascia::output::{ JobStatus, WorkTiming };
use trellislib::fascia::sketch_job::SketchJobOutcome;
use trellislib::fascia::{ AppMessage, AppState, HeistUiEvent, LoadGeometryMeasured, SketchViewAction };
use trellislib::fenst::geometry::GeometryAsset;
use trellislib::fenst::sketch::{ SketchDocument, SketchPoint };
use trellislib::silo::USeg;
use trellislib::swarm::viewport::{ RenderMode, ViewFrame, ViewportRenderer };

// One isolated integration test measures all Rust threads sharing each workbench request.
// TRELLIS_FLOW_BENCH=1 runs a warm-up and five trials. TRELLIS_GPU_TEST=1 includes device uploads.

static LIVE: AtomicUsize = AtomicUsize::new( 0);
static PEAK: AtomicUsize = AtomicUsize::new( 0);

/// Tracks live requested allocation sizes across the UI, scheduler and import worker.
struct HeapMeter;

// SAFETY: The system allocator handles every original layout and pointer. Bookkeeping only
// uses non-allocating atomic operations, including during process initialization and teardown.
unsafe impl GlobalAlloc for HeapMeter
{
    unsafe fn  alloc( &self, layout: Layout) -> *mut u8
    {
        // SAFETY: Forward the caller's unchanged allocation request.
        let     ptr = unsafe { System.alloc( layout) };
        if !ptr.is_null() {
            let     live = LIVE.fetch_add( layout.size(), Ordering::Relaxed) + layout.size();
            PEAK.fetch_max( live, Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn  dealloc( &self, ptr: *mut u8, layout: Layout)
    {
        LIVE.fetch_sub( layout.size(), Ordering::Relaxed);
        // SAFETY: Release exactly the system allocation supplied by the caller.
        unsafe { System.dealloc( ptr, layout) };
    }
}

#[global_allocator]
static HEAP: HeapMeter = HeapMeter;

//-------------------------------------------------------------------------------------------------

/// Owns the optional graphics device across trials. Each request uploads a distinct asset.
struct UploadProbe
{
    _Device:    wgpu::Device,
    _Queue:     wgpu::Queue,
    _Renderer:  ViewportRenderer,
}

impl UploadProbe
{
    // Initialize pipelines before timing the first request
    fn  New() -> Self
    {
        let     instance = wgpu::Instance::default();
        let     adapter = block_on( instance.request_adapter( &Default::default())).expect( "GPU requested");
        println!( "Geometry flow adapter {:?}", adapter.get_info());
        let     ( device, queue) = block_on( adapter.request_device( &Default::default())).unwrap();
        let     renderer = ViewportRenderer::New( &device, wgpu::TextureFormat::Rgba8UnormSrgb);
        Self { _Device: device, _Queue: queue, _Renderer: renderer }
    }

    // Measure preparation and queue completion, excluding drawing and presentation
    fn  Upload( &mut self, asset: &Arc< GeometryAsset>, mode: RenderMode) -> Duration
    {
        let     frame = ViewFrame::New( glam::Mat4::IDENTITY.to_cols_array(), [640, 480],
                                        [0.0, 0.0, 1.0, 1.0], [0.0; 4], mode, 0, 2.0);
        let     initial = self._Renderer.UploadCount();
        let     start = Instant::now();
        self._Renderer.Prepare( 1, asset, &self._Device, &self._Queue, frame).unwrap();
        let     submission = self._Queue.submit( []);
        self._Device.poll( wgpu::PollType::Wait {
            submission_index: Some( submission),
            timeout:          Some( Duration::from_secs( 30)),
        }).unwrap();
        let     elapsed = start.elapsed();
        assert_eq!( self._Renderer.UploadCount(), initial + 1);
        elapsed
    }
}

//-------------------------------------------------------------------------------------------------

/// Input kind for one measured request.
#[derive( Clone, Copy, Debug)]
enum Case< 'a>
{
    Rectangle,
    Nested,
    Points( &'a Path, u32),
}

// Add a closed square to the sketch before starting its measurement
fn  Square( doc: &mut SketchDocument, lo: f64, hi: f64)
{
    let     p = [SketchPoint::New( lo, lo), SketchPoint::New( hi, lo),
                 SketchPoint::New( hi, hi), SketchPoint::New( lo, hi)];
    USeg::FromLen( 4).Traverse( |i| {
        doc.AddLine( p[i as usize], p[( ( i + 1) % 4) as usize]).unwrap();
    });
}

// Dispatch to Heist and process real events until the workbench displays a result
fn  Preview( app: &mut AppState) -> ( Arc< GeometryAsset>, WorkTiming)
{
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let _ = app.update( AppMessage::Sketch( tab, SketchViewAction::Extrude3d( 10.0)));
    let     id = app.output.ActiveJob().unwrap().id;
    let     deadline = Instant::now() + Duration::from_secs( 30);
    loop {
        assert!( Instant::now() < deadline, "Preview did not finish");
        let Some( event) = app.heist.PollTestEvent() else {
            std::thread::yield_now();
            continue;
        };
        let     asset = match &event {
            HeistUiEvent::SketchCompleted { outcome: SketchJobOutcome::Extrude { asset, .. }, .. } => {
                Some( asset.as_ref().expect( "Extrusion failed").clone())
            }
            _ => None,
        };
        let _ = app.update( AppMessage::HeistEvent( event));
        let     job = app.output.GetJob( id).unwrap();
        if let Some( asset) = asset {
            assert!( matches!( job.status, JobStatus::Completed { .. }));
            return ( asset, job.timing.unwrap());
        }
        assert!( !job.status.IsTerminal(), "Missing preview: {:?}", job.status);
    }
}

// Run the same import queue and apply its result to the open document
fn  Import( app: &mut AppState, path: &Path) -> ( Arc< GeometryAsset>, WorkTiming)
{
    let     tab = app.tab_manager.active_tab().unwrap().id;
    let     token = app.Geometry( tab).unwrap().Cancellation();
    let     ( asset, timing) = block_on( LoadGeometryMeasured( path.into(), token.clone())).unwrap();
    let _ = app.update( AppMessage::GeometryPrepared( tab, token, Ok( asset.clone())));
    ( asset, timing)
}

// Verify successful publication and a separate cancellation for the same fixture
fn  Trial( input: Case< '_>, iteration: u32, gpu: &mut Option< UploadProbe>)
{
    let mut app = AppState::new();
    match input {
        Case::Points( path, _) => {
            // The test drives the future directly so it can record the worker's timing.
            let _ = app.update( AppMessage::OpenFile( path.into()));
        }
        _ => {
            let _ = app.update( AppMessage::NewSketch);
            let     tab = app.tab_manager.active_tab().unwrap().id;
            let     doc = &mut app.SketchMut( tab).unwrap().doc;
            Square( doc, 0.0, 20.0);
            if matches!( input, Case::Nested) {
                Square( doc, 5.0, 15.0);
            }
        }
    }
    let     source = app.tab_manager.active_tab().unwrap().id;
    let     baseline = LIVE.load( Ordering::Relaxed);
    PEAK.store( baseline, Ordering::Relaxed);
    let     start = Instant::now();
    let     ( asset, timing) = match input {
        Case::Points( path, _) => Import( &mut app, path),
        _ => Preview( &mut app),
    };
    let     diagnostic = start.elapsed();
    let     view = app.Geometry( app.tab_manager.active_tab().unwrap().id).unwrap();
    assert!( std::ptr::eq( view.Asset().unwrap(), asset.as_ref()));
    assert!( diagnostic >= timing.queue + timing.compute);
    match input {
        Case::Rectangle => assert_eq!( asset.Extrusion().unwrap().Volume(), 4000.0),
        Case::Nested => assert_eq!( asset.Extrusion().unwrap().Volume(), 3000.0),
        Case::Points( ..) => assert!( asset.Extrusion().is_none()),
    }
    let     upload = gpu.as_mut().map( |probe| probe.Upload( &asset, view.Mode()));
    let     peak = PEAK.load( Ordering::Relaxed).saturating_sub( baseline);
    let     cancelled = match input {
        Case::Points( path, count) => {
            assert_eq!( asset.PointCount(), count, "A partial point cloud cannot count as a completed import");
            let     token = Arc::new( AtomicBool::new( true));
            let     error = block_on( LoadGeometryMeasured( path.into(), token)).unwrap_err();
            error.contains( "cancelled")
        }
        _ => {
            let _ = app.update( AppMessage::Sketch( source, SketchViewAction::Extrude3d( 10.0)));
            let     id = app.output.ActiveJob().unwrap().id;
            let _ = app.update( AppMessage::CancelJob( id));
            matches!( app.output.GetJob( id).unwrap().status, JobStatus::Cancelled)
        }
    };
    assert!( cancelled);
    println!( "flow {input:?} trial={iteration} diagnostic_us={} queue_us={} compute_us={} upload_us={} peak_bytes={peak} cancelled={}",
              diagnostic.as_micros(), timing.queue.as_micros(), timing.compute.as_micros(),
              upload.map_or_else( || "off".into(), |d| d.as_micros().to_string()), u32::from( cancelled));
}

//-------------------------------------------------------------------------------------------------

/// Owns the generated input until all import replies have returned.
struct PointFile( PathBuf);

impl Drop for PointFile
{
    // Clean up only this test's newly created file
    fn  drop( &mut self)
    {
        let _ = std::fs::remove_file( &self.0);
    }
}

// Exercise real queue, worker and publication paths in a separate allocator domain
#[test]
fn  GeometryFlow()
{
    let     benchmark = std::env::var( "TRELLIS_FLOW_BENCH").as_deref() == Ok( "1");
    let mut gpu = ( std::env::var( "TRELLIS_GPU_TEST").as_deref() == Ok( "1")).then( UploadProbe::New);
    let     path = std::env::temp_dir().join( format!( "trellis-flow-{}.pts", std::process::id()));
    let     file = std::fs::File::create_new( &path).unwrap();
    let     points = PointFile( path);
    let mut writer = BufWriter::new( file);
    let     count = if benchmark { 100_000 } else { 1_000 };
    USeg::FromLen( count).Traverse( |i| {
        writeln!( writer, "{} {} {}", i % 500, i / 500, i % 17).unwrap();
    });
    writer.flush().unwrap();
    drop( writer);
    USeg::FromLen( if benchmark { 6 } else { 1 }).Traverse( |trial| {
        Trial( Case::Rectangle, trial, &mut gpu);
        Trial( Case::Nested, trial, &mut gpu);
        Trial( Case::Points( &points.0, count), trial, &mut gpu);
    });
}

//-------------------------------------------------------------------------------------------------
