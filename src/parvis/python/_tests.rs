// _tests.rs -----------------------------------------------------------------------------------------

use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };
use pyo3::prelude::*;

// Python component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

// Construct with python
fn with_python<F, R>( f: F) -> R
where
    F: FnOnce( Python<'_>) -> R,
{
    crate::python::ensure_initialized();
    Python::with_gil( f)
}

jeeves_test!( Python, OcctKernelComparison, |ctx| {
    use crate::fleck::{ CsgError, CsgOp, GeometryAsset, IBooleanKernel, SketchCsg, SketchDocument,
                        SketchExtrude, SketchPlane, SketchPoint as P };
    use crate::silo::Arr;

    if std::env::var( "TRELLIS_OCCT_TEST").as_deref() != Ok( "1")
    {
        println!( "Open CASCADE comparison skipped. Set TRELLIS_OCCT_TEST=1 to require the adapter.");
        return;
    }
    let     start = std::time::Instant::now();
    let     kernel = with_python( crate::python::OcctKernel::New).unwrap();
    println!( "Open CASCADE adapter startup {:?}", start.elapsed());
    let     prism = |plane: SketchPlane, side: f64, depth| {
        let     points = [P::ORIGIN, P::New( side, 0.0), P::New( side, side), P::New( 0.0, side)];
        SketchExtrude::ExtrudeProfile( Arr::from( &points), &plane, depth).unwrap()
    };
    let     cube = |x| prism( SketchPlane { _Origin: [x, 0.0, 0.0], ..SketchPlane::Xy() }, 20.0, 20.0);
    let     a = cube( 0.0);
    let     compare = |x| {
        let     b = cube( x);
        let     test = |op| {
            let     reference = SketchCsg::Evaluate( &a, &b, op).unwrap();
            let     result = kernel.Evaluate( &a, &b, op).unwrap();
            assert_eq!( reference.is_some(), result.is_some());
            if let ( Some( native), Some( external)) = ( reference, result)
            {
                assert!( ( native.ModelVolume().unwrap() - external.ModelVolume().unwrap()).abs() < 1e-8);
                assert_eq!( native.WorldBounds(), external.WorldBounds());
                assert_eq!( native.ModelUnits(), external.ModelUnits());
                assert!( external.ModelVertex( 0).is_some());
            }
        };
        test( CsgOp::Union);
        test( CsgOp::Intersection);
        test( CsgOp::Difference);
    };
    compare( 0.0);
    compare( 10.0);
    compare( 20.0);
    compare( 40.0);

    // Time the same nonempty solid including validation and asset construction after warmup.
    let     b = cube( 10.0);
    let     time = |kernel: &dyn IBooleanKernel| {
        let     start = std::time::Instant::now();
        crate::silo::USeg::FromLen( 10).Traverse( |_| {
            let     asset = kernel.Evaluate( &a, &b, CsgOp::Intersection).unwrap().unwrap();
            assert!( ( asset.ModelVolume().unwrap() - 4000.0).abs() < 1e-8);
        });
        start.elapsed() / 10
    };
    println!( "Mean cube intersection, native {:?}, OCCT {:?}", time( &SketchCsg), time( &kernel));

    // A diamond clipped by the four corners of the cube removes four 5 by 5 right triangles.
    let     t = std::f64::consts::FRAC_1_SQRT_2;
    let     diamond = prism( SketchPlane {
        _Origin: [10.0, -5.0, 0.0], _U: [t, t, 0.0], _V: [-t, t, 0.0], ..SketchPlane::Xy()
    }, 30.0 * t, 20.0);
    let     check = |b: &GeometryAsset, op, expected: f64| {
        let     output = kernel.Evaluate( &a, b, op).unwrap().unwrap();
        assert!( ( output.ModelVolume().unwrap() - expected).abs() < 1e-7);
    };
    check( &diamond, CsgOp::Intersection, 7000.0);
    check( &diamond, CsgOp::Difference, 1000.0);
    check( &diamond, CsgOp::Union, 10000.0);
    let     tilted = prism( SketchPlane {
        _Origin: [5.0; 3], _U: [0.8, 0.0, -0.6], _V: [0.0, 1.0, 0.0], _Normal: [0.6, 0.0, 0.8],
    }, 4.0, 4.0);
    check( &tilted, CsgOp::Difference, 7936.0);

    let     mut doc = SketchDocument::New();
    let     outline = [P::ORIGIN, P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
    doc.AddPolyline( Arr::from( &outline), true).unwrap();
    let     plate = SketchExtrude::ExtrudeDocument( &doc, 8.0).unwrap();
    let     centre = P::New( 8.0, 20.0);
    doc.AddCircle( centre, 6.0).unwrap();
    let     drilled = SketchExtrude::ExtrudeDocument( &doc, 8.0).unwrap();
    let mut tool = SketchDocument::New();
    tool.AddCircle( centre, 6.0).unwrap();
    let     bore = SketchExtrude::ExtrudeDocument( &tool, 8.0).unwrap();
    let     cut = kernel.Evaluate( &plate, &bore, CsgOp::Difference).unwrap().unwrap();
    jeeves_assert!( ctx, ( drilled.ModelVolume().unwrap() - cut.ModelVolume().unwrap()).abs() < 1e-7);
    jeeves_assert_eq!( ctx, cut.ModelUnits(), Some( "mm"));
    let     empty = kernel.Evaluate( &drilled, &bore, CsgOp::Intersection).unwrap();
    jeeves_assert!( ctx, empty.is_none());
    let     chained = kernel.Evaluate( &cut, &bore, CsgOp::Difference).unwrap().unwrap();
    jeeves_assert!( ctx, ( chained.ModelVolume().unwrap() - cut.ModelVolume().unwrap()).abs() < 1e-7);
    jeeves_assert!( ctx, kernel.Evaluate( &cut, &bore, CsgOp::Intersection).unwrap().is_none());
    let     restored = kernel.Evaluate( &plate, &cut, CsgOp::Difference).unwrap().unwrap();
    jeeves_assert!( ctx, ( restored.ModelVolume().unwrap() - bore.ModelVolume().unwrap()).abs() < 1e-7);
    jeeves_assert_eq!( ctx, SketchCsg::Evaluate( &cut, &bore, CsgOp::Union).unwrap_err(), CsgError::MissingModel);
    let     bad = kernel.Evaluate( &plate, &a, CsgOp::Union);
    jeeves_assert_eq!( ctx, bad.unwrap_err(), CsgError::UnitMismatch);

    // Exercise the same keyword and getters exposed to Python scripts.
    with_python( |py| {
        use crate::python::PyGeometryAsset;
        let     base = Py::new( py, PyGeometryAsset::new( plate)).unwrap();
        let     cutter = Py::new( py, PyGeometryAsset::new( bore)).unwrap();
        let     options = pyo3::types::PyDict::new( py);
        options.set_item( "backend", "occt").unwrap();
        let     result = base.bind( py).call_method( "boolean", ( &cutter, "difference"), Some( &options)).unwrap();
        let     volume = result.getattr( "model_volume").unwrap().extract::< f64>().unwrap();
        jeeves_assert!( ctx, ( volume - cut.ModelVolume().unwrap()).abs() < 1e-7);
        jeeves_assert_eq!( ctx, result.getattr( "model_units").unwrap().extract::< String>().unwrap(), "mm");
        jeeves_assert!( ctx, base.call_method1( py, "boolean", ( &cutter, "difference")).is_err());
        let     steps = result.call_method0( "boolean_steps").unwrap();
        jeeves_assert_eq!( ctx, steps.len().unwrap(), 3);
        let     radius = steps.get_item( 1).unwrap().get_item( "radius").unwrap().extract::< f64>().unwrap();
        jeeves_assert_eq!( ctx, radius, 6.0);
        let     replace = result.call_method1( "replace_boolean_source", ( 1, &base)).unwrap();
        jeeves_assert!( ctx, replace.is_none());
        jeeves_assert!( ctx, result.call_method1( "replace_boolean_source", ( 2, &cutter)).is_err());
        let     same = base.call_method1( py, "boolean", ( &base, "difference")).unwrap();
        jeeves_assert!( ctx, same.is_none( py));
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Python, OcctRecipeEdit, |ctx| {
    use crate::fleck::geometry::{ BooleanRecipe, BooleanStep };
    use crate::fleck::{ CsgError, CsgOp, IBooleanKernel, SketchDocument, SketchExtrude, SketchPoint as P };
    use crate::silo::Arr;

    if std::env::var( "TRELLIS_OCCT_TEST").as_deref() != Ok( "1")
    {
        println!( "Set TRELLIS_OCCT_TEST=1 to require Open CASCADE edit replay.");
        return;
    }
    let     kernel = with_python( crate::python::OcctKernel::New).unwrap();
    let     bore = |x, radius| {
        let mut sketch = SketchDocument::New();
        sketch.AddCircle( P::New( x, 20.0), radius).unwrap();
        SketchExtrude::ExtrudeDocument( &sketch, 8.0).unwrap()
    };
    let     part = {
        let mut sketch = SketchDocument::New();
        let     outline = [P::ORIGIN, P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
        sketch.AddPolyline( Arr::from( &outline), true).unwrap();
        let     plate = SketchExtrude::ExtrudeDocument( &sketch, 8.0).unwrap();
        let     left = kernel.Evaluate( &plate, &bore( 8.0, 5.0), CsgOp::Difference).unwrap().unwrap();
        let     right = kernel.Evaluate( &plate, &bore( 45.0, 4.0), CsgOp::Difference).unwrap().unwrap();
        kernel.Evaluate( &left, &right, CsgOp::Intersection).unwrap().unwrap()
    };

    // Round trip both independently cut branches before editing their common result.
    let     bytes = part.BooleanFile().unwrap().Encode( crate::flux::FluxFileFormat::Binary).unwrap();
    let     file = crate::flux::FluxFile::Decode( bytes.Arr()).unwrap();
    let     restored = kernel.Replay( BooleanRecipe::FromFile( &file).unwrap()).unwrap().unwrap();
    jeeves_assert_eq!( ctx, restored.WorldBounds(), part.WorldBounds());
    jeeves_assert_eq!( ctx, restored.BooleanSteps().Size(), part.BooleanSteps().Size());
    drop( part);
    let     part = restored;
    let     expected = |r: f64| ( 2400.0 - std::f64::consts::PI * ( r * r + 16.0)) * 8.0;
    let     original = part.ModelVolume().unwrap();
    jeeves_assert!( ctx, ( original - expected( 5.0)).abs() < 1e-7);
    let     candidate = BooleanRecipe::Replace( &part, 1, &bore( 9.0, 6.0)).unwrap();
    let     steps = candidate.Steps();
    jeeves_assert_eq!( ctx, steps.Size(), 7);
    jeeves_assert!( ctx, steps[2].Volume().is_none() && steps[6].Volume().is_none());
    jeeves_assert_eq!( ctx, steps[5].Volume(), part.BooleanSteps()[5].Volume());
    jeeves_assert!( ctx, matches!( steps[5], BooleanStep::Apply { left: 3, right: 4, .. }));
    let     edited = kernel.Replay( candidate).unwrap().unwrap();
    jeeves_assert!( ctx, ( edited.ModelVolume().unwrap() - expected( 6.0)).abs() < 1e-7);
    jeeves_assert_eq!( ctx, part.ModelVolume(), Some( original));
    let     lost = kernel.Evaluate( &edited, &bore( 45.0, 4.0), CsgOp::Intersection).unwrap();
    jeeves_assert!( ctx, lost.is_none());

    // A replacement that removes the entire first branch must identify the failing step.
    let     covers = BooleanRecipe::Replace( &part, 1, &bore( 30.0, 50.0)).unwrap();
    let     error = kernel.Replay( covers).unwrap_err();
    jeeves_assert!( ctx, matches!( error, CsgError::KernelFailure( ref message) if message.contains( "step 2")));
    jeeves_assert_eq!( ctx, part.ModelVolume(), Some( original));

    // Cooperative cancellation stops before acquiring the GIL or publishing a result.
    let     stop = std::sync::atomic::AtomicBool::new( true);
    let     aborted = kernel.EvaluateChecked( &edited, &bore( 45.0, 4.0), CsgOp::Difference, &stop);
    jeeves_assert_eq!( ctx, aborted.unwrap_err(), CsgError::Cancelled);
    let     abortedReplay = BooleanRecipe::Replace( &part, 1, &bore( 9.0, 6.0))
        .and_then( |recipe| kernel.ReplayChecked( recipe, &stop));
    jeeves_assert_eq!( ctx, abortedReplay.unwrap_err(), CsgError::Cancelled);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Python, SketchConstraintReport, |ctx| {
    with_python( |py| {
        let     mut sketch = crate::python::PySketchDocument::new();
        sketch.add_line( 0.0, 0.0, 4.0, 2.0).unwrap();
        let     rev = sketch._Inner.Revision();
        let     object = Py::new( py, sketch).unwrap();
        let     report = object.call_method0( py, "solve_constraints_report").unwrap();
        let     values = report.extract::< ( String, u32, bool)>( py).unwrap();
        jeeves_assert_eq!( ctx, values, ( "Unconstrained".to_string(), 0, false));
        let     count = object.call_method1( py, "solve_constraints", ( 8,)).unwrap();
        jeeves_assert_eq!( ctx, count.extract::< u32>( py).unwrap(), 0);
        jeeves_assert_eq!( ctx, object.borrow( py)._Inner.Revision(), rev);
    });
});

jeeves_test!( Python, ConsoleEarlyImportFailureClearsCancellationTarget, |ctx| {
    let engine = crate::python::console::PythonConsoleEngine::new().unwrap();
    with_python( |py| {
        let sys = py.import( "sys").unwrap();
        let modules = sys.getattr( "modules").unwrap();
        let oldIo = py.import( "io").unwrap();
        modules.set_item( "io", py.None()).unwrap();
        let result = engine.execute_line( "1 + 1");
        modules.set_item( "io", &oldIo).unwrap();
        jeeves_assert!( ctx, result.is_error);
        jeeves_assert_eq!( ctx, engine.ActiveThreadId(), 0);
    });
});

jeeves_test!( Python, InProcessRuntimeProbe, |ctx| {
    let result = crate::python::probe_runtime();
    jeeves_assert!( ctx, result.is_ok());
    let version = result.unwrap();
    jeeves_assert_eq!( ctx, version, env!( "CARGO_PKG_VERSION"));
    return;
});

jeeves_test!( Python, SessionAndGeometryObj, |ctx| {
    with_python( |py| {
        let trellis = py.import( "trellis").expect( "Failed to import trellis");
        let session = trellis.getattr( "Session").unwrap().call0().unwrap();

        let obj_data = "v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nf 1 2 3\n";
        let geom_service = session.getattr( "geometry").unwrap();
        let asset = geom_service.call_method1( "parse_obj", ( obj_data,)).unwrap();

        let vertex_count: u32 = asset.getattr( "vertex_count").unwrap().extract().unwrap();
        let face_count: u32 = asset.getattr( "face_count").unwrap().extract().unwrap();
        let is_point_cloud: bool = asset.getattr( "is_point_cloud").unwrap().extract().unwrap();

        jeeves_assert_eq!( ctx, vertex_count, 3);
        jeeves_assert_eq!( ctx, face_count, 1);
        jeeves_assert!( ctx, !is_point_cloud);

        let positions: Vec<[f32; 3]> = asset.call_method0( "vertex_positions").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, positions.len(), 3);

        let faces: Vec<[u32; 3]> = asset.call_method0( "faces").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, faces.len(), 1);
        jeeves_assert_eq!( ctx, faces[0], [0, 1, 2]);

        let repr: String = asset.call_method0( "__repr__").unwrap().extract().unwrap();
        jeeves_assert!( ctx, repr.contains( "vertices=3"));
        jeeves_assert!( ctx, repr.contains( "faces=1"));

        // Direct session shortcut:
        let asset_shortcut = session.call_method1( "parse_obj", ( obj_data,)).unwrap();
        let vcount: u32 = asset_shortcut.getattr( "vertex_count").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, vcount, 3);
    });
});

jeeves_test!( Python, SessionAndGeometryPts, |ctx| {
    with_python( |py| {
        let trellis = py.import( "trellis").expect( "Failed to import trellis");
        let session = trellis.getattr( "Session").unwrap().call0().unwrap();

        let pts_data = "2\n1.0 2.0 3.0 200 255 0 0\n4.0 5.0 6.0 100 0 255 0\n";
        let geom_service = session.getattr( "geometry").unwrap();
        let asset = geom_service.call_method1( "parse_pts", ( pts_data,)).unwrap();

        let point_count: u32 = asset.getattr( "point_count").unwrap().extract().unwrap();
        let is_point_cloud: bool = asset.getattr( "is_point_cloud").unwrap().extract().unwrap();

        jeeves_assert_eq!( ctx, point_count, 2);
        jeeves_assert!( ctx, is_point_cloud);

        let colors: Vec<[f32; 4]> = asset.call_method0( "vertex_colors").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, colors.len(), 2);
    });
});

jeeves_test!( Python, GeometryErrorHandling, |ctx| {
    with_python( |py| {
        let trellis = py.import( "trellis").expect( "Failed to import trellis");
        let session = trellis.getattr( "Session").unwrap().call0().unwrap();
        let geom_service = session.getattr( "geometry").unwrap();

        // 1. Non-existent file raises FileNotFoundError:
        let err = geom_service.call_method1( "load", ( "non_existent_model_12345.obj",)).unwrap_err();
        jeeves_assert!( ctx, err.is_instance_of::<pyo3::exceptions::PyFileNotFoundError>( py));

        // 2. Invalid syntax in parse_obj raises ValueError:
        let err2 = geom_service.call_method1( "parse_obj", ( "not a valid obj",)).unwrap_err();
        jeeves_assert!( ctx, err2.is_instance_of::<pyo3::exceptions::PyValueError>( py));
    });
});

jeeves_test!( Python, LifetimeAndRepeatedSessions, |ctx| {
    with_python( |py| {
        let trellis = py.import( "trellis").expect( "Failed to import trellis");
        let obj_data = "v 0.0 0.0 0.0\nv 1.0 0.0 0.0\nv 0.0 1.0 0.0\nf 1 2 3\n";

        // Create asset inside an inner scope, drop session, verify asset persists:
        let asset = {
            let session = trellis.getattr( "Session").unwrap().call0().unwrap();
            session.call_method1( "parse_obj", ( obj_data,)).unwrap()
        };
        let vertex_count: u32 = asset.getattr( "vertex_count").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, vertex_count, 3);
    });
    return;
});

jeeves_test!( Python, ConsoleEngineExecution, |ctx| {
    crate::python::ensure_initialized();
    let engine = crate::python::console::PythonConsoleEngine::new().expect( "Failed to create console engine");

    let res1 = engine.execute_line( "x = 40 + 2");
    jeeves_assert!( ctx, !res1.is_error);
    jeeves_assert!( ctx, !res1.needs_more_input);

    let res2 = engine.execute_line( "print(x)");
    jeeves_assert!( ctx, !res2.is_error);
    jeeves_assert!( ctx, res2.output.contains( "42"));

    // Verify persistent namespace:
    let res3 = engine.execute_line( "s = trellis.Session()");
    jeeves_assert!( ctx, !res3.is_error);

    let res4 = engine.execute_line( "print(s.version())");
    jeeves_assert!( ctx, !res4.is_error);
    jeeves_assert!( ctx, res4.output.contains( env!( "CARGO_PKG_VERSION")));
    return;
});

jeeves_test!( Python, ConsoleEngineMultiline, |ctx| {
    crate::python::ensure_initialized();
    let engine = crate::python::console::PythonConsoleEngine::new().expect( "Failed to create console engine");

    let res1 = engine.execute_line( "def multiply(a, b):");
    jeeves_assert!( ctx, res1.needs_more_input);

    let res2 = engine.execute_line( "    return a * b");
    jeeves_assert!( ctx, res2.needs_more_input);

    let res3 = engine.execute_line( "");
    jeeves_assert!( ctx, !res3.needs_more_input);

    let res4 = engine.execute_line( "print(multiply(6, 7))");
    jeeves_assert!( ctx, !res4.is_error);
    jeeves_assert!( ctx, res4.output.contains( "42"));
    return;
});

jeeves_test!( Python, ConsoleEngineErrorAndInterrupt, |ctx| {
    crate::python::ensure_initialized();
    let engine = crate::python::console::PythonConsoleEngine::new().expect( "Failed to create console engine");

    let res1 = engine.execute_line( "1 / 0");
    jeeves_assert!( ctx, res1.is_error);
    jeeves_assert!( ctx, res1.output.contains( "ZeroDivisionError"));

    let res2 = engine.execute_line( "def syntax error :");
    jeeves_assert!( ctx, res2.is_error);
    jeeves_assert!( ctx, res2.output.contains( "SyntaxError"));

    // Interrupt while idle should be safe:
    engine.interrupt();
    jeeves_assert!( ctx, engine.IsCancelled());
    return;
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Python, CircuitAndSketchIntegration, |ctx| {
    with_python( |py| {
        let     trellis = py.import( "trellis").expect( "Failed to import trellis");

        // 1. Digital Circuit Construction & Simulation via Python
        let     layout_cls = trellis.getattr( "Layout").unwrap();
        let     layout = layout_cls.call0().unwrap();
        let     ports: ( u32, u32, u32) = layout.call_method1( "add_and_gate", ( "and0",)).unwrap().extract().unwrap();
        layout.call_method0( "freeze").unwrap();

        let     engine_cls = trellis.getattr( "SimEngine").unwrap();
        let     engine = engine_cls.call1( ( &layout,)).unwrap();

        let     in1 = ports.0;
        let     in2 = ports.1;
        let     out = ports.2;

        engine.call_method1( "set_bool", ( in1, true)).unwrap();
        engine.call_method1( "set_bool", ( in2, true)).unwrap();
        engine.call_method0( "step_cycle").unwrap();

        let     out_val: bool = engine.call_method1( "get_bool", ( out,)).unwrap().extract().unwrap();
        jeeves_assert!( ctx, out_val);

        // 2. 2D Sketch Creation, Constraint Solving & 3D Extrusion via Python
        let     doc_cls = trellis.getattr( "SketchDocument").unwrap();
        let     doc = doc_cls.call0().unwrap();

        doc.call_method1( "add_line", ( 0.0, 0.0, 10.0, 0.0)).unwrap();
        doc.call_method1( "add_line", ( 10.0, 0.0, 10.0, 10.0)).unwrap();
        doc.call_method1( "add_line", ( 10.0, 10.0, 0.0, 10.0)).unwrap();
        doc.call_method1( "add_line", ( 0.0, 10.0, 0.0, 0.0)).unwrap();

        let     entity_count: u32 = doc.getattr( "entity_count").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, entity_count, 4);

        let     _iters: u32 = doc.call_method1( "solve_constraints", ( 50u32,)).unwrap().extract().unwrap();

        let     mesh = doc.call_method1( "extrude", ( 5.0f64,)).unwrap();
        let     face_count: u32 = mesh.getattr( "face_count").unwrap().extract().unwrap();
        jeeves_assert!( ctx, face_count > 0);
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Python, SessionGoldenWorkflowsParity, XplrExample, |ctx| {
    let report = with_python( |py| {
        use pyo3::types::PyDict;
        let trellis = py.import( "trellis").expect( "Failed to import trellis");
        let session = trellis.getattr( "Session").unwrap().call0().unwrap();

        // 1. Resource and document opening
        let doc = session.call_method1( "open", ( "example://Fresco/MathView",)).unwrap();
        let uri: String = doc.getattr( "uri").unwrap().extract().unwrap();
        let kind: String = doc.getattr( "kind").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, uri, "example://Fresco/MathView");
        jeeves_assert_eq!( ctx, kind, "fresco");

        // 2. Inspecting properties and selection
        let other = session.call_method1("open", ("example://Fresco/MathView",)).unwrap();
        let id: u64 = doc.getattr("id").unwrap().extract().unwrap();
        let otherId: u64 = other.getattr("id").unwrap().extract().unwrap();
        jeeves_assert!(ctx, id != otherId);
        let foreign = trellis.getattr("Session").unwrap().call0().unwrap();
        jeeves_assert!(ctx, foreign.call_method1("inspect", (&doc,)).is_err());
        jeeves_assert!(ctx, session.call_method1("open", ("example://Fresco/Missing",)).is_err());

        let kwargs = PyDict::new(py);
        kwargs.set_item("root", "Matrix_A").unwrap();
        kwargs.set_item("coordinates", (1, 0)).unwrap();
        let info = session.call_method("inspect", (&doc,), Some(&kwargs)).unwrap();
        let name: String = info.getattr( "name").unwrap().extract().unwrap();
        let shape: Option<String> = info.getattr( "shape").unwrap().extract().unwrap();
        let formula: String = info.getattr( "formula").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, name, "Matrix_A");
        jeeves_assert_eq!( ctx, shape, Some("Matrix [2 × 2]".to_string()));
        jeeves_assert!(ctx, formula.contains("Var(A[1,0])"));
        kwargs.set_item("coordinates", (2, 0)).unwrap();
        jeeves_assert!(ctx, session.call_method("inspect", (&doc,), Some(&kwargs)).is_err());

        // 3. Running explicit operations and jobs
        let job = session.call_method1( "run", ( "example://Rube/DaddaMultiplier4x4",)).unwrap();
        let status: String = job.getattr( "status").unwrap().extract().unwrap();
        let result: String = job.call_method0( "wait").unwrap().extract().unwrap();
        let link: Option<String> = job.getattr( "result_link").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, status, "Completed");
        jeeves_assert!( ctx, result.contains("DaddaMultiplier4x4"));
        jeeves_assert_eq!( ctx, link, Some("waveform://Rube/DaddaMultiplier4x4".to_string()));

        // 4. Settings read/write
        let settings = session.getattr( "settings").unwrap();
        settings.call_method1( "set", ( "layout/sidebar", true)).unwrap();
        let val: Option<String> = settings.call_method1( "get", ( "layout/sidebar",)).unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, val, Some("True".to_string()));

        // Top-level function shortcuts
        let top_doc = trellis.call_method1( "open", ( "example://Rube/DaddaMultiplier4x4",)).unwrap();
        let top_info = trellis.call_method1( "inspect", ( &top_doc,)).unwrap();
        let ports: Option<u32> = top_info.getattr( "ports").unwrap().extract().unwrap();
        let submods: Option<u32> = top_info.getattr( "submodules").unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, ports, Some(16));
        jeeves_assert_eq!( ctx, submods, Some(28));
        return format!( "Opened a {kind} document and inspected {name}: {formula}\nDadda job: {status}\nResult: {}", link.unwrap());
    });
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Open, inspect, and run from Python", "example://Python/SessionGoldenWorkflowsParity", "txt",
        report,
    )));
});

