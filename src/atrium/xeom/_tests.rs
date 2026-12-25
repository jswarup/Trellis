// _tests.rs --------------------------------------------------------------------------------------
use std::f64::consts::{ FRAC_PI_2, PI, TAU };

use super::*;
use crate::fleck::{ SketchPlane, SketchPoint };
use crate::silo::Arr;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

// Independent checks of placements, parameter conventions and geometric classifications.

//-------------------------------------------------------------------------------------------------

const WORLD: Frame3 = Frame3::WORLD;
const O: Point3 = Point3::ORIGIN;

// Use explicit model and angular tolerances in query fixtures.
fn  Tol() -> Tolerance
{
    return Tolerance::New( 1e-9, 1e-12).unwrap();
}

// Translate an XY frame without changing its basis.
fn  At( x: f64, y: f64, z: f64) -> Frame3
{
    return Frame3::New( Point3::New( x, y, z), WORLD.X(), WORLD.Y()).unwrap();
}

jeeves_test!( Xeom, RigidPlacement, |ctx| {
    let     parent = Frame3::New( Point3::New( 5.0, 2.0, 1.0), WORLD.Y(), -WORLD.X()).unwrap();
    let     child = At( 10.0, 0.0, 0.0);
    let     frame = parent.Compose( child).unwrap();
    let     p = Point3::New( 2.0, 3.0, 4.0);
    jeeves_assert_eq!( ctx, frame.ToWorld( p), Point3::New( 2.0, 14.0, 5.0));
    jeeves_assert_eq!( ctx, frame.ToWorld( p), parent.ToWorld( child.ToWorld( p)));
    jeeves_assert_eq!( ctx, frame.ToLocal( frame.ToWorld( p)), p);
    jeeves_assert_eq!( ctx, frame.ToWorldVector( WORLD.X()), WORLD.Y());
    let     normal = Vector3::New3( 2.0, -3.0, 4.0);
    let     oblique = Frame3::FromNormal( p, normal).unwrap();
    jeeves_assert!( ctx, oblique.Z().Dot( &normal.Normalized().unwrap()) > 1.0 - 1e-14);
    jeeves_assert!( ctx, oblique.ToLocal( oblique.ToWorld( p)).Distance( p) < 1e-13);
});

jeeves_test!( Xeom, SketchPlaneRoundTrip, |ctx| {
    let     plane = SketchPlane::Xz().WithOffset( 8.0);
    let     frame = Frame3::try_from( plane).unwrap();
    let     point = Plane3::New( frame).Eval( Uv { u: 3.0, v: 4.0 }).unwrap().point;
    jeeves_assert_eq!( ctx, point, Point3::from( plane.ProjectTo3d( SketchPoint::New( 3.0, 4.0))));
    jeeves_assert_eq!( ctx, SketchPlane::from( frame), plane);
    let     reflected = SketchPlane { _Normal: [0.0, -1.0, 0.0], ..plane };
    let     scaled = SketchPlane { _U: [2.0, 0.0, 0.0], ..plane };
    jeeves_assert_eq!( ctx, Frame3::try_from( reflected), Err( GeomError::InvalidFrame));
    jeeves_assert_eq!( ctx, Frame3::try_from( scaled), Err( GeomError::InvalidFrame));
});

jeeves_test!( Xeom, TranslatedCubeBounds, |ctx| {
    let     cube = |x| {
        let     frame = At( x, 0.0, 0.0);
        let     corners = [frame.ToWorld( O), frame.ToWorld( Point3::New( 20.0, 20.0, 20.0))];
        Bounds3::FromPoints( Arr::from( &corners)).unwrap()
    };
    let     a = cube( 0.0);
    let     overlap = a.Intersection( cube( 10.0)).unwrap();
    jeeves_assert_eq!( ctx, overlap.Min().x, 10.0);
    jeeves_assert_eq!( ctx, overlap.Extent(), Vector3::New3( 10.0, 20.0, 20.0));
    jeeves_assert_eq!( ctx, a.Intersection( cube( 20.0)).unwrap().Extent().X(), 0.0);
    jeeves_assert_eq!( ctx, a.Intersection( cube( 40.0)), None);
    jeeves_assert_eq!( ctx, a.Union( cube( 40.0)).Max().x, 60.0);
    let     distant = At( 1e9, 0.0, 0.0);
    let     small = distant.ToWorld( Point3::New( 0.001, 0.0, 0.0));
    jeeves_assert!( ctx, ( small.Distance( distant.Origin()) - 0.001).abs() < 1e-7);
});

