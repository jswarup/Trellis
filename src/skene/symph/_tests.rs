// _tests.rs -----------------------------------------------------------------------------------
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test };
// mod.rs ---------------------------------------------------------------------------------------------------------
use crate::symph::compshade::{ Collatz, CollatzElem, DoubleElem, HashToFloat, PointCloudElem, VectorAddElem, WangHash };
use crate::symph::vertshade::{ CameraUniforms, Vec3, VertexTransformPos };

// Symph component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------
// Symph Compute Shader Tests
jeeves_test!( Symph, WangHashDeterminism, |ctx| {
    let     h0 = WangHash( 0);
    let     h1 = WangHash( 1);
    jeeves_assert!( ctx, h0 != h1);
    jeeves_assert_eq!( ctx, WangHash( 0), h0);
    jeeves_assert_eq!( ctx, WangHash( 1), h1);
});
jeeves_test!( Symph, HashToFloatRange, |ctx| {
    for seed in 0..100 {
        let     h = WangHash( seed);
        let     f = HashToFloat( h);
        jeeves_assert!( ctx, ( 0.0..1.0).contains( &f));
    }
});
jeeves_test!( Symph, CollatzKnownValues, |ctx| {
    jeeves_assert_eq!( ctx, Collatz( 0), u32::MAX);
    jeeves_assert_eq!( ctx, Collatz( 1), 0);
    jeeves_assert_eq!( ctx, Collatz( 2), 1);
    jeeves_assert_eq!( ctx, Collatz( 3), 7);
    jeeves_assert_eq!( ctx, Collatz( 6), 8);
    jeeves_assert_eq!( ctx, Collatz( 7), 16);
});
jeeves_test!( Symph, ElementWiseKernels, |ctx| {
    let     mut dbl = [1.0f32, 2.5, -3.0];
    DoubleElem( 0, ( &mut dbl).into());
    DoubleElem( 1, ( &mut dbl).into());
    DoubleElem( 2, ( &mut dbl).into());
    DoubleElem( 99, ( &mut dbl).into());                               // out-of-bounds safe
    jeeves_assert_eq!( ctx, dbl[0], 2.0);
    jeeves_assert_eq!( ctx, dbl[1], 5.0);
    jeeves_assert_eq!( ctx, dbl[2], -6.0);
    let     a = [1.0f32, 2.0, 3.0];
    let     b = [10.0f32, 20.0, 30.0];
    let     mut out_add = [0.0f32; 3];
    for i in 0..3 {
        VectorAddElem( i as u32, ( &a).into(), ( &b).into(), ( &mut out_add).into());
    }
    jeeves_assert_eq!( ctx, out_add[0], 11.0);
    jeeves_assert_eq!( ctx, out_add[1], 22.0);
    jeeves_assert_eq!( ctx, out_add[2], 33.0);
    let     inp = [1u32, 2, 3, 6];
    let     mut out_col = [0u32; 4];
    for i in 0..4 {
        CollatzElem( i as u32, ( &inp).into(), ( &mut out_col).into());
    }
    jeeves_assert_eq!( ctx, out_col[0], 0);
    jeeves_assert_eq!( ctx, out_col[1], 1);
    jeeves_assert_eq!( ctx, out_col[2], 7);
    jeeves_assert_eq!( ctx, out_col[3], 8);
    let     mut pt = [0.0f32; 4];
    PointCloudElem( 0, ( &mut pt).into());
    jeeves_assert!( ctx, pt[0] >= -20.0 && pt[0] <= 20.0);
    jeeves_assert!( ctx, pt[1] >= -20.0 && pt[1] <= 20.0);
    jeeves_assert!( ctx, pt[2] >= -20.0 && pt[2] <= 20.0);
    jeeves_assert_eq!( ctx, pt[3], 1.0);
});

