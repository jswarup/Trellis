# Trellis

Trellis is a Rust library for modeling and processing data, with a desktop application called the **workbench**. You can draw an editable sketch, open a 3D model, or inspect a simulated circuit. These activities share a set of tools for reading files, storing values in memory, running calculations, and showing the results.

Suppose you open a file that lists the three corners of a triangle. Trellis reads the coordinates, puts them in a geometry model, and draws that model in a tab. You can turn the view without rebuilding the triangle. The same idea of following a value from its source to its result also helps explain how Trellis saves a sketch or traces a request through simulated memory. [Architecture walkthrough](wiki/architecture.md)

## Start here

If you’re new to Trellis or Rust, start with the walkthrough. It explains where to type commands, what a passing test looks like, and how to draw, save, and reopen your first sketch. [Your first session with Trellis](wiki/README.md)

From the repository root:

```powershell
# Build and validate the workspace.
cargo build --offline
cargo check --all-targets --offline
cargo test --offline

# Run the self-registering test runner with assertions enabled.
cargo run --offline -- -t Karst

# Start the desktop workbench.
cargo run --offline -- --ui
```

Offline commands require dependencies and the pinned Rust-GPU toolchain
components to be installed already. Root builds compile the shader workspace
member even when the intended runtime path is CPU-only.

The command-line interface (CLI) is the part of Trellis you use from a terminal. The examples below show the arguments to the executable. To pass one to Trellis through Cargo, put it after the separator, as in `cargo run -- -t Karst`.

```text
trellis -t [filter]       Run all or matching tests with assertions enabled
trellis -c [filter]       Run console tests
trellis -e [filter]       Run example tests
trellis -v [0|1|2]        Set test-runner verbosity
trellis --help            Show all options
```

Most component tests use `jeeves_test!` and live beside their implementation
in `_tests.rs`; they also run through Rust's standard test harness.

## Architecture

The main library modules are:

| Area | Purpose |
| --- | --- |
| `silo` | Compact containers, borrowed views, fixed queues, and traversal primitives. |
| `cove` | Self-registering tests, assertions, and the command-line test runner. |
| `heist` and `stalks` | Job execution, work stealing, synchronization, and coroutine primitives. |
| `flux` and `shard` | Stream/field serialization and composable parsing. |
| `fresco` | Formula storage, symbolic mathematics, numerical evaluation, fitting, and system folios. |
| `metron` | SAT solver, exact integer difference logic, and DPLL(T) SMT loop. |
| [`xeom`](wiki/modules/xeom.md) | Double-precision 3D frames, bounds, curves, surfaces, projections and intersections. |
| `fleck`, `fenst`, and `fascia` | Geometry import, explorer providers, and the Iced desktop workbench. |
| `swarm`, `flock`, `symph`, and `drove` | Compute contracts, CPU kernels, shared math/shaders, and Rust-GPU artifacts. |
| `rube` | Digital-circuit simulation, VCD handling, formal CEC, and waveform models. |
| `karst` | Host, link, NoC, memory-channel, and VPU fabric simulation. |
| `labyrinth` | Transformer and affine training/inference across CPU, WGPU, CUDA, and co-simulation. |
| `crew` and `zephyr` | Guest communication, runtime simulation, and Renode integration. |

For the full dependency map, execution flows, and current implementation
boundaries, see the [architecture guide](wiki/architecture.md).

## What you can do in the workbench

Run `cargo run -- --ui` from the repository root to open the desktop application. The Explorer helps you find files and built-in examples. The tab you open determines the controls and information you see. [Fascia desktop guide](wiki/modules/fascia.md)

### Follow a circuit connection

