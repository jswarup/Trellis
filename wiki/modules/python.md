# Python: In-Process Scripting Runtime & Dual-Mode PyO3 Facade

## Where does your Python command run?

A Python console gives you a prompt where you can enter a command and see the result. In the workbench, Trellis hosts the interpreter that reads the command. In a standalone Python session, Python starts first and loads an extension that exposes Rust functionality. In both arrangements, a binding connects a Python name to code implemented in Rust.

Decide which situation you are reading about before following setup instructions. An embedded session needs a Trellis build with Python support. An external script needs an extension its interpreter can load. The optional `python` feature and the extension build are described below.

### Check the embedded interpreter before opening a model

From the repository root, run `python --version` to check that your shell can find a Python interpreter. It should print a Python 3 version. Then run the Trellis probe. The Cargo feature enables the code that lets Trellis start Python inside its own process.

```powershell
cargo run --features python -- --probe-python
```

A successful probe prints `SUCCESS`, then reports that Python initialized and imported `trellis`. If Cargo fails during the build, start with its first build error. If the probe runs and reports a failure, the message comes from the embedded runtime setup. For the desktop console, launch `cargo run --features python -- --ui`, open **View > Python Console**, and run `print(2 + 3)`. Look for `5` in the console output. That small check establishes where the result appears before you try a Trellis-specific command. [Embedded setup and bindings](../../truss/kaa/README.md)

**Path:** [`src/parvis/python/`](../../src/parvis/python/), [`truss/kaa/`](../../truss/kaa/)\
**Crate Member:** `trellis::python` (optional feature: `python`)  
**Status:** Scripting, REPL & Python SDK Subsystem

---

## 1. Module Overview & Mission

The `python` module provides an embedded CPython 3.12 execution engine and dual-mode PyO3 binding facade for Trellis. It enables two complementary operational modes:
1. **In-Process Scripting Host**: Embedded inside the `fascia` desktop GUI (`PythonConsoleEngine`), allowing users to run interactive Python scripts directly from the GUI console to manipulate circuits, query simulation traces, solve 2D geometric constraints, and generate 3D solids.
2. **Dual-Mode PyO3 Extension**: Compiled as a native extension module (`trellis` / `_trellis` and `truss/kaa`) loadable by external Python interpreters, Jupyter notebooks, or batch automation scripts.

### Design Principles
- **Dual-Mode PyO3 Architecture**: Identical API surfaces exposed whether Trellis is hosting the embedded Python interpreter or running as a loaded `.pyd`/`.so` library.
- **Inittab Static Injection**: Leverages `pyo3::append_to_inittab!` to link native Rust bindings statically into the embedded interpreter before `Py_Initialize()`, eliminating filesystem path resolution issues.
- **Robust DLL Loader Discovery**: Windows-specific search paths dynamically inspect `PYTHONHOME`, `VIRTUAL_ENV`, Conda environments, and standard registry paths to resolve `python312.dll` at runtime.
- **Zero-Copy Geometry & Vector Transfers**: Exposes flat `Buff<[f32; 3]>` buffers to Python via PyO3 without cloning, converting directly into NumPy-compatible array representations.
- **Asynchronous Execution & Interruption**: Executes console commands in isolated background threads with cooperative interruption hooks to avoid freezing the GUI event loop.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph HostRuntime
        Console[console.rs: PythonConsoleEngine]
        Result[console.rs: ConsoleExecutionResult]
        InitTab[mod.rs: append_to_inittab]
    end
    subgraph Bindings
        PyDoc[session.rs: PySession, PyDoc, PyJob]
        Circuit[circuit.rs: PyLayout & PySimEngine]
        Sketch[sketch.rs: PySketchDocument]
        Geometry[geometry.rs: PyGeometryAsset & PyGeometryService]
        FrescoPy[fresco.rs: PyFrescoContext, PyTensor]
        LabPy[labyrinth.rs: PyByteCorpus, PyDecoderRun]
    end
    subgraph CoreTrellis
        RubeLayout[rube::Layout]
        RubeEngine[rube::SimEngine]
        FenstDoc[fleck::SketchDocument]
        ConstraintSolver[fleck::ConstraintSolver]
        FleckAsset[fleck::GeometryAsset]
    end
    subgraph ExternalDistribution
        Kaa[truss/kaa: Python Wheels & Kaa SDK]
    end

    Console --> InitTab
    InitTab --> PyDoc
    InitTab --> Circuit
    InitTab --> Sketch
    InitTab --> Geometry
    InitTab --> FrescoPy
    InitTab --> LabPy

    Circuit --> RubeLayout
    Circuit --> RubeEngine
    Sketch --> FenstDoc
    Sketch --> ConstraintSolver
    Geometry --> FleckAsset
    Kaa --> Circuit
    Kaa --> Sketch
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `mod.rs` | `trellis`, `_trellis`, `version`, `load_geometry`, `open`, `inspect`, `run`, `ensure_initialized`, `probe_runtime` | Module definition, PyO3 extension exports, inittab registration, and workspace entry points. |
| `circuit.rs` | `PyLayout`, `PySimEngine` | Python bindings for hardware simulation: circuit construction (`add_and_gate`), freezing, clock stepping, signal getters/setters, and Verilog export. |
| `sketch.rs` | `PySketchDocument` | Python bindings for CAD parametric sketching: line/circle/arc creation, constraint solving, and 3D solid extrusion. |
| `geometry.rs` | `PyGeometryAsset`, `PyGeometryService` | Python bindings for 3D meshes and point clouds: vertex/color/face extraction, bounding boxes, and OBJ/PTS file loading. |
| `fresco.rs` | `PyFrescoContext`, `PyTensor`, `PyLeastSquaresDiagnostics`, `PyLeastSquaresSolver` | Context-owned symbolic algebra, differentiation, NumPy-interoperable tensors, and nonlinear least-squares solving. |
| `labyrinth.rs` | `PyByteCorpus`, `PyDecoderModel`, `PyDecoderStepReport`, `PyDecoderRun`, `PyGenerationReport`, `PyDecoderInference` | Byte tokenization (`encode_byte_tokens`, `decode_byte_tokens`), decoder training, Flux checkpoints, and greedy KV-cache generation. |
| `session.rs` | `PySession`, `PyDoc`, `PyInspectionInfo`, `PyJob`, `PySettings` | Workspace session opening/inspecting/running resources and managing settings/jobs. |
| `console.rs` | `PythonConsoleEngine`, `ConsoleExecutionResult` | In-process synchronous `code.InteractiveConsole` host capturing stdout/stderr and handling `KeyboardInterrupt` signals. |
| `truss/kaa/` | Python Package Definition | Kaa Python distribution package wrapping Trellis simulation, symbolic math, and ML workflows. |

