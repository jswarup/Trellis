# Fenst: Presentation Abstractions, Parametric 2D Sketching & Constraint Solving

## What does a circle remember?

Draw a circle in the workbench and imagine zooming in. Its outline grows on screen, but its radius in the sketch should stay the same. The document therefore needs a model of the circle, with a center and a radius that survive redrawing the window. Fenst holds sketch models like this and the operations used to edit them.

A constraint expresses a relationship the sketch should preserve. For example, a horizontal line’s endpoints should share a vertical coordinate. This gives the constraint solver a condition to check as the geometry changes. Follow the sketch sections for document behavior and [Fascia](fascia.md) for the controls a person uses.

### Describe the shape using coordinates

On paper, give a circle the center `(3, 4)` and radius `2`. A point two units to the right of that center is `(5, 4)`. If you change the radius to 3, the right-hand edge moves to `(6, 4)` and the center stays put. The document stores the shape’s defining values, so the canvas can draw the updated outline from those values each time.

Try the same reasoning for a horizontal line from `(0, 2)` to `(4, 2)`. Both endpoints have a vertical coordinate of 2. If the second endpoint moves to `(4, 3)`, the vertical coordinates differ by 1. That difference is a way to measure how far the sketch is from satisfying the horizontal constraint. When reading the solver, look for where it obtains the current endpoints, evaluates a relationship, and applies a change to the sketch. [Sketch model](../../src/parvis/fenst/sketch.rs) · [Constraint implementation](../../src/parvis/fenst/sketch_constraint.rs)

**Path:** [`src/parvis/fenst/`](../../src/parvis/fenst/)\
**Crate Member:** `trellis::fenst`  
**Status:** Presentation, Parametric CAD & Explorer Subsystem

---

## 1. Module Overview & Mission

`fenst` provides Trellis's presentation-independent layout models, virtual filesystem explorer contracts (`Xplr`), parametric 2D CAD sketching engines, geometric constraint solving, and waveform measurement models:
- **2D Geometric Constraint Solver (`sketch_constraint.rs`)**: Iterative Newton-Raphson / Jacobian constraint solver implementing 10 geometric constraint types to solve under- and fully-constrained 2D CAD sketches.
- **Parametric 2D CAD Sketching (`sketch.rs`, `sketch_dimension.rs`, `sketch_edit.rs`, `sketch_fillet.rs`)**: Complete document model for 2D drafting entities (lines, arcs, circles, control points, dimensional constraints, fillets, chamfers).
- **Interactive Waveform Analytics (`waveform.rs`)**: Display models for digital signal traces featuring multi-radix bus expansion (`WaveformRadix`: Hex, Dec, Bin, Ascii) and dual measurement cursors ($\Delta T$, frequency).
- **Virtual Filesystem Explorer (`Xplr`)**: Unified hierarchy resolving file trees, test suites (`example://`), configuration settings (`settings://`), and circuit diagrams (`CircuitXplr`).
- **Classical EDA Schematic Layout Solver (`circuit_layout.rs`)**: Automated topological component placement and orthogonal Manhattan wire routing.