A **schematic** shows the pieces of a circuit and the wires that connect them. Open the built-in 4×4 Dadda multiplier (`example://Rube/DaddaMultiplier4x4`) or Karst memory system (`example://Karst/System`) from Examples. In the 2D schematic, follow a signal from an input on the left toward an output on the right. When one wire branches to several destinations, a dot marks the join. Hover over a wire to highlight its connected path, or hover over a pin to inspect its name and direction. Cask 3D offers a view of the component hierarchy. [Circuit exploration](wiki/modules/fascia.md#31-live-signal-probing--breadcrumbs-cask_viewrs) · [Rube circuit guide](wiki/modules/rube.md)

### Inspect a 3D model

Open a Wavefront OBJ file to see faces joined into a surface, or a PTS file to see a collection of points in space. Drag with the left mouse button to orbit around the model. Use the mouse wheel to zoom and **F** to fit the object within the view. Trellis loads and prepares geometry in the background, then the graphics processor draws it. The viewer guide includes a four-line OBJ file you can create yourself. [Geometry viewer and controls](wiki/geometry-viewer.md)

### Read a signal over time

Open a Value Change Dump (VCD) file to see a circuit’s signal history. Expand a group in the signal browser to find signals, then read their rows from left to right. Time moves across the screen. A transition marks where a value changed. The model can represent a known 0 or 1, an unknown value, and a high-impedance state where an output is not driving the signal. [Read a waveform](wiki/modules/rube.md#read-a-waveform-from-left-to-right)

### Draw and save an editable sketch

Choose **New Sketch** in the toolbar or File menu (`Ctrl+Shift+N`). Draw lines, polylines, circles, circular arcs, ellipses, and elliptical arcs with live previews. Use Select to move objects and drag their grips; use the angle fields to set an arc's start and signed sweep in degrees. Enter finishes a polyline, Escape cancels, middle-drag pans, and the wheel zooms.

Drawing shortcuts are `V` (Select), `L` (Line), `P` (Polyline), `C` (Circle), `A` (Arc), and `E` (Ellipse) while the canvas has focus. Hold Shift to constrain lines to 15-degree increments. The right panel provides object navigation and full-precision property editing. Hidden layers are omitted from the canvas; hidden and locked layers cannot be edited. Arc controls appear when a curve is selected. **Restore** asks before discarding unsaved changes.

Choose **Save Binary (.flx)** or **Save Text (.tflx)** from the sketch tab’s **File** menu. A new sketch starts with the name `Sketch` in the folder where you launched Trellis. Wait for the save to finish, then reopen the file from Explorer. Both formats retain editable shape parameters, stable entity IDs, layers and groups, units, workplane, and document identity. Save checksums and atomic file replacement help protect stored data. Closing an unsaved sketch prompts you to save, discard, or cancel. [First sketch walkthrough](wiki/README.md#put-something-on-screen)

Flux uses configurable limits when reading files. The default codec limits include 64 MiB per file, 1,000,000 items per container, and 64 nesting levels. It supports the version 1.0 preamble and typed values, and provides inspection, verification, and conversion. [Flux file format](wiki/formats/flux-file-format.md) · [Codec defaults](src/pedestel/flux/file.rs)

### Give a formula input values

Choose **File > New Math View** to explore the built-in formulas. Choose one, enter numbers for its variables in **Bindings**, and select **Eval**. Try changing just one number and evaluating again. You can also inspect terms on the canvas and use **Actions** for plotting or export. [Work through a formula with Fresco](wiki/modules/fresco.md#evaluate-a-formula-in-the-workbench)

## Current capabilities

- The desktop workbench includes GPU-backed 3D geometry viewing, digital waveform inspection, and interactive 2D/3D circuit schematic capture.
- General compute uses the CPU by default. The explicit wgpu compute backend
  can run supported GPU kernels on a compatible adapter. [Swarm compute guide](wiki/modules/swarm.md)
- Labyrinth runs affine operations and a byte-level transformer decoder across CPU (`CpuOutputPartition` scoped workers), WGPU, and CUDA (`16 B/step` training DtoH, `4 B/tok` `KvArgmaxLogits` inference), with packed multi-document masking, `Sgd`/`Adam` Flux checkpoints, Karst 2-layer and Q16.16 `rube::mac::FixedPointMacTile` co-simulation, Fascia inspection, and Python parity bindings. [Labyrinth module guide](wiki/modules/labyrinth.md)
- Rube provides circuit and VCD model infrastructure; Karst provides a
  cycle-stepped interconnect and memory-fabric model.
- Karst transport includes bounded backpressure handling, non-aliasing striped
  memory addressing, and explicit invalid-memory fault responses.
- Guest execution has library and Renode runtime paths. The hypervisor flavor
  remains planned.

Enable the hardware checks for your setup with `TRELLIS_GPU_TEST=1` for WGPU,
`TRELLIS_CUDA_TEST=1` for CUDA, and `TRELLIS_NVRTC_TEST=1` for the CUDA runtime
compiler. Renode tests need the emulator, matching guest ELF, and
`TRELLIS_RUN_RENODE_TESTS=1`.

## Further reading

- [Architecture and folder guide](wiki/architecture.md)
- [Solid modeling, visualization and AI-assisted diagnosis plan](wiki/plans/solid-modeling-and-diagnosis.md)
- [Simulation roadmap and worked traffic example](wiki/plans/geometry-simulation-roadmap.md)
- [Workbench and simulation evolution roadmap](wiki/plans/remaining-implementation-roadmap.md)
- [Geometry viewer](wiki/geometry-viewer.md)
- [Flux binary and text file format design](wiki/formats/flux-file-format.md)
- [Zephyr VM design](wiki/zephyr-vm-design.md)
- [Firmware setup notes](tools/zephyr-firmware/README.md)

## Development

Follow the repository's [engineering directives](agents/AGENTS.md) and
[formatting guide](agents/FORMATTING.md). Debugger visualizers for MSVC are
provided in [`tools/trellis.natvis`](tools/trellis.natvis).