jeeves_test!( Xeom, DirectedCurveIntervals, |ctx| {
    let     line = Line3::New( O, WORLD.X() * 10.0).unwrap();
    let     edge = Trim3::New( &line, 2.0, 6.0).unwrap();
    let     sample = edge.Eval( 0.25).unwrap();
    jeeves_assert_eq!( ctx, sample.point, Point3::New( 3.0, 0.0, 0.0));
    jeeves_assert_eq!( ctx, sample.dt, WORLD.X() * 4.0);
    jeeves_assert_eq!( ctx, line.Project( sample.point + WORLD.Z()).unwrap(), 3.0);
    jeeves_assert_eq!( ctx, edge.Reversed().Eval( 0.75).unwrap().dt, -sample.dt);
    jeeves_assert_eq!( ctx, edge.Eval( -0.1), Err( GeomError::OutsideDomain));
    jeeves_assert!( ctx, Trim3::New( &line, 2.0, 2.0).is_err());
    let     ellipse = Ellipse3::New( WORLD, 3.0, 2.0).unwrap();
    let     arc = Trim3::New( &ellipse, TAU - FRAC_PI_2, TAU + FRAC_PI_2).unwrap();
    let     seam = arc.Eval( 0.5).unwrap();
    jeeves_assert!( ctx, seam.point.Distance( Point3::New( 3.0, 0.0, 0.0)) < 1e-13);
    jeeves_assert!( ctx, ( seam.dt - WORLD.Y() * TAU).Magnitude() < 1e-13);
    let     angle = ellipse.AngleOf( ellipse.Eval( -0.4).unwrap().point).unwrap();
    jeeves_assert!( ctx, ( angle - ( TAU - 0.4)).abs() < 1e-13);
});

jeeves_test!( Xeom, SurfaceParametersAndNormals, |ctx| {
    let     frame = Frame3::FromNormal( Point3::New( 8.0, 20.0, 0.0), WORLD.Y()).unwrap();
    let     plane = Plane3::New( frame);
    let     cylinder = Cylinder3::New( frame, 6.0).unwrap();
    let     sphere = Sphere3::New( frame, 6.0).unwrap();
    let     mut check = |surface: &dyn ISurface3| {
        let     uv = Uv { u: 1.1, v: 0.4 };
        let     s = surface.Eval( uv).unwrap();
        let     q = s.point + s.normal * 2.0;
        let     projected = surface.Project( q).unwrap();
        jeeves_assert!( ctx, ( projected.u - uv.u).abs() < 1e-12);
        jeeves_assert!( ctx, ( projected.v - uv.v).abs() < 1e-12);
        jeeves_assert!( ctx, ( surface.SignedDistance( q).unwrap() - 2.0).abs() < 1e-12);
        jeeves_assert!( ctx, s.du.Cross( &s.dv).Dot( &s.normal) > 0.0);
    };
    check( &plane);
    check( &cylinder);
    check( &sphere);
    let     pole = sphere.Eval( Uv { u: PI, v: FRAC_PI_2 }).unwrap();
    jeeves_assert_eq!( ctx, pole.normal, WORLD.Y());
    jeeves_assert_eq!( ctx, pole.du.Magnitude(), 0.0);
    jeeves_assert_eq!( ctx, sphere.Project( pole.point).unwrap().u, 0.0);
    jeeves_assert_eq!( ctx, sphere.Project( frame.Origin()), Err( GeomError::AmbiguousProjection));
    jeeves_assert_eq!( ctx, cylinder.Project( frame.Origin()), Err( GeomError::AmbiguousProjection));
    jeeves_assert_eq!( ctx, cylinder.SignedDistance( frame.Origin()).unwrap(), -6.0);
    jeeves_assert_eq!( ctx, sphere.Eval( Uv { u: 0.0, v: PI }), Err( GeomError::OutsideDomain));
});

