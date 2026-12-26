# Chapter 4 — `xeom`: Exact Double-Precision 3D Geometry

- **Estimated Runtime:** ~7 minutes
- **Audience:** Beginners curious about 3D math, tolerances, and analytic CAD checks
- **Prerequisites:** Chapter 3
- **Companion Files:** [src/atrium/xeom/mod.rs](../../src/atrium/xeom/mod.rs), [curve.rs](../../src/atrium/xeom/curve.rs), [surface.rs](../../src/atrium/xeom/surface.rs), [diagnosis.rs](../../src/atrium/xeom/diagnosis.rs)

## Learning Goals
- Understand why Trellis separates **model coordinates (`f64`)** from **display coordinates (`f32`)**.
- Learn how `Frame3`, curves (`Line3`, `Ellipse3`, `Trim3`), and surfaces (`Plane3`, `Cylinder3`, `Sphere3`) compose.
- See why a naive zero check breaks on rotated frames—and how `xeom` handles tilted bores and near-axis ambiguity.

---

## Script

### [00:00 – 01:00] Why Not Just Use Screen Triangles?
**[VISUAL / ON-SCREEN]**
Zoom in on a circle made of 12 flat segments next to a mathematically smooth circle. Measure the gap at the flat chord vs the exact curve. Title: **Chapter 4: `xeom` — Analytic 3D Geometry**.

**[NARRATION]**
When a graphics card draws a circle, it breaks it into tiny flat triangles. That's great for drawing fast—but terrible if you want to measure a real wall thickness down to a thousandth of a millimeter, or place a part a billion units away from the origin.
**`xeom`** is Trellis's pure double-precision (`f64`) geometry kernel. It carries zero meshes and zero viewport scaling—just exact frames, curves, surfaces, intersections, and tolerances.

---

### [01:00 – 02:45] Frames, Curves, and Surfaces
**[VISUAL / ON-SCREEN]**
3D axes icon (`Frame3`: origin + orthonormal `X`, `Y`, `Z`). Attach a `Line3`, an `Ellipse3`, and a highlighted interval `Trim3` (`t ∈ [0, 1]`). Then show `Plane3`, `Cylinder3`, and `Sphere3` with surface normals pointing outward.

**[NARRATION]**
Everything in `xeom` starts with a **`Frame3`**: a 3D origin point plus three perpendicular unit axes. `ToWorld` and `ToLocal` let you move cleanly between a part's own coordinate system and the world.

Curves implement `ICurve3`, returning both a point and its tangent derivative `dt`. **`Line3`** is parameterized by length. **`Ellipse3`** covers both circles and ellipses. And **`Trim3`** borrows any curve over a start-to-end interval so you can walk forward or reversed without copying geometry.

Surfaces implement `ISurface3`: **`Plane3`**, **`Cylinder3`**, and **`Sphere3`**. Each gives you `Eval`, `Project`, and exact `SignedDistance`.

**[CALLOUT / TEXT OVERLAY]**
`xeom primitives: Frame3 · Line3, Ellipse3, Trim3 · Plane3, Cylinder3, Sphere3`

---

### [02:45 – 04:30] The Near-Axis Ambiguity Trap
**[VISUAL / ON-SCREEN]**
Show a cylinder centered at `(1000, -2000, 3000)` along an oblique axis. Place a point on the axis, apply a tiny floating-point nudge of `1e-12`, and show an angle needle spinning wildly before a red `AmbiguousProjection` badge locks it.

**[NARRATION]**
Here's a classic CAD bug: ask a cylinder for the angle of a point sitting *right on its axis*. Every angle from 0° to 360° is equally close—it's undefined!
If you only check `x == 0.0 && y == 0.0`, then after rotating a coordinate frame, floating-point roundoff can produce `x = 1e-15`, giving you a totally bogus angle!
`xeom` fixes this with **`AzimuthWithScale`**, using a scale-aware tolerance (`AZIMUTH_AMBIGUITY_REL = 1e-13`). Near the axis, cylinders and ellipses honestly return `GeomError::AmbiguousProjection` instead of lying to you.

**[CALLOUT / TEXT OVERLAY]**
`AZIMUTH_AMBIGUITY_REL = 1e-13 → Err(GeomError::AmbiguousProjection)`

---

### [04:30 – 06:20] Worked Example: Clearance of a Tilted Bore
**[VISUAL / ON-SCREEN]**
Side-view diagram:
- Vertical wall at `X = 0`
- Tilted bore of radius `2.0`, starting at `X = 10.0`, leaning `0.6` units toward the wall per unit of travel along its axis
- Axial interval `v ∈ [-2, 5]`
- At `v = 5`: center is at `X = 10 - 0.6 × 5 = 7.0`, projected radius onto wall normal is `2.0 × 0.8 = 1.6`
- Minimum signed gap: **`7.0 − 1.6 = 5.4`**

