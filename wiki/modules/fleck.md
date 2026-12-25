# Fleck: 3D Geometry Ingestion, Parametric Solid CAD & Asset Models

## Where does a triangle come from?

Imagine a file listing three positions and a face that connects them. A position gives a location in three dimensions. The face refers back to the positions to describe a surface. Many such faces together form a mesh. A point cloud, by comparison, records samples in space and can be displayed as individual dots.

Fleck turns source geometry into data the rest of Trellis can use. If you are following a file through the viewer, begin with import and the resulting positions and faces. The sections on extrusion and revolving answer a later question about how to *create* a solid from a shape. See the [viewer walkthrough](../geometry-viewer.md).

### Trace a face before importing a whole model

In the walkthrough’s triangle file, `f 1 2 3` refers to the first, second, and third position lines. OBJ numbers these positions from one. A program that stores them in an array starting at zero must resolve those references before it can draw a face. If you replace the third reference with `4` in a file that still has only three positions, you can see why an importer needs to check the face against its position list.

A prepared asset also needs to be easy to frame in the viewer. Fleck keeps the original bounds, meaning the minimum and maximum coordinates of the source, while preparing centered, scaled positions for rendering. That lets the viewer fit a model even when the original coordinates are far from the origin. Later sections cover generating geometry from a sketch. For example, pushing a closed shape through a distance is called **extrusion**. A rectangle extruded straight out of its plane gives you a box. [Geometry asset code](../../src/atrium/fleck/geometry.rs) · [Extrusion implementation](../../src/atrium/fleck/sketch_extrude.rs)

For measurements in model coordinates, convert a sketch workplane into a checked [Xeom frame](xeom.md). Xeom also evaluates curves and surfaces directly from their dimensions.

**Path:** [`src/atrium/fleck/`](../../src/atrium/fleck/)\
**Crate Member:** `trellis::fleck`  
**Status:** 3D Geometry & Solid Modeling Subsystem

---

## 1. Module Overview & Mission