jeeves_test!( Xeom, PlaneIntersections, |ctx| {
    let     top = Plane3::New( At( 0.0, 0.0, 8.0));
    let     side = Plane3::New( Frame3::FromNormal( Point3::New( 3.0, 0.0, 0.0), WORLD.X()).unwrap());
    let     PlaneIntersection::Line( line) = top.IntersectPlane( side, Tol()).unwrap() else {
        panic!( "Expected the line x=3, z=8");
    };
    jeeves_assert_eq!( ctx, line.Eval( 2.0).unwrap().point, Point3::New( 3.0, 2.0, 8.0));
    jeeves_assert_eq!( ctx, line.IntersectPlane( top, Tol()).unwrap(), LineIntersection::Coincident);
    let     base = Plane3::New( WORLD);
    jeeves_assert_eq!( ctx, top.IntersectPlane( base, Tol()).unwrap(), PlaneIntersection::Empty);
    jeeves_assert_eq!( ctx, top.IntersectPlane( top, Tol()).unwrap(), PlaneIntersection::Coincident);
    jeeves_assert_eq!( ctx, line.IntersectPlane( base, Tol()).unwrap(), LineIntersection::Empty);
    let     vertical = Line3::New( O, -WORLD.Z()).unwrap();
    let     hit = LineHit { t: -8.0, point: top.Frame().Origin() };
    jeeves_assert_eq!( ctx, vertical.IntersectPlane( top, Tol()).unwrap(), LineIntersection::Crossing( hit));
});

jeeves_test!( Xeom, LineAndRoundSurfaces, |ctx| {
    let     cylinder = Cylinder3::New( WORLD, 5.0).unwrap();
    let     sphere = Sphere3::New( WORLD, 5.0).unwrap();
    let     line = Line3::New( Point3::New( -10.0, 3.0, 0.0), WORLD.X()).unwrap();
    let     pair = line.IntersectSphere( sphere, Tol()).unwrap();
    jeeves_assert_eq!( ctx, pair, line.IntersectCylinder( cylinder, Tol()).unwrap());
    let     LineIntersection::Pair( a, b) = pair else { panic!( "Expected two crossings") };
    jeeves_assert!( ctx, ( a.t - 6.0).abs() < 1e-12 && ( b.t - 14.0).abs() < 1e-12);
    let     axial = Line3::New( Point3::New( 5.0, 0.0, 0.0), WORLD.Z()).unwrap();
    jeeves_assert_eq!( ctx, axial.IntersectCylinder( cylinder, Tol()).unwrap(), LineIntersection::Coincident);
    let     tangent = axial.IntersectSphere( sphere, Tol()).unwrap();
    jeeves_assert!( ctx, matches!( tangent, LineIntersection::Tangent( hit) if hit.t == 0.0));
    let     miss = Line3::New( Point3::New( 5.1, 0.0, 0.0), WORLD.Z()).unwrap();
    jeeves_assert_eq!( ctx, miss.IntersectSphere( sphere, Tol()).unwrap(), LineIntersection::Empty);
    let     diagonal = Line3::New( O, Vector3::New3( 1.0, 0.0, 1.0)).unwrap();
    let     LineIntersection::Pair( _, end) = diagonal.IntersectCylinder( cylinder, Tol()).unwrap() else {
        panic!( "Expected cylinder chord");
    };
    jeeves_assert!( ctx, end.point.Distance( Point3::New( 5.0, 0.0, 5.0)) < 1e-12);
});