**[NARRATION]**
Let's check a concrete tilted bore.
A wall sits at `X = 0`. A bore of radius `2` starts at `X = 10` and leans toward the wall at `0.6` units per unit of axial travel.
If you only checked the bore at `v = 0`, you'd miss that it gets closer at the far end!
So in `diagnosis.rs`, the unbounded **`CheckWallToCylinderGap`** now *refuses* non-parallel bores with `GeomError::OutsideDomain`. For a tilted bore, you explicitly call **`CheckWallToCylinderGapInRange(wall, bore, -2.0, 5.0, min_wall)`**. Because signed distance is linear along the axis, the minimum is guaranteed to sit at an endpoint: at `v = 5`, the center is at `7.0`, the projected radius is `1.6`, and the true minimum wall gap is **`5.4`**.

**[CALLOUT / TEXT OVERLAY]**
`At v = 5: center_x (7.0) − projected radius (1.6) = 5.4`

---

### [06:20 – 07:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Highlight **`atrium / fleck`** and preview a sketch of `plate-two-holes.tflx`.

**[NARRATION]**
With exact math in place, we can draw real 2D sketches, extrude them into closed 3D solids, inspect thin walls, and undo edits cleanly. That's **Chapter 5: `fleck`**.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `CheckWallToCylinderGap` reject a tilted bore? (*Because an unbounded tilted cylinder has no finite minimum clearance without an axial interval `[v_min, v_max]`.*)
- **Try it:** Run `cargo test -p trellis --lib -- TiltedBoreAndNearAxisProjection` to verify every number from this chapter.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`src/atrium/xeom/`)

| File | Key Types / Functions | Responsibility |
| --- | --- | --- |
| `mod.rs` | `GeomError`, `Tolerance` (`SKETCH`), `Finite`, `Radius` | Shared error enum (`NonFinite`, `UnresolvedHits`, `ZeroDirection`, `ParallelAxes`, `InvalidFrame`, `InvalidTolerance`, `InvalidRadius`, `InvalidTrim`, `OutsideDomain`, `AmbiguousProjection`, `EmptyInput`) and scalar validators. |
| `frame.rs` | `Frame3`, `Point3`, `Unit` | Orthonormal right-handed 3D frame (`Origin`, `X`, `Y`, `Z`), `Compose`, `ToWorld`, `ToLocal`, `FromNormal`, and conversions with `fleck::SketchPlane`. |
| `bounds.rs` | `Bounds3` | Double-precision AABB with `FromPoints`, `Intersection`, `Union`, and `Extent`. |
| `curve.rs` | `ICurve3`, `CurveSample`, `Line3`, `Ellipse3`, `Trim3`, `AZIMUTH_AMBIGUITY_REL`, `AzimuthWithScale` | Analytic 3D curves returning `(point, dt)`, normalized trim intervals `[0, 1]`, and scale-aware azimuth ambiguity checks. |
| `surface.rs` | `ISurface3`, `SurfaceSample`, `Uv`, `Plane3`, `Cylinder3`, `Sphere3` | Analytic surfaces supporting `Eval`, `Project`, and exact `SignedDistance` with scale-aware pole/axis ambiguity handling. |
| `intersect.rs` | `LineHit`, `LineIntersection`, `LineRelation`, `PlaneIntersection` | Exact line-line (`ClosestTo`), line-plane, and plane-plane intersection classifications. |
| `diagnosis.rs` | `WallGapReport`, `CheckWallToCylinderGap`, `CheckWallToCylinderGapInRange`, `CheckAxisAlignment` | Parallel-only unbounded wall-to-cylinder clearance, bounded endpoint-exact tilted-bore clearance, and axis-alignment checks. |
| `_tests.rs` | 10+ `jeeves_test!` cases | `RigidPlacement`, `SketchPlaneRoundTrip`, `TranslatedCubeBounds`, `DirectedCurveIntervals`, `SurfaceParametersAndNormals`, `PlaneIntersections`, `TiltedBoreAndNearAxisProjection`, `PlateWallDiagnosis`. |

### Data Flow Diagram

```mermaid
flowchart LR
    Plane["SketchPlane (fleck)"] -- "try_from" --> Frame["Frame3 (frame.rs)"]
    Frame --> Curve["Line3 / Ellipse3 / Trim3 (curve.rs)"]
    Frame --> Surf["Plane3 / Cylinder3 / Sphere3 (surface.rs)"]
    Surf --> Diag["CheckWallToCylinderGapInRange (diagnosis.rs)"]
    Curve --> Isect["LineRelation / PlaneIntersection (intersect.rs)"]
    Diag --> Report["WallGapReport { signed_gap, passes }"]
```