### Design Principles
- **Presentation Independence**: All layout algorithms compute geometric coordinates in abstract units, completely decoupled from GUI renderers (such as Iced or WebGPU).
- **Iterative Degree-of-Freedom Relaxation**: The constraint solver formulates constraint equations, evaluates Jacobian derivatives, and iteratively relaxes point coordinates to minimize residual error.
- **Hierarchical Uniformity**: Explorer trees (`Xplr`) treat OS disk directories, virtual test cases, and nested circuit submodules through identical branch/leaf traits.
- **Direct Net Manhattan Routing**: Circuits route wires through dedicated channel tracks, minimizing wire crossings and eliminating diagonal collisions.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph ParametricSketching
        Doc[sketch.rs: SketchDocument & SketchEntity]
        Solver[sketch_constraint.rs: ConstraintSolver]
        Dim[sketch_dimension.rs: DimensionEntity & NumericLocks]
        Edit[sketch_edit.rs: SketchEditOps, Trim, Split]
        Fillet[sketch_fillet.rs: Fillet2D & Chamfer2D]
        SketchXplr[sketch_xplr.rs: SketchDocumentXplr]
    end
    subgraph Waveforms
        WaveformModel[waveform.rs: WaveformDisplayModel]
        WaveRadix[waveform.rs: WaveformRadix Hex/Dec/Bin]
        WaveCursor[waveform.rs: Dual Measurement Cursors]
    end
    subgraph ExplorerHierarchy
        Xplr[xplr.rs: Xplr, BranchXplr, LeafXplr]
        Provider[provider.rs: XplrRegistry & FsProvider]
        FsXplr[fsxplr.rs: FsBranch & FsLeaf]
        CircuitXplr[xplr.rs: CircuitXplr & WireDescriptor]
    end
    subgraph SchematicLayout
        CircuitLayout[circuit_layout.rs: LayoutCircuitSchematic]
        Cask2d[cask2d.rs: Cask2dLayout]
        CaskScene[cask_scene.rs: CaskScene 3D ViewBox]
    end

    Doc --> Solver
    Doc --> Dim
    Doc --> Edit
    Doc --> Fillet
    Doc --> SketchXplr
    Provider --> Xplr
    FsXplr -.->|implements| Xplr
    CircuitXplr --> CircuitLayout
    CircuitLayout --> Cask2d
    WaveformModel --> WaveRadix
    WaveformModel --> WaveCursor
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `sketch.rs` | `SketchDocument`, `SketchEntity`, `SketchPoint`, `LineEntity`, `CircleEntity`, `ArcEntity` | Core 2D CAD drafting document model managing geometry primitives, control points, and entity IDs. |
| `sketch_constraint.rs`| `ConstraintSolver`, `GeometricConstraint`, `ConstraintKind`, `SolverResult` | Iterative 2D geometric constraint solver supporting 10 constraint types with numerical DoF relaxation. |
| `sketch_dimension.rs` | `DimensionEntity`, `DimensionKind`, `NumericLock` | Dimensional constraints (distance, angle, radius) with durable numerical locks. |
| `sketch_edit.rs` | `TrimEntity`, `ExtendEntity`, `SplitEntity`, `OffsetCurve` | Geometric editing operations modifying existing curves and closed profiles. |
| `sketch_fillet.rs` | `CreateFillet`, `CreateChamfer` | Corner rounding and beveling operations on intersecting 2D line segments. |
| `sketch_xplr.rs` | `SketchXplr`, `SketchLayersBranch`, `SketchEntitiesBranch` | Explorer adapter exposing 2D sketch documents (`Layers`, `Groups`, `Entities`) to the workspace file tree. |
| `waveform.rs` | `WaveformDisplayModel`, `WaveformRadix`, `WaveformCursor` | Digital signal display model with multi-radix bus expansion and dual measurement cursors. |
| `xplr.rs` | `Xplr`, `BranchXplr`, `LeafXplr`, `CircuitXplr`, `PortDescriptor`, `WireDescriptor` | Core explorer abstractions for directory branches, document leaves, circuit explorer traits, and pin/wire descriptors. |
| `provider.rs`, `fsxplr.rs`, `settings.rs` | `XplrProvider`, `XplrRegistry`, `FsProvider`, `FsBranch`, `FsLeaf`, `SettingsProvider` | URI-to-root resolution (`file://`, `settings://`, `example://`), provider registration, filesystem and settings trees. |
| `example.rs`, `fresco_resource.rs`, `rube_resource.rs` | `XplrExample`, `ExampleProvider`, `FrescoExampleXplr`, `OpenDaddaSchematic`, `RunDadda` | `inventory`-collected runnable examples, Fresco formula document root, and Dadda 4x4 schematic/simulation runner. |
| `geometry.rs`, `waveform.rs` | `GeometryProvider`, `FleckGeometryProvider`, `WaveformModel`, `WaveformSignal`, `WaveformRadix`, `CursorMarker` | Pluggable 3D geometry loader (`obj`/`pts`) and digital waveform model/radix/cursor interfaces. |
| `circuit_layout.rs` | `Cask2dPinNode`, `Cask2dWire`, `LayoutCircuit2d`, `DecideSubmodulePortSides` | Classical EDA schematic layout solver: topological placement, West/East pin distribution, orthogonal Manhattan routing, and point hit-testing. |
| `cask.rs` | `Cask`, `CaskKind`, `CaskStyle`, `CaskRenderCommand`, `Rect`, `Color` | Presentation-independent 2D layout node hierarchy (`Xplr`) and visual drawing primitives. |
| `cask2d.rs` | `Cask2dLayout`, `Cask2dLayoutMode`, `Cask2dColorScheme` | 2D recursive layout engine supporting `NestedBoxes`, `HorizontalTree`, `VerticalTree`, `IndentedList`, and `CircuitSchematic` modes. |
| `cask_scene.rs` | `ICaskHierarchy`, `CaskScene`, `ViewBox`, `CaskVolume` | 3D scene representation with view frustum culling, sub-pixel pruning, and GPU node budgets. |
| `fresco_document.rs`, `fresco_properties.rs`, `math_layout.rs` | `FrescoDocument`, `FrescoEvalSnapshot`, `FrescoProperties`, `FrescoEvalController`, `IMathFontMetrics`, `MathLayout` | Immutable formula documents, generation-tagged evaluation snapshots, binding controllers, and backend-neutral math typesetting/SVG/text export. |