//-------------------------------------------------------------------------------------------------
// Symph Vertex Shader Tests
jeeves_test!( Symph, PreparedCameraProjection, |ctx| {
    use crate::symph::CameraProjection;
    let values  = [0.0, std::f32::consts::FRAC_PI_2, 2.0, 5.0, -7.0, 4.0, 10.0,
                   100.0, 80.0, 1.0, 2.0, 3.0, 2.0];
    let camera  = CameraUniforms::FromValues( ( &values).into()).unwrap();
    jeeves_assert_eq!( ctx, camera.Values(), values);
    jeeves_assert!( ctx, CameraUniforms::FromValues( crate::silo::Arr::Empty()).is_none());
    let projection  = CameraProjection::New( &camera);
    let point       = Vec3 { x: 2.0, y: 4.0, z: 6.0 };
    let screen      = projection.Project( &point);
    let clip        = projection.Transform( &point);
    jeeves_assert!( ctx, ( screen[0] - 61.0).abs() < 1e-4);
    jeeves_assert!( ctx, ( screen[1] - 29.0).abs() < 1e-4);
    jeeves_assert!( ctx, ( screen[5] - 0.755).abs() < 1e-4);
    jeeves_assert!( ctx, ( clip.clipPos.x - 0.22).abs() < 1e-4);
    jeeves_assert!( ctx, ( clip.clipPos.y + 0.275).abs() < 1e-4);
    jeeves_assert!( ctx, ( clip.clipPos.z + 0.005).abs() < 1e-4);
    let camera      = CameraUniforms::default();
    let projection  = CameraProjection::New( &camera);
    let atCamera    = projection.Project( &Vec3 { x: 1.0, y: 2.0, z: -500.0 });
    jeeves_assert!( ctx, atCamera[0].is_finite() && atCamera[1].is_finite());
    let mut untouched   = [7.0_f32; 4];
    PointCloudElem( u32::MAX, ( &mut untouched).into());
    jeeves_assert_eq!( ctx, untouched, [7.0; 4]);
});

jeeves_test!( Symph, VertexTransformPosProjection, |ctx| {
    let     cam = CameraUniforms::default();
    let     pos = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let     res = VertexTransformPos( &pos, &cam);
    jeeves_assert!( ctx, ( res.clipPos.x).abs() < 1e-4);
    jeeves_assert!( ctx, ( res.clipPos.y).abs() < 1e-4);
    jeeves_assert_eq!( ctx, res.clipPos.w, 1.0);
    jeeves_assert!( ctx, res.depthFactor > 0.0);
    jeeves_assert!( ctx, res.ptSize > 0.0);
});

//-------------------------------------------------------------------------------------------------
// Console & Example Tests
jeeves_test!( Symph, SymphConsoleReport, Console, |ctx| {
    let     h = WangHash( 42);
    let     f = HashToFloat( h);
    let     c = Collatz( 27);
    jeeves_println!(
        ctx,
        "         [Symph] WangHash(42) = 0x{:08X}, HashToFloat = {:.4}, Collatz(27) = {}",
        h,
        f,
        c
    );
    jeeves_assert!( ctx, c > 0);
});
jeeves_test!( Symph, SymphPipelineExample, XplrExample, |ctx| {
    let     cam = CameraUniforms::default();
    let     p = Vec3 {
        x: 10.0,
        y: 5.0,
        z: 20.0,
    };
    let     res = VertexTransformPos( &p, &cam);
    jeeves_println!(
        ctx,
        "         [Example] Vertex transformed to clipPos=({:.3}, {:.3}, {:.3}), ptSize={:.2}",
        res.clipPos.x,
        res.clipPos.y,
        res.clipPos.z,
        res.ptSize
    );
    jeeves_assert!( ctx, res.ptSize > 0.0);
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Evaluate shared shader math", "example://Symph/SymphPipelineExample", "txt",
        format!( "Point (10, 5, 20) -> clip ({:.3}, {:.3}, {:.3}) with size {:.2}\nCollatz(27): {} steps\nWangHash(42): {:#010x}",
            res.clipPos.x, res.clipPos.y, res.clipPos.z, res.ptSize, Collatz( 27), WangHash( 42)),
    )));
});

//-------------------------------------------------------------------------------------------------