jeeves_test!( Xeom, ClosestLineWitnesses, |ctx| {
    let     a = Line3::New( O, WORLD.X()).unwrap();
    let     b = Line3::New( Point3::New( 3.0, 4.0, 2.0), WORLD.Y()).unwrap();
    let     LineRelation::Skew { first, second, distance } = a.ClosestTo( b, Tol()).unwrap() else {
        panic!( "Expected skew lines");
    };
    jeeves_assert_eq!( ctx, first.t, 3.0);
    jeeves_assert_eq!( ctx, second.t, -4.0);
    jeeves_assert_eq!( ctx, distance, 2.0);
    jeeves_assert_eq!( ctx, second.point - first.point, WORLD.Z() * 2.0);
    let     parallel = Line3::New( O + WORLD.Y(), -WORLD.X()).unwrap();
    jeeves_assert_eq!( ctx, a.ClosestTo( parallel, Tol()).unwrap(), LineRelation::Parallel { distance: 1.0 });
    jeeves_assert_eq!( ctx, a.ClosestTo( a, Tol()).unwrap(), LineRelation::Coincident);
    let     near = Line3::New( O + WORLD.Z() * 1e-10, WORLD.Y()).unwrap();
    let     result = a.ClosestTo( near, Tol()).unwrap();
    jeeves_assert!( ctx, matches!( result, LineRelation::Crossing { first, second } if first.point != second.point));
});

jeeves_test!( Xeom, ToleranceClassification, |ctx| {
    let     exact = Tolerance::New( 0.0, 0.0).unwrap();
    let     sphere = Sphere3::New( WORLD, 1.0).unwrap();
    let     line = Line3::New( Point3::New( 0.0, 1.0 + 1e-10, 0.0), WORLD.X()).unwrap();
    jeeves_assert_eq!( ctx, line.IntersectSphere( sphere, exact).unwrap(), LineIntersection::Empty);
    jeeves_assert!( ctx, matches!( line.IntersectSphere( sphere, Tol()), Ok( LineIntersection::Tangent( _))));
    let     plane = Plane3::New( WORLD);
    let     shallow = Line3::New( O + WORLD.Z(), Vector3::New3( 1.0, 0.0, 1e-13)).unwrap();
    jeeves_assert_eq!( ctx, shallow.IntersectPlane( plane, Tol()).unwrap(), LineIntersection::Empty);
    jeeves_assert!( ctx, matches!( shallow.IntersectPlane( plane, exact), Ok( LineIntersection::Crossing( _))));
    let     distant = Line3::New( Point3::New( 1e20, 0.0, 0.0), WORLD.X()).unwrap();
    jeeves_assert_eq!( ctx, distant.IntersectSphere( sphere, Tol()), Err( GeomError::UnresolvedHits));
});

jeeves_test!( Xeom, PlateWallMeasurement, |ctx| {
    let     wall = Plane3::New( Frame3::FromNormal( O, WORLD.X()).unwrap());
    let     gap = |x, radius| {
        let     bore = Cylinder3::New( At( x, 20.0, 0.0), radius).unwrap();
        let     nearest = bore.Eval( Uv { u: PI, v: 4.0 }).unwrap().point;
        wall.SignedDistance( nearest).unwrap()
    };
    jeeves_assert_eq!( ctx, gap( 8.0, 5.0), 3.0);
    jeeves_assert_eq!( ctx, gap( 8.0, 6.0), 2.0);
    jeeves_assert_eq!( ctx, gap( 9.0, 6.0), 3.0);
});