---

## 3. Core Data Structures & Types

### 3.1 2D Geometric Constraint Solver (`fleck::sketch_constraint`)
Re-exported into `fenst` via forwarding sketch modules; solves 11 geometric constraint variants (`GeometricConstraintKind`):
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeometricConstraintKind {
    Coincident,
    Horizontal,
    Vertical,
    Distance,
    Length,
    Parallel,
    Perpendicular,
    Concentric,
    Tangent,
    Symmetric,
    Fixed,
}
```
- `ConstraintSolver::ExtractFromDocument(doc)` ingests points and constraints from `SketchDocument`.
- `ConstraintSolver::Solve(max_iterations: u32, tolerance: f64)` relaxes degrees of freedom iteratively (`SolverResult`), updating solved coordinates back via `ApplyToDocument`.

### 3.2 Digital Waveform Display Model (`waveform.rs`)
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaveformRadix {
    Hex,
    Decimal,
    Binary,
    Ascii,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorMarker {
    MarkerA,
    MarkerB,
}
```
- Multi-radix value formatting (`WaveformRadix::Format`) for digital buses.
- Marker A and Marker B cursor measurements track delta time $\Delta T$ and frequency in `Fascia`.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 2D Constraint Relaxation Mechanics (`sketch_constraint.rs`)
1. **Error Function Formulation**: Each constraint defines a scalar residual error $C_i(\vec{X}) = 0$:
   - *Distance*: $\sqrt{(x_2 - x_1)^2 + (y_2 - y_1)^2} - D = 0$.
   - *Horizontal*: $y_2 - y_1 = 0$.
   - *Perpendicular*: $(x_2 - x_1)(x_4 - x_3) + (y_2 - y_1)(y_4 - y_3) = 0$.
2. **Jacobian Gradient Step**: Evaluates partial derivatives $\nabla C_i$ with respect to point coordinates.
3. **Iterative Projection**: Uses damped pseudo-inverse or Gauss-Newton steps to project points toward the zero-residual surface.
4. **Convergence**: Terminates when $\max |C_i| < \text{tolerance}$ or iteration limit is reached.

### 4.2 Classical EDA Schematic Layout Solver (`circuit_layout.rs`)
Transforms any `CircuitXplr` into clean, publication-grade block schematics:
- **Connectivity-Aware Placement**: Submodules are staged into topological columns. Forward and backward barycenter sweeps order submodules to minimize wire lengths and eliminate crossings.
- **Port Perimeter Alignment**: Ports connecting to peers in lower columns face West; ports connecting to higher columns face East.
- **Direct & Highway Manhattan Wire Routing**: Direct channel routes (3 segments) for facing pins; highway channel routes (5 segments) along bottom channels for multi-column nets.
- **Soldered Junction Dots**: Places solid branch dots (`•`) at wire junctions for nets with fanout > 1.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Stash`, `USeg`), `fresco` (symbolic expressions for non-linear constraints).
- **Downstream Consumers**:
  - `fleck::sketch_extrude`, `sketch_sweep`, `sketch_loft`: Extrudes solved 2D sketch profiles into 3D watertight solid CAD models.
  - `fascia::sketch_canvas`, `fascia::cask_view`: Renders interactive 2D sketch canvases and EDA schematics.
  - `python::sketch`: Exposes `PySketchDocument` for scripted CAD modeling and constraint solving.
