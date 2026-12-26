# Chapter 11 — Python Bindings and Automation (`parvis/python`)

- **Estimated Runtime:** ~6 minutes
- **Audience:** Python users, data scientists, and automation engineers
- **Prerequisites:** Chapter 5 (`fleck`), Chapter 9 (`traffic`, `shelf`), Chapter 10 (`parvis`)
- **Companion Files:** [src/parvis/python/mod.rs](../../src/parvis/python/mod.rs), [sketch.rs](../../src/parvis/python/sketch.rs), [simulations.rs](../../src/parvis/python/simulations.rs), [truss/kaa/trellis/__init__.py](../../truss/kaa/trellis/__init__.py), [__init__.pyi](../../truss/kaa/trellis/__init__.pyi), [tests/python_stub_parity.rs](../../tests/python_stub_parity.rs)

## Learning Goals
- See what Trellis exposes to Python through PyO3 (`truss/kaa/trellis`).
- Drive sketches, constraints, crank-slider kinematics, shelf layouts, road networks, trajectories, and aggregate time series from Python.
- Understand how `python_stub_parity` prevents `.pyi` type stubs from drifting out of sync.

---

## Script

### [00:00 – 00:45] Same Rust Speed, Python Convenience
**[VISUAL / ON-SCREEN]**
Show a clean Jupyter/Python snippet importing `trellis` and calling `SketchDocument`, `ShelfRun`, and `CrankSlider`. Title: **Chapter 11: Python Bindings and Automation**.

**[NARRATION]**
Not every user wants to write Rust just to test a shelf layout, sweep a crank angle, or check a sketch constraint.
Trellis provides a native PyO3 extension module under **`truss/kaa/trellis`**, so Python scripts call the *exact same* validated Rust code under the hood—with full type stubs for your editor.

---

### [00:45 – 02:30] Core Python API Tour
**[VISUAL / ON-SCREEN]**
Show grouped cards listing the exported Python classes and functions:
- **Workbench & Files:** `Session`, `Document`, `Job`, `Settings`, `open`, `inspect`, `run`, `version`
- **Geometry & CAD:** `SketchDocument`, `GeometryAsset`, `GeometryService`, `load_geometry`
- **Math & Circuits:** `FrescoContext`, `Tensor`, `LeastSquaresSolver`, `Layout`, `SimEngine`
- **ML (`labyrinth`):** `ByteCorpus`, `DecoderModel`, `DecoderRun`, `encode_byte_tokens`, `decode_byte_tokens`
- **Simulations (`simulations.rs`):** `CrankSlider`, `ShelfRun`, `run_road_network`, `trajectory_pair_distances`, `series_coverage`

**[NARRATION]**
Notice how every domain reuses the same crisp names and contracts.
On `SketchDocument`, **`solve_constraints_report()`** returns a tuple `(status, iterations, converged)`—so Python callers immediately distinguish `"Unconstrained"` from `"Converged"`, and no-op solves never touch the document revision.

---

### [02:30 – 04:30] Worked Python Example
**[VISUAL / ON-SCREEN]**
Syntax-highlighted Python code block (label on screen: *Illustrative Python script using the exported API*):
```python
import math
import trellis

# 1. Crank-rod-piston (30 mm crank, 100 mm rod -> 60 mm stroke)
mech = trellis.CrankSlider(30.0, 100.0)
print("stroke (mm):", mech.stroke())         # 60.0
print("at pi/2:", mech.eval(math.pi / 2.0))

# 2. Retail shelf layout (1200 mm shelf, 200 mm sign, 100 mm items)
run = trellis.ShelfRun.run(
    shelf_width_mm=1200,
    product_width_mm=100,
    reserved=[(500, 200)],
    demand_events=[11, 0],
    delivery_events=[0, 10],
)
print("capacity:", run.capacity())           # 10
print("rows:", run.rows())
run.replay()
```

**[NARRATION]**
In just a few lines of Python, you get the exact 60 mm stroke from `CrankSlider`, the 10-item capacity and missed sale from `ShelfRun`, and full `replay()` verification. Any invalid input—like overlapping shelf spans or a connecting rod shorter than the crank—raises a clean Python `ValueError` with the Rust diagnostic message.

---

### [04:30 – 05:30] Keeping Type Stubs Honest (`python_stub_parity`)
**[VISUAL / ON-SCREEN]**
Terminal running:
```powershell
cargo test -p trellis --test python_stub_parity
```
Output: `test PythonStubMatchesExportsAndPerfBaselineParses ... ok`