jeeves_test!( Xeom, InvalidAndExtremeInputs, |ctx| {
    let     zero = Vector3::New3( 0.0, 0.0, 0.0);
    let     bad = Point3::New( f64::NAN, 0.0, 0.0);
    jeeves_assert_eq!( ctx, Line3::New( O, zero), Err( GeomError::ZeroDirection));
    jeeves_assert_eq!( ctx, Frame3::New( O, WORLD.X(), WORLD.X()), Err( GeomError::ParallelAxes));
    jeeves_assert_eq!( ctx, Sphere3::New( WORLD, -1.0), Err( GeomError::InvalidRadius));
    jeeves_assert_eq!( ctx, Ellipse3::Circle( WORLD, f64::NAN), Err( GeomError::NonFinite));
    jeeves_assert_eq!( ctx, Tolerance::New( 0.0, 1.0), Err( GeomError::InvalidTolerance));
    jeeves_assert_eq!( ctx, Tolerance::New( -1.0, 0.0), Err( GeomError::InvalidTolerance));
    jeeves_assert_eq!( ctx, Bounds3::FromPoints( Arr::from( &[O, bad])), Err( GeomError::NonFinite));
    let     big = Line3::New( O, WORLD.X() * f64::MAX).unwrap();
    let     tiny = Line3::New( O, WORLD.Z() * f64::MIN_POSITIVE).unwrap();
    jeeves_assert_eq!( ctx, big.Direction(), WORLD.X());
    jeeves_assert_eq!( ctx, tiny.Direction(), WORLD.Z());
    jeeves_assert_eq!( ctx, big.Eval( f64::INFINITY), Err( GeomError::NonFinite));
});

jeeves_test!( Xeom, PlateWallDiagnosis, XplrExample, |ctx| {
    let wall = Plane3::New( Frame3::FromNormal( O, WORLD.X()).unwrap());
    let bore_ok = Cylinder3::New(
        Frame3::New( Point3::New( 8.0, 20.0, 0.0), WORLD.X(), WORLD.Y()).unwrap(),
        5.0,
    ).unwrap();
    let bore_thin = Cylinder3::New(
        Frame3::New( Point3::New( 8.0, 20.0, 0.0), WORLD.X(), WORLD.Y()).unwrap(),
        6.5,
    ).unwrap();

    let rep_ok = CheckWallToCylinderGap( &wall, &bore_ok, 2.5).unwrap();
    jeeves_assert!( ctx, ( rep_ok.signed_gap - 3.0).abs() < 1e-12);
    jeeves_assert!( ctx, rep_ok.passes);

    let rep_thin = CheckWallToCylinderGap( &wall, &bore_thin, 2.5).unwrap();
    jeeves_assert!( ctx, ( rep_thin.signed_gap - 1.5).abs() < 1e-12);
    jeeves_assert!( ctx, !rep_thin.passes);

    let ax_a = Line3::New( O, WORLD.Z()).unwrap();
    let ax_b = Line3::New( Point3::New( 8.0, 20.0, 0.0), WORLD.Z()).unwrap();
    let align = CheckAxisAlignment( &ax_a, &ax_b, Tolerance::New( 1e-6, 1e-6).unwrap()).unwrap();
    jeeves_assert!(
        ctx,
        matches!( align, LineRelation::Parallel { distance } if ( distance - 8.0f64.hypot( 20.0)).abs() < 1e-9)
    );

    let summary = format!(
        "Xeom Analytic CAD Diagnosis\n\nWall-to-bore (r=5.0 mm): gap={:.3} mm (min 2.5 mm -> {})\nWall-to-bore (r=6.5 mm): gap={:.3} mm (min 2.5 mm -> {})\nAxis alignment: {:?}",
        rep_ok.signed_gap, rep_ok.passes,
        rep_thin.signed_gap, rep_thin.passes,
        align
    );
    return Ok( Box::new( crate::fenst::example::ExampleText::New(
        "Measure analytic wall clearance and axis alignment",
        "example://Xeom/PlateWallDiagnosis",
        "txt",
        summary,
    )));
});

