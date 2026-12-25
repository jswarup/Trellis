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
- **Constructive solid geometry** (`sketch_csg.rs`) offers experimental union, difference and intersection operations on triangle meshes. See the [known limitation](#42-centroid-parity-csg-sketch_csgrs).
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
| `sketch_csg.rs` | `CsgOp`, `SketchCsg` | Mesh Boolean operations (`Union`, `Difference`, `Intersection`) filtering input triangles by centroid parity ray-casting. |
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

### 4.2 Centroid-Parity CSG (`sketch_csg.rs`)
`SketchCsg::Apply(mesh_a, mesh_b, op)` computes `CsgOp::Union`, `CsgOp::Difference`, or `CsgOp::Intersection` by classifying each existing input triangle's centroid with ray-casting parity against the partner mesh without splitting faces.

**Known limitation, 23 December 2026 at `6a13572`.** Each extruded mesh can have its own center and display scale. [SketchCsg](../../src/atrium/fleck/sketch_csg.rs) compares these display coordinates directly. In a [two-cube check](../plans/solid-modeling-and-diagnosis.md#a-failure-to-fix-before-trusting-solids), boxes separated by 20 mm returned eight intersection faces. Treat these results as experimental and avoid using them to establish clearance or volume.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Stash`), `shard` (`.obj`/`.pts` parsing), `flux` (`FluxFile` persistence), `rube` (`IStagedWork`), `heist` (`ScopedExecutor`), `flock` (`CpuOutputPartition`).
- **Downstream Consumers**:
  - `fenst::sketch*`: Re-exports 2D sketch models and constraint solver for workbench views.
  - `swarm::viewport`: Uploads `GeometryAsset` vertex/index buffers to the GPU for rendering.
  - `python::geometry` & `python::sketch`: Expose 3D meshes and 2D sketching to Python scripts.
