# Xeom 3D geometry

A hole runs through a plate along the Z axis. Its center is 8 mm from the left wall. If the radius increases from 5 to 6 mm, how much material remains? At the closest point, the gap falls from 3 to 2 mm. Moving the center to 9 mm would restore the original gap.

Xeom can check this using a plane and a cylinder. Neither needs a triangle mesh. With the [Trellis toolchain and cached dependencies](../README.md#run-one-small-check) installed, open a terminal in the folder containing `Cargo.toml` and run the CPU tests.

```powershell
cargo test --offline -p trellis --no-default-features --features tests --lib xeom::
```

Look for `PlateWallMeasurement ... ok` and a passing summary. [All Xeom fixtures](../../src/atrium/xeom/_tests.rs)

## Measure the gap

This Rust example uses millimetres throughout. The plane at X = 0 faces right. Angle zero is on the cylinder's right. Half a turn, or π radians, reaches the left side. The height of 4 mm picks a point halfway through an 8 mm plate. This particular choice of closest point follows from the parallel wall and bore axis.

```rust
use trellislib::xeom::{ Cylinder3, Frame3, GeomError, ISurface3, Plane3, Point3, Uv };

fn  Gap() -> Result< f64, GeomError>
{
    let     world = Frame3::WORLD;
    let     wall = Plane3::New( Frame3::FromNormal( Point3::ORIGIN, world.X())?);
    let     placement = Frame3::New( Point3::New( 8.0, 20.0, 0.0), world.X(), world.Y())?;
    let     bore = Cylinder3::New( placement, 6.0)?;
    let     left = bore.Eval( Uv { u: std::f64::consts::PI, v: 4.0 })?;
    return wall.SignedDistance( left.point);
}
```

The result is `Ok(2.0)`. A negative distance would put this sample on the other side of the plane. A general minimum wall search over trimmed faces belongs to a later modeling layer.

## Pick a geometric operation

| Goal | Public API and conventions |
| --- | --- |
| Position a part | [Point3 and Frame3](../../src/atrium/xeom/frame.rs) use double precision. Subtract two points to get a `Vector3`, Trellis's `Vex3d`. `Frame3::New` keeps the X direction, orthogonalizes the Y hint and builds a right-handed basis. `parent.Compose(child)` places the child in the parent. `ToLocal` undoes `ToWorld`. |
| Use a sketch | [Frame3::try_from(sketchPlane)](../../src/atrium/fleck/sketch.rs) checks the entire basis. A scaled, skewed or reflected workplane requires an explicit correction. Convert back with `SketchPlane::from(frame)`. |
| Compare boxes | [Bounds3](../../src/atrium/xeom/bounds.rs) reduces a borrowed `Arr` of points. Put both inputs in the same frame first. Touching boxes share a zero-thickness intersection. Separated boxes return `None`. Overlapping boxes alone cannot establish solid interference. |
| Follow a path | [ICurve3](../../src/atrium/xeom/curve.rs) returns a point and its derivative. A line uses signed distance, an ellipse uses radians. `Ellipse3::Circle` sets both radii equal. `AngleOf` recovers the radial angle, which generally differs from a nearest-point calculation on an ellipse. |
| Reuse a curve | `Trim3` borrows the original curve and maps 0 and 1 to its chosen endpoints. Reversing the interval reverses its derivative. For an arc crossing angle zero, use an unwrapped end angle, for example 350° to 370° converted to radians. |
| Inspect a surface | [ISurface3](../../src/atrium/xeom/surface.rs) returns the point, two rates of change and a unit normal. Plane coordinates are distances. Cylinder coordinates are angle and height. Sphere coordinates are longitude and latitude. `Project` returns principal parameters. A cylinder axis or sphere center has multiple closest points and returns `AmbiguousProjection`. |
| Compare lines | `Line3::ClosestTo` distinguishes crossing, skew, parallel and coincident lines. Skew lines pass one another without meeting. For crossing and skew lines, the result retains a point and parameter on each line, so each can be checked against its own trim. |
| Intersect objects | [Intersection queries](../../src/atrium/xeom/intersect.rs) cover line against plane, sphere or cylinder and plane against plane. A line extends both ways. Negative parameters are valid. Two hits are ordered by parameter. Tangency and coincidence have distinct results. If rounding collapses two distinct hits, `UnresolvedHits` signals that the caller should move the origin closer to the feature. |

Choose one model unit for all positions, radii and linear tolerances. `Tolerance::New(linear, angularSin)` separates an absolute length from the sine of an angular threshold. A nearly parallel line is classified using its separation at the origin. A near-tangent result reports the line's closest approach within the length tolerance. Choose tolerances smaller than the features you need to distinguish. Invalid inputs and numerical failures return [GeomError](../../src/atrium/xeom/mod.rs) separately from an empty result.

## Relationship to XPlus2k and Fleck

Xeom takes inspiration from XPlus2k's Mandrel curve and surface contracts, its parameter mappings and Capstan's analytic implementations. Here the geometry consists of small Rust values. A trimmed interval borrows a curve, and evaluations return records by value. No XPlus2k installation is needed.

Keep these values in the physical coordinate frame. Fleck's [display assets](../../src/atrium/fleck/geometry.rs) can center and scale different parts independently. Using their vertex positions directly would lose relative placement. The [translated cube failure](../plans/solid-modeling-and-diagnosis.md#a-failure-to-fix-before-trusting-solids) remains a separate mesh issue.

Xeom currently supplies analytic geometry. Future topology can associate curves with edges and surfaces with faces while owning adjacency, winding, trimming loops and identity. Splines, general surface intersections, solid construction and Boolean operations remain outside this module.