`fleck` reads 3D assets and point clouds, edits sketches and builds meshes from sketch profiles. For the proposed editable solid model and the current limits of mesh operations, see the [solid modeling and diagnosis plan](../plans/solid-modeling-and-diagnosis.md).
- **3D Solid Sweep (`sketch_sweep.rs`)**: Sweeps 2D closed sketch profiles along arbitrary 3D spatial paths using Frenet-Serret and Bishop rotation-minimizing parallel transport frames.
- **3D Solid Loft (`sketch_loft.rs`)**: Lofts between multiple distinct planar cross-sections with parametric curve correspondence and smooth skin interpolation.
- **Constructive solid geometry** (`sketch_csg.rs`) offers [experimental Boolean operations](#42-combining-orthogonal-solids) on orthogonal extrusions and earlier Boolean results.
- **Extrusion and revolve** (`sketch_extrude.rs`, `sketch_revolve.rs`) extend a profile along the workplane normal or rotate it around the workplane X or Y axis.
- **Adaptive Sagitta Tessellation (`sketch_tessellate.rs`)**: Converts parametric curves into piecewise-linear chords respecting max sagitta chordal error tolerances.
- **Asset Normalization & Buffers (`geometry.rs`)**: Packs vertex positions, calculated surface normals, and triangle indices into flat GPU-ready buffers (`GeometryAsset`).

### Design Principles
- **Solid validity** requires checking that the surface encloses the intended volume without gaps or self-intersections. A successful mesh operation alone cannot establish that guarantee.
- **Contiguous Buffer Optimization**: Polygon vertex indices, coordinates, and computed surface normals are packed into flat `silo::Buff` arrays.
- **Torsion-Free Sweep Frames**: Uses Bishop rotation-minimizing frames along 3D sweep paths to prevent artificial twisting and degenerate self-intersections.
- **Decoupled Graphics**: `fleck` has zero dependency on `wgpu` or graphics hardware; it produces pure geometry DTOs ready for ingestion by `swarm::viewport`.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph SolidModeling
        Extrude[sketch_extrude.rs: Extrude Solid]
        Revolve[sketch_revolve.rs: Revolve Solid]
        Sweep[sketch_sweep.rs: 3D Sweep Frenet/Bishop]
        Loft[sketch_loft.rs: Multi-Profile Loft]
        CSG[sketch_csg.rs: Boolean Union/Diff/Intersect]
        Tessellate[sketch_tessellate.rs: Adaptive Sagitta]
        MeshGen[sketch_mesh.rs: Sketch Wireframe]
    end
    subgraph ExternalIngestion
        WaveObjIO[waveobjio.rs: Wavefront OBJ Parser]
        PtIO[ptio.rs: PTS Point Cloud Parser]
    end
    subgraph MathPrimitives
        Point[point.rs: Pt3f, Dir3f, BBox3f]
        Vex[vex.rs: Vertex Math, Cross/Dot Products]
    end
    subgraph AssetModels
        Geometry[geometry.rs: GeometryAsset & FleckGeometryAssetExt]
        SketchFlux[sketch_flux.rs: Flux Sketch Serialization]
        SketchIO[sketch_io.rs: Sketch Document Import/Export]
    end

    Extrude --> Geometry
    Revolve --> Geometry
    Sweep --> Geometry
    Loft --> Geometry
    CSG --> Geometry
    Tessellate --> Extrude
    MeshGen --> Geometry
    WaveObjIO --> Geometry
    PtIO --> Geometry
    Point --> Geometry
    Vex --> Geometry
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `sketch.rs`, `sketch_constraint.rs`, `sketch_dimension.rs`, `sketch_edit.rs`, `sketch_fillet.rs`, `sketch_geometry.rs`, `sketch_query.rs` | `SketchDocument`, `ConstraintSolver`, `SketchDimension`, `SketchPatch`, `SketchHistory`, `SketchFillet`, `SketchGeometry`, `SketchQuery` | Core 2D CAD models, iterative constraint relaxation (`ConstraintSolveSlot`), ISO/ANSI dimensions, undo/redo patches, corner fillets, analytic geometry, and snap queries. |
| `hinge.rs` | `HingeLink`, `CoupledLinkage`, `HingePose`, `LinkSpec` | Planar hinge dynamics and parallel multi-link chains behind `IStagedWork` and `CpuOutputPartition`. |
| `sketch_sweep.rs` | `SketchSweep` | 3D solid sweep extruding 2D profiles along a 3D guide path using normal-reorthogonalized frames (`SweepDocument`, `SweepSingleProfile`). |
| `sketch_loft.rs` | `LoftSection`, `SketchLoft` | 3D solid lofting across cross-sections using uniform arc-length resampling and linear quad skinning. |
| `sketch_csg.rs` | `CsgOp`, `SketchCsg`, `CsgSolid`, `CsgError` | Combine physical solids, preserve double-precision coordinates and distinguish an empty result from an unsupported operation. |
| `sketch_extrude.rs` | `SketchExtrude` | Extracts closed contours with source IDs and triangulates caps. |
| `extrusion.rs` | `Extrusion` | Owns the section, workplane, loop nesting, edge ranges, measurements and triangle-to-face mapping. |
| `sketch_revolve.rs` | `RevolveAxis`, `SketchRevolveOptions`, `SketchRevolve` | Rotational solid revolution around workplane `X` or `Y` axis with end-cap triangulation. |
| `sketch_tessellate.rs`| `SketchTessellate` | Adaptive polyline discretization of circles, arcs, and ellipses under pixel sagitta tolerance. |
| `sketch_mesh.rs` | `Sketch3dProjectionOptions`, `Sketch3dProjection` | Projects 2D sketch entities plus optional workplane grid and triad onto a 3D wireframe `GeometryAsset`. |
| `point.rs` | `Pt3f`, `WPt3f`, `Dir3f`, `WPt2f`, `BBox3f` | 3D/2D coordinate vectors, direction vectors, and axis-aligned bounding box calculations. |
| `vex.rs` | `IScalar`, `IVectorSpace`, `IInnerProductSpace`, `ICrossProduct`, `Vex<T, N>`, `Dot`, `Cross`, `Lerp` | Generic vector-space trait hierarchy and fixed-size / `Buff<T>` vector arithmetic. |
| `waveobjio.rs` | `WaveObjModel`, `Face`, `FaceVertex`, `WaveObjGrammar`, `ParseWaveObj*` | Shard-powered parser for Wavefront `.obj` files (vertices, normals, faces, triangulation). |
| `ptio.rs` | `RGB`, `PtsCloud`, `PtsPoint`, `PtsGrammar`, `ParsePts*` | High-speed parser for ASCII `.pts` LiDAR point clouds. |
| `e57.rs` | `E57Point`, `E57ScanInfo`, `E57Reader` (`Open`, `ScanCount`, `ScanInfo`, `TotalCount`, `Visit`, `VisitScan`, `IntoGeometry`) | Streaming CRC32C-verified ASTM E57 1.0 reader supporting single/multi-scan files, optional poses/metadata, `Float` (single/double), `Integer`, and `ScaledInteger` fields. |
| `geometry.rs` | `GeometryAsset`, `GeometryVertex`, `GeometryLabels`, `GeometrySamples`, `FleckGeometryAssetExt` | Normalized GPU-renderable mesh/point-cloud asset struct (`Vertices`, `Triangles`, `Edges`). |
| `sketch_flux.rs` | `SketchFlux` | `trellis.sketch` v1 `FluxFile` schema serialization (`Payload`, `File`, `Document`) for `SketchDocument`. |
| `sketch_io.rs` | `SketchIo` | Human-readable `.tsketch` serialization/parsing and SVG export (`SerializeSketch`, `ParseSketch`, `ExportSvg`). |

---

## 3. Core Data Structures & Types

### 3.1 `GeometryAsset`
The normalized asset representation consumed by `swarm::viewport`:
```rust
pub struct GeometryAsset {
    // Private fields accessed via Vertices(), Triangles(), Edges(), Labels(), Samples(),
    // Bounds(), WorldBounds(), VertexCount(), FaceCount(), IsPointCloud(), MaxDepth()
}
```
Constructed via `GeometryAsset::FromMesh`, `GeometryAsset::FromMeshF64`, `GeometryAsset::FromPointCloudData`, `GeometryAssetFromObj`, or `GeometryAssetFromPts`.

### 3.2 Vector & Geometric Traits (`vex.rs`, `geometry.rs`)
- `IScalar`, `IVectorSpace`, `IInnerProductSpace`, `ICrossProduct`: Implement scalar, dot/projection/reflection, and 3D cross-product operations uniformly for `Vex<T, N>` and `Buff<T>`.
- `FleckGeometryAssetExt`: Extension trait providing `GeometryAsset::FromPts` and `GeometryAsset::FromObj`.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 3D Sweep, Loft, Revolve & Extrude (`sketch_*.rs`)
1. `SketchExtrude::ExtrudeDocument` extracts closed profiles (`SignedArea`), ear-clips end caps, and extrudes along the `SketchPlane` normal.
2. `SketchRevolve::RevolveDocument` rotates profiles around `RevolveAxis::X` or `RevolveAxis::Y` with cap triangulation on partial sweeps.
3. `SketchSweep::SweepDocument` extrudes closed profiles along a 3D guide polyline with re-orthogonalized local cross-section frames.
4. `SketchLoft::LoftSections` resamples sections to uniform arc length and skins consecutive rings linearly.

#### How a hole stays open

Draw a 20 × 20 square and another 10 × 10 square inside it. Extrude both by 10.
The outer square contributes 4,000 cubic units and the inner one removes 1,000.
A third contour inside the opening would add a separate island of material.
The order and direction of the contours do not decide what gets filled.

[SketchExtrude](../../src/atrium/fleck/sketch_extrude.rs) gathers closed contours
from exportable entities. Joined lines and arcs must meet within
`Tolerance::SKETCH` (10⁻⁹ sketch units). Open chains are ignored. Touching,
crossing and self-intersecting contours fail validation. The [extrusion builder](../../src/atrium/fleck/extrusion.rs)
uses temporary connections to triangulate around holes. Only real boundaries
get side walls. A failed cap prevents publication of the entire asset.

Call `GeometryAsset::Extrusion()` on a generated extrusion. The returned model
retains the sketch units, revision, signed depth and a [Xeom](xeom.md) frame.
`Vertex` returns a double-precision model position. The first ring lies in the
sketch plane and the second is offset along its normal. Each loop points to its
enclosing loop and its shell, the outside loop of one connected piece.
`Edges` groups the sampled segments of one source curve into a single wall.

`Face` maps a display triangle number to a cap or wall. `TraverseFace` finds
the triangles for the same key after rebuilding. Cap keys use the smallest
entity ID on the outer contour. A line, arc or circle wall uses its entity ID.
A polyline wall also needs its edge number, so reordering the polyline can
change what that key denotes. Keys are local to the source sketch.

`ExtrudeWithTolerance` sets the target deviation between a curve and the
straight segments used to draw it. The circle sampler uses 16 to 2,048
segments. A circular cut keeps its analytic radius for volume and for the
shortest gap to its enclosing boundary. A separate nearby hole can be closer.
Arcs and ellipses use sampled measurements. Save the sketch and supply the
depth again to rebuild it. The [Fleck tests](../../src/atrium/fleck/_tests.rs)
check binary sketch reopening, measurements, undo and the direction of each
shared triangle edge.

### 4.2 Combining orthogonal solids

Start with two cubes, each 20 mm on a side. Keep the first at X = 0 and
move the second along X. **Union** keeps material in either cube.
**Intersection** keeps only the shared material. **Difference** removes
the second cube from the first.

| Second cube starts at | Union (mm³) | Intersection (mm³) | Difference (mm³) | Union X bounds (mm) |
| ---: | ---: | ---: | ---: | --- |
| 0 mm | 8,000 | 8,000 | Empty | 0 to 20 |
| 10 mm | 12,000 | 4,000 | 4,000 | 0 to 30 |
| 20 mm | 16,000 | Empty | 8,000 | 0 to 40 |
| 40 mm | 16,000 | Empty | 8,000 | 0 to 60 |

When the cubes share a face, their intersection has zero volume. Their union
has no internal face. When they meet only at an edge or a corner, joining
them would create a boundary that branches or pinches. Trellis rejects that
union with `NonManifoldContact`.

**Run the example.** Open PowerShell in the folder containing `Cargo.toml`
with the [project toolchain](../README.md#run-one-small-check) installed.
The following command runs the [Fleck checks](../../src/atrium/fleck/_tests.rs)
without a desktop or graphics device. Look for `SketchCsgBooleanOperations`,
`SketchCsgPlacementAndLimits`, `SketchCsgTranslationSweep` and `SketchCsgWorkLimit` to pass.

```powershell
cargo test -p trellis --lib --no-default-features --features tests -- SketchCsg
```

The translation sweep moves the second cube from −30 to +30 in steps of 10
along each of the three axes. Across 343 placements and three operations,
the expected outcomes are 668 solids, 317 empty results and 44 rejected
unions that would connect pieces only at an edge or corner.

**For callers.** [SketchCsg::Evaluate](../../src/atrium/fleck/sketch_csg.rs)
accepts two geometry assets and a `CsgOp`. It returns one of three outcomes.

| Result | Meaning |
| --- | --- |
| `Ok(Some(asset))` | Read `asset.Csg().unwrap().Volume()` in cubic sketch units and `asset.WorldBounds()` in world coordinates. The result can be used as another operand. |
| `Ok(None)` | The operation succeeded with no material left. No display mesh is needed. |
| `Err(CsgError)` | The inputs, precision, topology or work limit prevented the operation. Do not infer a volume from this result. |

`SketchCsg::Apply` remains available to callers requiring a nonempty display
asset. It returns a string error for an empty result. Use `Evaluate` when
making decisions about interference or material removal.

**What the calculation uses.** Each operand supplies its local boundary
planes and tests whether a point is inside it. The solver expresses both sets
of planes in the first operand's workplane. Between consecutive planes, each
open cell lies entirely inside or outside each operand. Trellis sums the
volumes of the retained cells and builds shared vertices and outward-facing
triangles only where material meets empty space. `GeometryAsset::ModelVertex`
returns a double-precision world point for a solid vertex. The viewer uses its
own normalized copies. The tests also integrate the oriented triangles and
require each shared edge to appear twice in opposite directions.

[Comparing solid kernels](solid-kernels.md) shows how to opt into Open CASCADE
for a circular bore or a cut at an angle. Both solvers implement `IBooleanKernel`.
Read `ModelVolume()`, `ModelUnits()` and `ModelVertex(i)` on the returned asset
to inspect measurements in model space, regardless of the chosen solver.

**Native solver scope, 25 December 2026.** Profile sides must follow the
sketch X or Y axes. Both workplanes must have the same set of three axes,
allowing axis swaps and reversals. They can rotate together. Holes with
straight, axis-aligned sides and negative depths are supported. Unit labels
must match. Two standalone profiles use the caller's common unit. Imported
display meshes, curved walls and oblique cuts need a different solver.

Coincident planes share one coordinate. Distinct planes separated by at most
`1e-9` sketch units are ambiguous. The solver also rejects placements that
lose too much precision when transformed back. It limits each axis to 4,096
input planes before deduplication, the partition to 65,536 cells and the
estimated number of profile edge tests to 16,777,216. A Boolean result keeps
its partition in memory. It has no persistent feature history or face keys.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Stash`), `shard` (`.obj`/`.pts` parsing), `flux` (`FluxFile` persistence), `rube` (`IStagedWork`), `heist` (`ScopedExecutor`), `flock` (`CpuOutputPartition`).
- **Downstream Consumers**:
  - `fenst::sketch*`: Re-exports 2D sketch models and constraint solver for workbench views.
  - `swarm::viewport`: Uploads `GeometryAsset` vertex/index buffers to the GPU for rendering.
  - `python::geometry` & `python::sketch`: Expose 3D meshes and 2D sketching to Python scripts.