**[NARRATION]**
One of the most annoying bugs in Rust-plus-Python projects is stale `.pyi` stub files.
Trellis stops that automatically with **`tests/python_stub_parity.rs`**. Every time you add or rename an export in `python/mod.rs`, this test confirms `__init__.pyi` stays in sync—even on machines without Python dev headers installed!

**[CALLOUT / TEXT OVERLAY]**
`cargo test -p trellis --test python_stub_parity`

---

### [05:30 – 06:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Transition to the final chapter title card: **Chapter 12: Engineering Discipline & What's Next**.

**[NARRATION]**
You've toured the entire Trellis stack from foundation memory to Python automation.
In our final chapter—**Chapter 12**—we wrap up with the habits, automated gates, and checklist you can use to build your very own Trellis module.

---

## Chapter Recap & Exercise
- **Check your understanding:** What exception does Python receive when `ShelfRun.run` rejects overlapping reserved spans? (*`ValueError`.*)
- **Try it:** Run `cargo test -p trellis --test python_stub_parity` to verify Python export/stub parity.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`src/parvis/python/` & `truss/kaa/`)

| File | Exported Classes / Functions | Responsibility |
| --- | --- | --- |
| `src/parvis/python/mod.rs` | `trellis`, `_trellis`, `version`, `load_geometry`, `open`, `inspect`, `run`, `ensure_initialized`, `probe_runtime` | PyO3 module registration and embedded CPython initialization. |
| `src/parvis/python/session.rs` | `PySession`, `PyDoc`, `PyInspectionInfo`, `PyJob`, `PySettings` | Resource opening, inspection, job launching, and settings wrappers. |
| `src/parvis/python/console.rs` | `PythonConsoleEngine`, `ConsoleExecutionResult` | In-process Python execution engine backing Fascia's console tab. |
| `src/parvis/python/geometry.rs` | `PyGeometryAsset`, `PyGeometryService` | 3D geometry loading, bounds, volume, and kernel boundary helpers. |
| `src/parvis/python/sketch.rs` | `PySketchDocument` | `add_line`, `add_circle`, `add_arc`, `solve_constraints`, `solve_constraints_report`, `extrude`. |
| `src/parvis/python/circuit.rs` | `PyLayout`, `PySimEngine` | Rube circuit construction, Verilog emission, and cycle stepping. |
| `src/parvis/python/fresco.rs` | `PyFrescoContext`, `PyTensor`, `PyLeastSquaresSolver`, `PyLeastSquaresDiagnostics` | Expression evaluation, tensors, and least-squares fitting. |
| `src/parvis/python/labyrinth.rs` | `PyByteCorpus`, `PyDecoderModel`, `PyDecoderRun`, `PyDecoderStepReport`, `PyDecoderInference`, `PyGenerationReport`, `encode_byte_tokens`, `decode_byte_tokens` | Local byte-token decoder training and inference bindings. |
| `src/parvis/python/simulations.rs` | `PyCrankSlider`, `PyShelfRun`, `run_road_network`, `trajectory_pair_distances`, `series_coverage` | Bindings for `traffic::network`, `shelf`, `fleck::CrankSlider`, `fleck::Trajectory`, and `series::AggregateSeries`. |
| `src/parvis/python/occt.rs`, `occt.py` | `OcctKernel` | Optional Open CASCADE non-orthogonal solid Boolean bridge. |
| `src/parvis/python/_tests.rs` | Python-feature unit tests | Binding checks, `SketchConstraintReport`, and optional OCCT comparison tests. |
| `truss/kaa/trellis/__init__.py` | Re-exports + `__all__` | Public Python package facade. |
| `truss/kaa/trellis/__init__.pyi` | Complete type signatures | Checked automatically against Rust exports by `tests/python_stub_parity.rs`. |
| `truss/kaa/tests/test_smoke.py` | Package smoke tests | End-to-end import and API smoke verification in Python. |

### Data Flow Diagram

```mermaid
flowchart LR
    Py["Python script / Jupyter"] --> Facade["truss/kaa/trellis/__init__.py"]
    Facade --> Stub["__init__.pyi (python_stub_parity.rs)"]
    Facade --> Native["_trellis PyO3 (python/mod.rs)"]
    Native --> Domain["atrium modules (fleck, rube, fresco, labyrinth, traffic, shelf, series)"]
    Domain -- "Result::Err(msg)" --> ValErr["Python ValueError"]
    Domain -- "Ok(val)" --> Py
```