jeeves_test!( Xeom, TiltedBoreAndNearAxisProjection, |ctx| {
    let wall = Plane3::New( Frame3::FromNormal( O, WORLD.X()).unwrap());
    // Tilted bore: axis leans toward the wall as `v` increases.
    let axis = Vector3::New3( -0.6, 0.0, 0.8);
    let tilted = Cylinder3::New( Frame3::FromNormal( Point3::New( 10.0, 0.0, 0.0), axis).unwrap(), 2.0).unwrap();
    // Unbounded check must refuse a non-parallel bore instead of sampling only v=0.
    jeeves_assert_eq!( ctx, CheckWallToCylinderGap( &wall, &tilted, 1.0), Err( GeomError::OutsideDomain));
    // Over v in [-2, 5], the closer end is v = 5: center_x = 10 - 3 = 7, projected radius = 2 * 0.8 = 1.6 -> 5.4.
    let bounded = CheckWallToCylinderGapInRange( &wall, &tilted, -2.0, 5.0, 5.0).unwrap();
    jeeves_assert!( ctx, ( bounded.signed_gap - 5.4).abs() < 1e-12);
    jeeves_assert!( ctx, bounded.passes);
    // Reversing the axis moves the minimum to the lower endpoint.
    let     reverse = Cylinder3::New( Frame3::FromNormal( tilted.Frame().Origin(), -axis).unwrap(), 2.0).unwrap();
    let     lower = CheckWallToCylinderGapInRange( &wall, &reverse, -5.0, 2.0, 5.5).unwrap();
    jeeves_assert!( ctx, ( lower.signed_gap - 5.4).abs() < 1e-12);
    jeeves_assert!( ctx, !lower.passes);
    // Reversing the interval must be rejected.
    jeeves_assert_eq!( ctx, CheckWallToCylinderGapInRange( &wall, &tilted, 5.0, -2.0, 5.0), Err( GeomError::InvalidTrim));
    // Perpendicular bore (axis parallel to wall normal): every azimuth gives identical gap equal to center x.
    let perp = Cylinder3::New( Frame3::FromNormal( Point3::New( 5.0, 0.0, 0.0), WORLD.X()).unwrap(), 2.0).unwrap();
    let perp_gap = CheckWallToCylinderGapInRange( &wall, &perp, 1.0, 4.0, 6.0).unwrap();
    jeeves_assert!( ctx, ( perp_gap.signed_gap - 6.0).abs() < 1e-12);
    jeeves_assert!( ctx, perp_gap.passes);

    // Oblique rotated frame with a point on the axis (subject to floating-point roundoff).
    let oblique = Frame3::FromNormal( Point3::New( 1e3, -2e3, 3e3), Vector3::New3( 2.0, -3.0, 4.0)).unwrap();
    let cyl = Cylinder3::New( oblique, 5.0).unwrap();
    let on_axis = oblique.ToWorld( Point3::New( 0.0, 0.0, 12.0));
    let roundoff = on_axis + oblique.X() * 1e-12;
    jeeves_assert_eq!( ctx, cyl.Project( on_axis), Err( GeomError::AmbiguousProjection));
    jeeves_assert_eq!( ctx, cyl.Project( roundoff), Err( GeomError::AmbiguousProjection));
    let     ellipse = Ellipse3::New( oblique, 3.0, 5.0).unwrap();
    jeeves_assert_eq!( ctx, ellipse.AngleOf( roundoff), Err( GeomError::AmbiguousProjection));
    let     sphere = Sphere3::New( oblique, 5.0).unwrap();
    jeeves_assert_eq!( ctx, sphere.Project( oblique.Origin()), Err( GeomError::AmbiguousProjection));
    jeeves_assert_eq!( ctx, sphere.Project( roundoff).unwrap().u, 0.0);
    // Off-axis point at normal distance still projects cleanly (modulo the 0 / 2π seam).
    let off_axis = oblique.ToWorld( Point3::New( 5.0, 0.0, 12.0));
    let uv = cyl.Project( off_axis).unwrap();
    jeeves_assert!( ctx, uv.u.min( TAU - uv.u) < 1e-12);
    jeeves_assert!( ctx, ( uv.v - 12.0).abs() < 1e-12);
});

//-------------------------------------------------------------------------------------------------