---

## 3. Core Data Structures & Types

### 3.1 `PyLayout` & `PySimEngine`
Exposes the digital logic simulation pipeline to Python:
```rust
#[pyclass(name = "Layout")]
pub struct PyLayout {
    _Inner: Layout,
}

#[pyclass(name = "SimEngine")]
pub struct PySimEngine {
    _Inner: SimEngine,
}
```
- `Layout.new()`, `freeze()`, `module_count()`, `add_and_gate(name) -> (u32, u32, u32)`, `to_verilog(module_id)`.
- `SimEngine.new(layout)`, `step_cycle()`, `advance(ticks)`, `cycle_count()`, `get_bool(port)`, `set_bool(port, val)`, `get_u32(port)`, `set_u32(port, val)`.

### 3.2 `PySketchDocument`
Exposes 2D CAD drafting, geometric constraint solving, and 3D extrusion to Python:
```rust
#[pyclass(name = "SketchDocument")]
pub struct PySketchDocument {
    _Inner: SketchDocument,
}
```
- `add_line(x0, y0, x1, y1)`: Creates a 2D line segment.
- `add_circle(cx, cy, r)`: Creates a 2D circle.
- `add_arc(cx, cy, r, start_deg, end_deg)`: Creates a 2D arc segment.
- `solve_constraints(max_iterations=100)` returns the iteration count for compatibility.
- `solve_constraints_report(max_iterations=100)` returns the status, iteration count and whether the sketch changed. The Python sketch currently stores geometry without solver rules. Extracting points alone gives `("Unconstrained", 0, False)`. See the [binding test](../../src/parvis/python/_tests.rs).
- `extrude(depth)`: Extrudes the sketch profile into a 3D triangle mesh (`PyGeometryAsset`).