jeeves_test!( Python, FrescoTensorNumpyAndLeastSquaresApi, |ctx| {
    crate::python::ensure_initialized();
    Python::with_gil( |py| {
        let code = r#"
import math
import trellis

try:
    import numpy as np
except ImportError:
    np = None

fctx = trellis.FrescoContext()

# 1. Native tensor construction, matrix-vector multiplication (@), and evaluation
A = fctx.tensor_from_list([2, 2], [1.0, 2.0, 3.0, 4.0])
v = fctx.vector_var("v", 2)
mv = A @ v
assert mv.shape == (2,)
mv_vals = mv.evaluate({"v[0]": 10.0, "v[1]": 20.0})
assert len(mv_vals) == 2
assert abs(mv_vals[0] - 50.0) < 1e-12
assert abs(mv_vals[1] - 110.0) < 1e-12

# 2. Broadcasting, Hadamard, and transpose
b = fctx.tensor_from_list([1, 2], [1.0, 2.0])
added = A + b
assert added.shape == (2, 2)
assert added.evaluate() == [2.0, 4.0, 4.0, 6.0]
assert A.transpose().evaluate() == [1.0, 3.0, 2.0, 4.0]

# 3. NumPy copy/ownership semantics when numpy is available in embedded sys.path
if np is not None:
    src = np.array([[1.0, 2.0], [3.0, 4.0]], dtype=np.float64)
    A_np = fctx.tensor_from_numpy(src)
    src[0, 0] = 999.0
    mv_np = (A_np @ v).to_numpy({"v[0]": 10.0, "v[1]": 20.0})
    assert mv_np.shape == (2,)
    assert np.allclose(mv_np, np.array([50.0, 110.0]))
    mv_np[0] = -1.0
    assert np.allclose((A_np @ v).to_numpy({"v[0]": 10.0, "v[1]": 20.0}), np.array([50.0, 110.0]))

# 4. Cross-context handle rejection
other_ctx = trellis.FrescoContext()
other_v = other_ctx.tensor_from_list([2], [1.0, 1.0])
rejected = False
try:
    _ = A @ other_v
except ValueError:
    rejected = True
assert rejected

# 5. Least-squares solver across Symbolic, Forward AD, and Reverse AD
r0 = fctx.parse("10 * (y - x^2)")
r1 = fctx.parse("1 - x")
for backend in ("symbolic", "forward_ad", "reverse_ad"):
    solver = fctx.prepare_least_squares([r0, r1], ["x", "y"], backend=backend)
    diag = solver.solve([-1.2, 1.0])
    assert diag.converged
    assert diag.status == "ResidualSatisfied"
    assert abs(diag.best_x[0] - 1.0) < 1e-8
    assert abs(diag.best_x[1] - 1.0) < 1e-8
    assert diag.accepted_iterations > 0
"#;
        let res = py.run( &std::ffi::CString::new( code).unwrap(), None, None);
        if let Err( err) = res {
            err.print( py);
            jeeves_assert!( ctx, false, "Embedded Python Fresco tensor/solver script failed");
        }
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Python, LabyrinthDecoderCheckpointAndParity, |ctx| {
    use crate::labyrinth::{
        ByteCorpus, DecoderConfig, GenerationRequest, PreparedDecoderModel,
    };

    // Rust reference run (12 updates on default fixture, seed = 9).
    let     rustCorpus = ByteCorpus::DefaultFixture( 32).unwrap();
    let     rustModel = PreparedDecoderModel::Prepare( DecoderConfig::FixtureDefault( 4, 0.25)).unwrap();
    let     mut rustRun = rustModel.AllocInit( 9).unwrap();
    let     rustRep = rustRun.TrainCorpus( &rustCorpus, 12, None).unwrap();
    let     rustValLoss = rustRun.EvaluateCorpus( &rustCorpus, true).unwrap();
    let     mut rustInf = rustRun.AllocInference( 16).unwrap();
    let     prefix = crate::labyrinth::EncodeFramedDocument( crate::silo::Arr::from( &b"tre"[..]));
    rustInf.Prefill( prefix.Arr().Slice( 0, prefix.Len() - 1), None).unwrap();
    let     rustGen = rustInf.Generate( GenerationRequest {
        request_id: 7, max_new_tokens: 4, context_limit: 16,
    }, None).unwrap();
    let     rustTokens: Vec< u32> = Vec::from( <&[u32]>::from( rustInf.Tokens()));
    let     rustScores: Vec< f32> = Vec::from( <&[f32]>::from( rustInf.Scores()));
    let     rustParams: Vec< f32> = Vec::from( <&[f32]>::from( rustRun.Params()));

    crate::python::ensure_initialized();
    Python::with_gil( |py| {
        let     locals = pyo3::types::PyDict::new( py);
        let     code = r#"
import os, tempfile, trellis

corpus = trellis.ByteCorpus.default_fixture(32)
model = trellis.DecoderModel.fixture_default(4, 0.25)
run = model.alloc_init(9)
rep = run.train_corpus(corpus, 12)
val_loss = run.evaluate_corpus(corpus, True)
params = run.params_list()

# Explicit copy semantics: mutating exported params does not affect run weights
mut_copy = list(params)
mut_copy[0] = 999.0
assert run.params_list()[0] == params[0]

# Snapshot isolation: alloc_inference must not see subsequent training mutations
inf = run.alloc_inference(16)
assert inf.revision == rep.revision
inf.prefill_bytes("tre")
gen = inf.generate(4, 16, 7)

ckpt_bytes = run.encode_checkpoint("fixture_py_v1")
restored_bytes = trellis.DecoderRun.decode_checkpoint(ckpt_bytes, "fixture_py_v1")
assert restored_bytes.params_list() == params
assert restored_bytes.step == run.step
assert restored_bytes.revision == run.revision

# Mismatched data_id rejects without corrupting state
rejected = False
try:
    trellis.DecoderRun.decode_checkpoint(ckpt_bytes, "wrong_id")
except ValueError:
    rejected = True
assert rejected

with tempfile.TemporaryDirectory() as tmp:
    ckpt_path = os.path.join(tmp, "decoder.tflx")
    run.save_checkpoint("fixture_py_v1", ckpt_path)
    reloaded = trellis.DecoderRun.load_checkpoint(ckpt_path, "fixture_py_v1")
    inf_reloaded = trellis.DecoderInference.load(ckpt_path, 16)
    inf_reloaded.prefill_bytes("tre")
    gen2 = inf_reloaded.generate(4, 16, 7)
    assert reloaded.params_list() == params
    assert inf_reloaded.tokens() == inf.tokens()
    assert gen2.stop_reason == gen.stop_reason

# alloc_with_params copies input values independently
custom_in = list(params)
copied_run = model.alloc_with_params(custom_in, step=rep.step, revision=rep.revision, cursor=run.cursor, rng_state=run.rng_state)
custom_in[0] = -1234.0
assert copied_run.params_list()[0] == params[0]

tokens = inf.tokens()
scores = inf.scores()
step = rep.step
revision = rep.revision
cursor = rep.cursor
rng_state = rep.rng_state
loss = rep.loss
inf_stop = gen.stop_reason
"#;
        let     res = py.run( &std::ffi::CString::new( code).unwrap(), None, Some( &locals));
        if let Err( err) = res
        {
            err.print( py);
            jeeves_assert!( ctx, false, "Embedded Python Labyrinth parity script failed");
        }
        let     pyStep: u64 = locals.get_item( "step").unwrap().unwrap().extract().unwrap();
        let     pyRev: u64 = locals.get_item( "revision").unwrap().unwrap().extract().unwrap();
        let     pyCursor: u32 = locals.get_item( "cursor").unwrap().unwrap().extract().unwrap();
        let     pyRng: u64 = locals.get_item( "rng_state").unwrap().unwrap().extract().unwrap();
        let     pyValLoss: f32 = locals.get_item( "val_loss").unwrap().unwrap().extract().unwrap();
        let     pyParams: Vec< f32> = locals.get_item( "params").unwrap().unwrap().extract().unwrap();
        let     pyTokens: Vec< u32> = locals.get_item( "tokens").unwrap().unwrap().extract().unwrap();
        let     pyScores: Vec< f32> = locals.get_item( "scores").unwrap().unwrap().extract().unwrap();
        let     pyStop: String = locals.get_item( "inf_stop").unwrap().unwrap().extract().unwrap();
        jeeves_assert_eq!( ctx, pyStep, rustRep.step);
        jeeves_assert_eq!( ctx, pyRev, rustRep.revision);
        jeeves_assert_eq!( ctx, pyCursor, rustRep.cursor);
        jeeves_assert_eq!( ctx, pyRng, rustRep.rng_state);
        jeeves_assert_eq!( ctx, pyValLoss, rustValLoss);
        jeeves_assert_eq!( ctx, pyParams, rustParams);
        jeeves_assert_eq!( ctx, pyTokens, rustTokens);
        jeeves_assert_eq!( ctx, pyScores, rustScores);
        jeeves_assert_eq!( ctx, pyStop, format!( "{:?}", rustGen.stop_reason));
    });
});


//-------------------------------------------------------------------------------------------------