### 3.3 `PyGeometryAsset`
Exposes 3D meshes and LiDAR point clouds to Python:
```rust
#[pyclass(name = "GeometryAsset")]
pub struct PyGeometryAsset {
    _Inner: GeometryAsset,
}
```
- Read `vertex_count`, `face_count`, `point_count`, `is_point_cloud` and `bounds` for display data.
- Read `model_volume` and `model_units` for a solid. A plain display mesh returns `None` for both.
- Use `a.boolean(b, "difference")` to subtract one solid from another. The [solid kernel guide](solid-kernels.md) covers union, intersection and the optional Open CASCADE backend.
- For an Open CASCADE result, inspect `part.boolean_steps()` and try `part.replace_boolean_source(step, extrusion)` to create a separate candidate. Follow the [two-hole example](solid-kernels.md#change-one-of-two-holes) to verify an edit that leaves the volume unchanged.
- Use `part.save_boolean("plate.flx")` and `trellis.GeometryAsset.open_boolean("plate.flx")` to [rebuild the solid in a new session](solid-kernels.md#save-and-reopen-the-two-hole-plate).
- `vertex_positions()`, `vertex_colors()`, `faces()`: Return vertex coordinates, RGBA colors, and triangle indices.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 In-Process REPL & Console Host (`PythonConsoleEngine`)
Mounted inside `fascia::python_console` (with caller threads managed by `heist_bridge` / `app`):
1. Initializes Python via PyO3 with `trellis` pre-imported inside `code.InteractiveConsole`.
2. Redirects `sys.stdout` and `sys.stderr` around synchronous `execute_line` calls.
3. Evaluates single-line or multiline Python blocks, returning `ConsoleExecutionResult` (`output`, `is_error`, `needs_more_input`).
4. Allows interrupting long-running Python loops via `PyErr_SetInterrupt()` through `interrupt()`.

### 4.2 Scripted Circuit Synthesis & Verification
Users can write concise Python scripts to synthesize testbench circuits programmatically:
```python
import trellis

# Build half adder circuit
layout = trellis.Layout()
layout.add_xor_gate("xor1", in_a="a", in_b="b", out="sum")
layout.add_and_gate("and1", in_a="a", in_b="b", out="carry")

# Compile and simulate
engine = layout.compile()
engine.set_input("a", 1)
engine.set_input("b", 1)
engine.step_cycle()

assert engine.get_signal("sum") == 0
assert engine.get_signal("carry") == 1
```

### 4.3 Scripted CAD & Constraint Relaxation
Draw a square and check whether the sketch contains solver rules before extruding it.
```python
import trellis

sketch = trellis.SketchDocument()
l1 = sketch.add_line(0.0, 0.0, 10.0, 0.0)
l2 = sketch.add_line(10.0, 0.0, 10.0, 10.0)
l3 = sketch.add_line(10.0, 10.0, 0.0, 10.0)
l4 = sketch.add_line(0.0, 10.0, 0.0, 0.0)

status, iterations, changed = sketch.solve_constraints_report(max_iterations=50)
print(status, iterations, changed)  # Unconstrained 0 False
mesh = sketch.extrude(depth=5.0)
print(f"Generated a mesh with {mesh.vertex_count} vertices")
```

---

### 4.4 Review a simulation from Python

A 200 mm sign splits a shelf into two spaces. Check which products fit
on each side before trusting the sales estimate.

```python
import trellis

shelf = trellis.ShelfRun.run(1200, 100, [(550, 200)], [11], [0, 10])
print(shelf.bays())       # [(0, 550, 5), (750, 450, 4)]
print(shelf.rows()[-1])   # (2, 9, 2, 9, 1, 9)
shelf.replay()
```

Each bay lists its start, width in millimetres and capacity. At step two,
nine items have sold, two requests went unfilled, nine replacements fit,
one was rejected and nine items remain. The two leftover 50 mm gaps sit on
opposite sides of the sign.

The other [simulation bindings](../../src/parvis/python/simulations.rs)
use the same model calculations as the headless host.

| Python call | What to inspect |
| --- | --- |
| `trellis.CrankSlider(30, 100).eval(0)` | Crankpin x and y, piston position and measured rod length in mm. The input angle is in radians. |
| `trellis.run_road_network(nodes, links, signals, steps)` | Each step gives total arrivals and rows ordered by road ID. Each road row gives ID, outside, on-road and cumulative departures. |
| `trellis.trajectory_pair_distances(units, frames, atom_a, atom_b)` | Time in picoseconds and separation in the supplied length unit. Each frame must contain the same ordered IDs. |
| `trellis.series_coverage(id, question, source, units, points, observed)` | Fraction of observations inside their inclusive bands. Every observed time needs a matching point. |

The [package tests](../../truss/kaa/tests/test_smoke.py) show complete input
tuples and examples of rejected data.

## 5. Integration Boundaries

- **Upstream Dependencies**: `pyo3`, `rube` (circuit layout & simulation), `fenst` (sketch document & constraint solver), `fleck` (3D geometry).
- **Downstream Consumers**:
  - `fascia::python_console`: Drives the embedded Python REPL tab in the desktop application.
  - `truss/kaa`: External Python distribution wheels for Jupyter and CLI tools.
