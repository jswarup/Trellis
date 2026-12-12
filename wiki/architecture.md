# Trellis architecture and folder guide

## Trace one action before reading the map

Open a geometry file in the workbench. The window receives your click, a loader reads the file, the geometry code turns its contents into points and faces, and a renderer draws them. If you orbit the model, the window needs a new picture, but the loader already did its job. Following that one action gives you a reason for several boxes in the diagram below.

In Rust, a module groups related code under a name. For example, `trellis::fleck` is the public name for the geometry module. A crate is a unit Rust compiles, and a Cargo workspace groups packages that build together. You can use the workbench without building each module separately. For a hands-on introduction, start with the [wiki home](README.md).

### Follow the triangle’s three coordinates

Start with an OBJ file containing three positions and a face. The file is text. The face refers to the positions by number. As the file moves through Trellis, the same triangle has several representations.

| Where you’re looking | What that stage knows | What it hands to the next stage |
| --- | --- | --- |
| Fascia Explorer | Which path you opened and which tab should show the result | A load request for that file |
| Fleck, using parsing and stream tools | Which coordinates the text contains and which positions the face refers to | A geometry asset that owns its prepared positions and faces |
| Fascia viewer state | Which asset and camera belong to this tab | The information a draw needs, including the current view |
| Swarm viewport | Which geometry buffers the graphics device has and how to draw the frame | The image shown in the tab |

If you turn the camera, follow the last two rows. The tab updates its camera and the viewport draws another frame with geometry it already has. If you open a different file, start again at the first row because the model data must be loaded. Those paths explain why file import, camera interaction, and rendering have different owners in the architecture. [Triangle walkthrough](geometry-viewer.md)

Reviewed against the repository source on 2026-12-12. This document describes the current implementation; planned capabilities are identified explicitly. Here, a module's **framework** means its abstractions, execution model, dependencies, and integration boundaries, including custom frameworks built inside Trellis.

## 1. High-level architecture

Trellis is a Rust systems and algorithms framework with a native desktop workbench. It combines custom storage, parsing, serialization, scheduling, compute, geometry, circuit simulation, and guest-machine co-simulation in one library. The executable exposes the desktop application and the project's test/example runner.

Most subsystems are Rust modules within the `trellis` crate, rather than separately deployed services or independent packages. There are three relevant build boundaries:

| Boundary | Entry point | Role |
| --- | --- | --- |
| Main Rust package | [`src/lib.rs`](../src/lib.rs), [`src/main.rs`](../src/main.rs) | Public subsystem library plus CLI and desktop executable. |
| GPU workspace member | [`src/skene/drove/Cargo.toml`](../src/skene/drove/Cargo.toml), [`src/skene/drove/src/lib.rs`](../src/skene/drove/src/lib.rs) | Rust-GPU shader crate compiled to SPIR-V by the root build script. |
| Separate firmware application | [`tools/zephyr-firmware/app/Cargo.toml`](../tools/zephyr-firmware/app/Cargo.toml) | Bare-metal RISC-V guest, explicitly excluded from the root workspace. |

The following diagram shows major uses and data paths, not every Rust import. Cove tests span the modules; Silo storage underlies most of them.

```mermaid
flowchart TD
    Main[trellis executable] --> Cove[Cove: tests and examples]
    Main --> Fascia[Fascia: Iced desktop UI]
    Fascia --> Fenst[Fenst: explorer providers]
    Fascia --> Fleck[Fleck: geometry import and assets]
    Fascia --> Rube[Rube: VCD and circuit models]
    Fascia --> Viewport[Swarm viewport: wgpu rendering]
    Fascia --> Heist[Heist: job scheduling]
    Viewport --> Symph[Symph: shared math and WGSL]
    Fleck --> Shard[Shard: grammars and parser]
    Rube --> Shard
    Rube --> Metron[Metron: SAT and SMT]
    Shard --> Flux[Flux: streams and serialization]
    Fresco[Fresco: expressions] --> Flux
    Fresco --> Metron
    Rube --> Heist
    Karst[Karst: fabric simulation] --> Swarm[Swarm: compute interfaces]
    Labyrinth[Labyrinth: transformer & co-sim] --> Swarm
    Labyrinth --> Karst
    Labyrinth --> Rube
    Swarm --> Flock[Flock: CPU kernels]
    Swarm --> Drove[Drove: GPU program contracts]
    Swarm --> Heist
    Heist --> Stalks[Stalks: work and coroutines]
    Zephyr[Zephyr: VM lifecycle] --> Crew[Crew: MMIO and routing]
    Zephyr --> Renode[External Renode process]
    Renode --> Guest[RISC-V guest ELF]
    Renode --> Crew
```

### Logical layers

| Layer | Modules | Responsibility |
| --- | --- | --- |
| Foundations | [`silo`](modules/silo.md), [`stalks`](modules/stalks.md), [`cove`](modules/cove.md) | Memory ownership, traversal, synchronization, coroutines, reusable trees, and verification. |
| Data and models | [`flux`](modules/flux.md), [`shard`](modules/shard.md), [`fresco`](modules/fresco.md), [`fenst`](modules/fenst.md), [`fleck`](modules/fleck.md) | Serialization, grammars, expression models, explorer data, and geometry. |
| Execution and acceleration | [`heist`](modules/heist.md), [`swarm`](modules/swarm.md), [`flock`](modules/flock.md), [`symph`](modules/symph.md), [`drove`](modules/drove.md) | Worker scheduling, compute contracts, CPU kernels, shared shader logic, GPU artifacts, and rendering resources. |
| Simulation, ML & Verification | [`rube`](modules/rube.md), [`karst`](modules/karst.md), [`labyrinth`](modules/labyrinth.md), [`metron`](modules/metron.md), [`crew`](modules/crew.md), [`zephyr`](modules/zephyr.md) | Digital circuits, interconnect/memory fabric, transformer training/co-sim, SAT/SMT constraint solving, guest communication, and VM execution. |
| Presentation & Scripting | [`fascia`](modules/fascia.md), [`python`](modules/python.md) | Desktop shell, file navigation, document tabs, geometry interaction, waveform display, and embedded CPython REPL scripting. |

These are explanatory groupings, not enforced dependency tiers. For example, `stalks` also supplies tree abstractions to data-oriented modules, and `swarm` contains both compute and geometry-rendering code.

### Frameworks and build dependencies

Versions below are declarations in the repository's [`Cargo.toml`](../Cargo.toml), not claims about the latest upstream releases.

| Technology | Repository use |
| --- | --- |
| Rust 2024 and Cargo | Main application/library and shader workspace member. The firmware package uses Rust 2021. |
| Pinned `nightly-2026-05-22` | Root toolchain, including the compiler components needed by Rust-GPU; see [`rust-toolchain.toml`](../rust-toolchain.toml). |
| `iced` 0.14.0 and `iced_aw` 0.14.1 | Native UI, canvas/shader integration, and menus. |
| `wgpu` 27.0 | Viewport buffers, textures, pipelines, and command encoding; WGSL and SPIR-V input features are enabled. |
| `glam` 0.25 and `bytemuck` 1.25 | Vector/matrix calculations and typed graphics-buffer layouts. |
| `corosensei` 0.1.4 | Stackful coroutine support behind Stalks. |
| `inventory` 0.3.24 | Registration of Cove tests and examples. |
| `spirv-builder` and `spirv-std` | Rust-GPU compiler integration, pinned to revision `63d5a41422010cd3f732b587b9dcd1d1a2b42de7`. |
| Renode and Python peripheral script | External machine emulation and a local TCP bridge to Crew. |

Project policy favors Flux for serialization and Heist for execution rather than adding Serde or Tokio. This is an engineering rule, not a claim that every existing module strictly follows every convention.

## 2. Main execution and data flows

### Desktop geometry viewing

1. `main.rs` dispatches `--ui` to `fascia::run_app`; Iced owns the application event loop.
2. Fascia's explorer uses Fenst to navigate filesystem content. Opening an OBJ or PTS file creates document state.
3. `fascia/geometry_load.rs` bridges Iced tasks through a bounded eight-job queue to background Heist execution. Imports are currently serial; cancellation is checked between stages.
4. Fleck parses the file through Shard/Flux and prepares immutable geometry with contiguous owned buffers, normalized positions, and retained source bounds.
5. Fascia maintains camera and display state per tab. Its shader adapter supplies Iced's existing wgpu device and queue to `swarm::viewport`.
6. The viewport caches geometry buffers, renders to offscreen color/depth targets, and composites into the tab using WGSL in Symph. Camera changes update uniforms; target resizing does not require re-importing the geometry.

Geometry must currently fit in CPU/GPU memory. Progressive loading, a complete material pipeline, and a software-rendering fallback are not established features. See [the viewer guide](geometry-viewer.md).

### Compute execution

`SwarmEngine` selects a standard operation and delegates source selection, compilation, dispatch, and synchronization through `IComputeBackend`. Its associated buffer and kernel types permit backend-specific resources. The built-in `ComputeDevice` runs CPU kernels from Flock using Heist workers; `SwarmEngine::Auto()` explicitly selects CPU.

Drove supplies host-side entry-point contracts and an embedded SPIR-V artifact for the `Double` operation. Explicit GPU compute uses `WgpuComputeEngine` on an available adapter. The viewport uses wgpu to render geometry. [Swarm compute and rendering](modules/swarm.md)

### Circuit simulation and waveform viewing

Rube builds modules, ports, netlists, and layouts, then compiles execution structures for `SimEngine`. It supports serial and parallel modes, fast kernels, and coroutine-based kernels. Simulation state can be written as VCD. Separately, existing VCD files are parsed into a model and converted to `VcdDisplayModel` for Fascia's waveform UI. File-based waveform viewing does not imply a live simulator-to-UI session.

### Fabric simulation

Karst models host requests, inter-die links, network routing, memory channels, and VPUs. `KarstFabric` coordinates fabric progress and exposes statistics; memory and VPU operations use Swarm's compute device. Both Karst and Rube implement the domain-neutral `CircuitXplr` trait, allowing multi-die interconnect topologies and digital logic blocks to be explored and rendered interactively in Fascia's 2D Cask schematic and 3D scene viewers via `example://` URIs.

### Unified simulation

The caller drives the clock, Rube controls admission and transfer, and each domain slot owns its pending result. Two slots let Karst fetch the next token while Labyrinth decodes the current one. [Simulation abstractions](unified-simulation.md#who-owns-what)

### Guest co-simulation

`ZephyrVm` selects a runtime behind `IZephyrRuntime`. `LibRuntime` models behavior directly in Rust through `ZephyrCrewDriver`. `RenodeRuntime` starts an external emulator, controls it through a TCP monitor, and services the Crew co-simulation connection on a bridge thread. The Renode Python peripheral forwards guest MMIO to the shared `CrewHub`, which routes traffic into configured nodes and receive queues.

The Crew register window starts at `0x50000000`. The guest application and Renode platform must agree with Crew's protocol. VM lifecycle exposes start, step, reset, stop, state, and diagnostics. `Hypervisor` exists as a configuration flavor but is not implemented: selecting it reaches `unimplemented!` in `ZephyrVm::new`.

## 3. Folder-by-folder framework guide

### `src/`: library and executable roots

[`lib.rs`](../src/lib.rs) declares the 21 subsystem modules (20 default plus optional `python` behind `feature = "python"`) and re-exports Cove types and registration support. [`main.rs`](../src/main.rs) handles GUI selection, test/example flags, filtering, verbosity, and runner exit status. Most source folders use `mod.rs` as their public API assembly point.

### `src/pedestel/cove/`: verification framework
*Detailed Architecture Specification: [`wiki/modules/cove.md`](modules/cove.md)*

**Framework:** custom test registration through `inventory`, shared test contexts, and macros that also generate standard Rust tests. `context.rs` defines cases, kinds, and assertion state; `jeeves.rs` defines registration/assertion/output macros; `runner.rs` discovers and executes cases.

**Boundary:** every subsystem can register tests without a central hand-maintained list. CLI assertion checking is enabled by `-t`/`-test`; console/example selection alone does not enable assertions. Tests live in `_tests.rs`.

### `src/pedestel/silo/`: storage and traversal framework
*Detailed Architecture Specification: [`wiki/modules/silo.md`](modules/silo.md)*

**Framework:** explicit ownership and contiguous storage. `Buff<T>` owns fixed-capacity heap storage, `Stash<T>` provides growable construction, and `Arr`/`MutArr` provide borrowed views. `USeg` supplies range traversal/search/sort; `Fifo`, `Stk`, and `DisjointSet` cover queues, an atomic stack view, and union-find. `traits.rs` and `cast.rs` contain indexed-access and low-level conversion helpers.

**Boundary:** foundational storage for most modules. Callers must respect ownership, aliasing, bounds, and lifetime contracts, especially around raw-pointer helpers. The current exported range type is `USeg`; the old README's `seg.rs` layout is historical.

### `src/pedestel/stalks/`: work, synchronization, and tree primitives
*Detailed Architecture Specification: [`wiki/modules/stalks.md`](modules/stalks.md)*

**Framework:** `work.rs` defines worker interfaces, work handles, and spin-based synchronization; `affinity.rs` manages CPU core masks (`CpuCoreMask`) and OS thread binding (via Win32 `SetThreadAffinityMask`); `coro.rs` wraps `corosensei` with `ICoro`, `Coro`, and yield/resume results; `node.rs` supplies reusable binary-tree operations and construction macros.

**Boundary:** supplies mechanisms to Heist, Karst, Rube, Shard, and Fresco. Heist owns higher-level scheduling; Karst uses thread affinity for NUMA multi-die scaling.

### `src/skene/heist/`: job execution framework
*Detailed Architecture Specification: [`wiki/modules/heist.md`](modules/heist.md)*

**Framework:** `Atelier` owns execution state and worker lifecycle; `Maestro` manages worker queues and stealing. `scheduler.rs` provides a 4-tier `PriorityScheduler` (`High`, `Normal`, `Low`, `Background`) with cross-worker priority stealing; `token.rs` provides `CancellationToken` and `PreemptionEpoch` for cooperative preemption. Chore trees describe job composition; `CoroChore` adapts coroutine work.

**Boundary:** runs Swarm CPU work, Rube parallel work, and background geometry imports. It uses Stalks synchronization/work handles and Silo storage. Callers such as Fascia place blocking execution off the UI thread.

### `src/pedestel/flux/`: stream, compression, and serialization framework
*Detailed Architecture Specification: [`wiki/modules/flux.md`](modules/flux.md)*

**Framework:** `IStream`, `BuffStream`, and `FixedStream` abstract input; `compress.rs` provides `FlxCompressKind` (RLE, Chunked LZ) and 64KB bounded `ChunkedStreamWriter` and `ChunkedStreamReader`; `file.rs` manages `.flx` binary headers and chunk directories. Field descriptors and import/export source/sink traits describe object data separately from output formatting. `OutStream` and `JsonOutStream` provide output support.

**Boundary:** supplies input to Shard and serialization contracts to domain objects such as Fresco expressions, CAD sketches, and Rube artifacts. Flux owns data transfer and compression contracts.

### `src/pedestel/shard/`: composable parsing framework
*Detailed Architecture Specification: [`wiki/modules/shard.md`](modules/shard.md)*

**Framework:** `IGrammar::Match` operates on a `Parser` backed by Flux's `IStream`. Markers track parsing progress and nested matches. Leaf, binary, repetition, action, character-set, whitespace, numeric, and JSON grammars compose through `ShardTree!` macro trees.

**Boundary:** reusable syntax machinery for Fleck (OBJ), Rube (Verilog, VCD, SDF), and Fresco (algebraic expressions). Domain actions construct and validate their own models.

### `src/atrium/fresco/`: symbolic expression and differentiation framework
*Detailed Architecture Specification: [`wiki/modules/fresco.md`](modules/fresco.md)*

**Framework:** an `ExprRepos` stores expression entries and variable attributes. `diff.rs` implements recursive analytical symbolic differentiation (`Differentiate`) across sum, product, quotient, power, and elementary functions. `polyexpr.rs` provides `CanonicalPolynomial` and `Monomial` with graded lexicographical ordering and algebraic operations. `termtree.rs` maps reusable Stalks tree structures into expressions.

**Boundary:** uses Silo for compact storage and Flux for serialization. Supplies symbolic representations and exact analytical gradients to Fenst's constraint solver and Python scripting.

### `src/parvis/fenst/`: explorer, sketch drafting, and constraint framework
*Detailed Architecture Specification: [`wiki/modules/fenst.md`](modules/fenst.md)*

**Framework:** `sketch.rs` models 2D parametric entities (lines, arcs, circles, dimensions); `sketch_constraint.rs` provides an iterative Newton-Raphson `ConstraintSolver` supporting 10 geometric constraint types. `waveform.rs` models digital waveforms with multi-radix bus expansion (`WaveformRadix`) and dual measurement cursors. `Xplr`, `BranchXplr`, `LeafXplr`, and `CircuitXplr` describe filesystem nodes and circuit descriptors; `cask.rs`, `cask2d.rs`, and `circuit_layout.rs` provide presentation-independent 2D/3D layouts and classical EDA schematic solvers.

**Boundary:** separates Fascia's UI from filesystem, CAD drafting, and hardware models. Trait-based adapters allow Rube circuits, Karst fabrics, and virtual configurations to render seamlessly in Cask2D.

### `src/atrium/fleck/`: geometry, CAD solids, and import framework
*Detailed Architecture Specification: [`wiki/modules/fleck.md`](modules/fleck.md)*

**Framework:** `sketch_sweep.rs` implements 3D solid sweep along 3D curves using Frenet and Bishop parallel transport frames; `sketch_loft.rs` performs multi-profile lofting; `sketch_csg.rs` computes Boolean CSG Union/Difference/Intersection meshes. `sketch_extrude.rs` and `sketch_revolve.rs` provide linear and rotational solids. `ptio.rs` and `waveobjio.rs` parse PTS and OBJ assets into contiguous `GeometryAsset` buffers.

**Boundary:** depends on Shard/Flux, Silo, and Fenst sketches. Owns 3D solid construction and geometry preparation; Fascia owns interaction and Swarm owns GPU resources. All solid operations guarantee watertight manifold boundary meshes.

### `src/skene/swarm/`: compute abstraction and GPU acceleration framework
*Detailed Architecture Specification: [`wiki/modules/swarm.md`](modules/swarm.md)*

**Framework:** `traits.rs` defines buffers, kernels, backend/source kinds, dimensions, and errors. `backend.rs` defines `IComputeBackend`. `wgpu_engine.rs` implements `WgpuComputeEngine` for compute pipelines and staging-buffer readback. `cpu.rs` contains the CPU compute device. `ops.rs` maps shared operations to executable sources. `viewport.rs` owns persistent geometry uploads, render pipelines, depth/color targets, and composition.

**Boundary:** integrates Heist, Flock, Symph, Drove, and Fleck. The CPU path is the default. GPU tests cover specific workloads on an available adapter.

### `src/skene/flock/`: CPU kernel framework
*Detailed Architecture Specification: [`wiki/modules/flock.md`](modules/flock.md)*

**Framework:** `kernel.rs` contains CPU kernel function types and the standard-operation closure mapping, exposed by `mod.rs`.

**Boundary:** consumed by Swarm's CPU device as the CPU equivalent of compute operations.

### `src/skene/symph/`: shared computation and shader logic
*Detailed Architecture Specification: [`wiki/modules/symph.md`](modules/symph.md)*

**Framework:** `compute.rs` defines standard operation identities and labels; `compshade.rs` supplies portable computation helpers; `vertshade.rs` defines camera/vertex transformation contracts. `viewport.wgsl`, `composite.wgsl`, `transparency.wgsl`, and `labels.wgsl` are active graphics and billboard shaders.

**Boundary:** common operation/math definitions support the CPU/GPU separation. Active shaders are loaded by Swarm's viewport and Fascia's rendering passes.

### `src/skene/drove/` and `src/skene/drove/src/`: GPU contracts and shader crate
*Detailed Architecture Specification: [`wiki/modules/drove.md`](modules/drove.md)*

**Framework:** this directory has two distinct compilation roles. The outer `mod.rs`, `compute.rs`, `geometry.rs`, and `composite.rs` compile as part of `trellis` and expose host-side entry-point contracts. The nested `src/lib.rs` and its modules form the separate `drove` workspace crate using `spirv-std`.

**Boundary:** [`tools/build.rs`](../tools/build.rs) invokes `SpirvBuilder` for `spirv-unknown-vulkan1.1`, requires a single output module, and exports `DROVE_SPV_PATH`; the host compute module embeds it.

### `src/drove_host/`: empty local directory

This directory is empty in the reviewed checkout and is not declared in `src/lib.rs` or the workspace manifest. Active host-side Drove contracts are in `src/skene/drove/`; this directory contributes no additional module or build boundary.

### `src/atrium/rube/`: digital circuit, EDA, and waveform framework
*Detailed Architecture Specification: [`wiki/modules/rube.md`](modules/rube.md)*

**Framework:** `module.rs`, `netlist.rs`, and `layout.rs` represent circuit structure. `verilog_shard.rs` ingests IEEE-1364 structural netlists; `aiger.rs` ingests AIGER models and proves formal equivalence via CDCL SAT miters; `sta.rs` performs SDC-driven DAG Static Timing Analysis (WNS, TNS); `sdf.rs` back-annotates IEEE 1497 delays; `vcd_stream.rs` provides bounded $O(1)$ streaming VCD traces. `engine.rs` manages 4-state simulation and `StepCycle` lockstep co-sim.

**Boundary:** uses Silo, Stalks, Heist, Shard, and Flux. Core domain structures maintain zero-`Arc` and zero-`Rc`/`RefCell` compliance. Fascia consumes its VCD display model and interactive 2D schematics.

### `src/atrium/karst/`: interconnect and memory-fabric framework
*Detailed Architecture Specification: [`wiki/modules/karst.md`](modules/karst.md)*

**Framework:** `fabric.rs` coordinates the multi-fabric model. `worker.rs` implements `KarstWorker` and `KarstDmaRingBuffer` for zero-copy inter-die flit transfer. `AdvanceIndependentWithAffinity` binds die simulation threads to dedicated CPU cores. Host nodes issue transactions; fabric nodes combine NoC routing, links, queues, memory channels, and VPUs. `link.rs` defines flits and channels; `circuit_xplr.rs` and `scene.rs` expose the multi-die interconnect hierarchy to schematic capture.

**Boundary:** uses Silo queues, Stalks CPU affinity, and Swarm compute buffers/kernels. Domain circuit structures maintain zero-`Arc` ownership. Registered as `example://Karst/System`.

### `src/atrium/labyrinth/`: transformer training & co-simulation framework
*Detailed Architecture Specification: [`wiki/modules/labyrinth.md`](modules/labyrinth.md)*

**Framework:** trains and runs affine models and byte-level decoder transformers across CPU (`CpuOutputPartition` + `ScopedExecutor`), WGPU, and CUDA (`decoder_kernels.cu` / `.wgsl`), with Flux `F64` checkpoints and Rube/Karst `IStagedWork` co-simulation slots.

**Boundary:** consumes Swarm compute backends, Silo views, Flux checkpoints, and Rube/Karst cycle-stepped handoffs.

### `src/atrium/metron/`: SAT & integer difference constraint framework
*Detailed Architecture Specification: [`wiki/modules/metron.md`](modules/metron.md)*

**Framework:** `sat.rs` provides contiguous clause storage (`SatProblem`) and iterative trail-based DPLL (`SatWorkspace`); `arith.rs` implements Bellman–Ford integer difference logic (`x - y <= c`) with exact `i128` models and negative-cycle conflict extraction; `smt.rs` orchestrates the DPLL(T) conflict-learning loop (`SmtProblem`, `SmtWorkspace`).

**Boundary:** used by `rube/aiger.rs` (`AigSatAdapter`) for combinational equivalence checking and `fresco/constraints.rs` (`FrescoConstraintSession`) for Boolean and integer difference constraints.

### `src/atrium/crew/`: guest communication framework
*Detailed Architecture Specification: [`wiki/modules/crew.md`](modules/crew.md)*

**Framework:** `protocol.rs` defines MMIO registers, status bits, and co-simulation packets. `CrewNode` owns receive state and counters; `CrewHub` owns node lookup, configured routing, MMIO handling, callbacks, and reset behavior. `vm_adaptor.rs` and `vm_runner.rs` provide VM-facing adaptation/runner abstractions.

**Boundary:** shared by Zephyr's library driver and Renode bridge, using Silo storage and Stalks synchronization. Zero-`Arc` ownership throughout `CrewHub` and `CrewNode`. The hub handles device semantics; CPU instruction execution belongs to the runtime/emulator.

### `src/atrium/zephyr/` and `src/atrium/zephyr/_test/`: guest runtime & co-simulation framework
*Detailed Architecture Specification: [`wiki/modules/zephyr.md`](modules/zephyr.md)*

**Framework:** `app.rs` owns `ZephyrVm`; `config.rs` holds flavor/machine/execution settings; `runtime.rs` defines `IZephyrRuntime`, `LibRuntime`, and `RenodeRuntime`; `driver.rs` implements the host-side Crew driver; `cosim.rs` implements `ZephyrCosimHarness`, `CosimPortMap`, and `CosimStepSummary` for lockstep co-simulation with Rube; `shm.rs` implements lock-free `ShmRingBuffer` shared memory.

**Boundary:** depends on Crew and an external Renode executable/ELF for compiled guest execution. Bridges guest CPU instruction steps directly to digital hardware clock cycles.

### `src/parvis/fascia/`: native desktop framework
*Detailed Architecture Specification: [`wiki/modules/fascia.md`](modules/fascia.md)*

**Framework:** Iced application state and messages in `app.rs` drive a shell composed of activity bar, explorer, menus, toolbar, tabs, and status bar. `theme.rs` owns appearance. `cask_view.rs` renders interactive 2D schematics with live signal probing (`LogicLevel`), pin badges, wire coloring, and breadcrumbs. `waveform.rs` renders digital buses with hex diamonds, radix formatting, and dual measurement cursors. `sketch_canvas.rs` renders 2D CAD sketches using sorted `USeg Buff` cache without `RefCell`. `python_console.rs` provides an embedded Python REPL tab. `camera.rs` and `geometry_view.rs` manage 3D viewport rendering.

**Boundary:** orchestrates Fenst, Fleck, Rube, Karst, Heist, Swarm, and Python while keeping widget state in the UI layer. Per-document state belongs to tabs.

### `src/parvis/python/`: in-process scripting runtime and PyO3 bindings
*Detailed Architecture Specification: [`wiki/modules/python.md`](modules/python.md)*

**Framework:** embedded CPython 3.12 interpreter and dual-mode PyO3 binding facade. Exposes `PyLayout` and `PySimEngine` (`circuit.rs`) for digital circuit construction, stepping, signal probing, and Verilog export; `PySketchDocument` (`sketch.rs`) for 2D parametric drafting, constraint relaxation, and watertight 3D solid extrusion; `PyGeometryAsset` (`geometry.rs`) for 3D meshes and point clouds; `PySession` (`session.rs`) for workspace state; and `PythonConsoleEngine` (`console.rs`) for the interactive GUI REPL tab.

**Boundary:** integrates Rube, Fenst, Fleck, and Fascia. Inittab injection links bindings statically before Python initialization; Windows DLL discovery locates host Python runtimes dynamically. Also packaged into external distribution wheels in `truss/kaa/`.

### `tools/`: build and development infrastructure

| Folder or file | Framework and responsibility |
| --- | --- |
| [`build.rs`](../tools/build.rs) | Root Cargo build script; compiles the shader crate and exposes the generated artifact path. It runs as part of ordinary root builds. |
| [`format.py`](../tools/format.py) | Repository-specific Python source formatting support alongside `rustfmt.toml`. |
| [`trellis.natvis`](../tools/trellis.natvis) | MSVC debugger visualizations for core data structures. |
| `renode/platforms/` | `.repl` platform description for the AE350/N25 machine and memory/peripheral layout. |
| `renode/scripts/` | `.resc` startup commands and `crew_pydev.py`, which connects the emulated MMIO device to the host socket bridge. `__pycache__/` is generated Python cache. |
| `zephyr-firmware/` | Firmware documentation and the separate guest application; the README also describes a future/vendor Zephyr board-support setup. |
| `zephyr-firmware/app/` | Rust `no_std`/`no_main` guest, package manifest, linker script, and build script. The current implementation is bare-metal firmware with UART and Crew MMIO access. |
| `zephyr-firmware/app/src/` | Guest startup and application code in `main.rs`. |
| `zephyr-firmware/app/.cargo/` | Cross-compilation config for `riscv32imac-unknown-none-elf` and linker arguments. |
| `zephyr-firmware/app/target/` | Generated firmware build products, outside the root build output. |
| `drove-build/` | Local residual directories/build output, including `.cargo/`, `src/`, and `target/`; no active package manifest was present in the reviewed tree. The current shader build is owned by `tools/build.rs`. |

Renode is an external installation. Do not assume `tools/renode/bin/` exists simply because the firmware README shows it as an expected local layout. The current runtime also supports configured executable/script paths.

### Documentation, fixtures, configuration, and generated folders

| Folder | Role |
| --- | --- |
| `wiki/` | This architecture guide plus viewer documentation and VM design. |
| `wiki/plans/` | Active roadmap ([`remaining-implementation-roadmap.md`](plans/remaining-implementation-roadmap.md)) and completed Metron plans ([`metron-implementation-plan.md`](plans/metron-implementation-plan.md), [`metron-integrated-enhancement-plan.md`](plans/metron-integrated-enhancement-plan.md)). |
| `agents/` | Engineering and formatting directives. These specify intended ownership/API conventions, testing practices, and change discipline. |
| `truss/` | Python binding extension package (`truss/kaa/`) and interactive Jupyter notebooks (`truss/notebooks/`). |
| `.vscode/` | Editor settings, extension suggestions, build tasks, and debugger launch profiles. `tools/trellis.natvis` supplies MSVC debugger visualizations. |
| `workdir/testfiles/` | Checked-in OBJ meshes and a PTS point cloud used for geometry exploration and testing. `workdir/` is local working data, not another application package. |
| `tests/` | Empty in the reviewed checkout. Component tests live with their source modules. |
| `out/` | Ignored generated outputs, including VCD traces, `gen/` JSON output, and `zephyr/ae350-n25/zephyr.elf`. These are artifacts rather than source packages. |
| `target/` | Ignored root Cargo build products, compiler caches, and shader-build outputs. |
| `.git/` | Version-control metadata; outside the application architecture. |

Root configuration also includes `Cargo.lock` for dependency resolution, `.gitignore`, `.editorconfig`, `rustfmt.toml`, and editor/agent rule files. Generated cache trees do not introduce additional framework boundaries.

## 4. Cross-cutting design rules

**Ownership and memory:** project policy favors compact contiguous storage, borrowed views, `u32` container indexing, and explicit growth/ownership decisions. Silo is the primary abstraction boundary. UI and external-library adapters also use standard Rust containers where required by their implementations.

**Concurrency:** Heist handles custom jobs and work stealing; Stalks supplies synchronization and coroutine mechanisms. Iced manages UI tasks, the geometry loader bridges into background execution, and Renode has process/socket/thread lifecycle concerns. These are related execution paths, not one universal async runtime.

**Data formats:** Shard owns reusable parsing mechanics, Flux owns streams and field-oriented import/export, and domain modules own semantics. Files are the principal persistence/interchange mechanism visible here: OBJ, PTS, VCD, JSON, and guest ELF artifacts. No application database or hosted API service is configured in the reviewed source.

**Testing:** most modules register cases through `jeeves_test!` in `_tests.rs`; Zephyr uses `_test/mod.rs`. The default Cargo feature `tests` enables many module test registrations, though some modules declare their test module unconditionally. Disabling default features should not be described as removing all test code.

## 5. Build and verification entry points

Run from the repository root:

```powershell
cargo build --offline
cargo check --all-targets --offline
cargo test --offline
cargo run --offline -- -t Silo
cargo run --offline -- -t Geometry
cargo run --offline -- --ui
```

Offline commands require dependencies and the pinned compiler components to be installed already. Root builds invoke Rust-GPU even when the intended runtime use is CPU-only. The firmware application is built separately from its own directory and requires its RISC-V target.

`cargo build` makes the executable you can run. `cargo check --all-targets` checks types across targets such as the library and examples. `cargo test` starts Rust’s test harness and prints a result for each test target. The commands with `cargo run -- -t` start Trellis’s own test runner and select cases by name. In a focused run, look for a positive test count and zero failures. [Reading Cove output](modules/cove.md#read-one-result-from-the-runner)

Set `TRELLIS_GPU_TEST=1` for WGPU, `TRELLIS_CUDA_TEST=1` for CUDA, and `TRELLIS_NVRTC_TEST=1` for the CUDA runtime compiler fixture. Each needs its compatible hardware and runtime. Renode tests require the emulator, guest ELF, and `TRELLIS_RUN_RENODE_TESTS=1`. Manual UI input, window composition, and DPI behavior need separate interactive verification.

## 6. Implementation status and further reading

| Area | Current boundary |
| --- | --- |
| Desktop geometry | GPU-backed viewer is implemented; large-asset streaming and advanced import/rendering features remain follow-up work. |
| General compute | The default engine uses the CPU. Explicit wgpu compute supports the backend’s available kernels and requires a compatible adapter. |
| Labyrinth | The affine fixture and byte decoder (scoped CPU workers, packed multi-document masking, `Sgd`/`Adam` + Flux checkpoints, cached & `4 B/tok` `KvArgmaxLogits` inference, device-resident CUDA/WGPU training) execute across CPU, WGPU, and CUDA with Heist two-slot pipelines, Karst 2-layer co-simulation, `rube::mac::FixedPointMacTile`, Rube waveforms in Fascia, Python parity bindings, and matched release benchmarks (`labyrinth_perf.rs`). [Labyrinth module guide](modules/labyrinth.md) |
| Rust graphics shaders | Host contracts exist; actual geometry/composite shaders remain WGSL. |
| Guest execution | Library and Renode runtime implementations exist; Hypervisor selection is unimplemented. |
| Guest firmware | Checked-in guest is bare-metal Rust; full Zephyr RTOS/vendor board integration is a separate undertaking. |
| Shared-memory guest transport | Zephyr exports the ring buffer, packet, and control-block types. The fixtures exercise the ring in process. Guest runtime integration remains planned. |
| EDA interchange | VCD model/parser/writer/display code exists; the broader interchange roadmap is not a catalogue of completed formats. |

### Detailed Subsystem Architecture Specifications

Comprehensive, feature-by-feature architecture specifications are provided across Trellis's subsystems:

| Subsystem | Layer | Specification Document | Primary Mission |
|---|---|---|---|
| `cove` | Foundations | [`wiki/modules/cove.md`](modules/cove.md) | Distributed verification harness and `inventory` test registration. |
| `silo` | Foundations | [`wiki/modules/silo.md`](modules/silo.md) | Contiguous storage, borrowed views (`Arr`/`MutArr`), and `USeg` range traversal. |
| `stalks` | Foundations | [`wiki/modules/stalks.md`](modules/stalks.md) | `Spinlock`, `WorkPtr`, binary AST nodes, and stackful coroutines (`Coro`). |
| `flux` | Data & Models | [`wiki/modules/flux.md`](modules/flux.md) | Stream abstraction, field-oriented serializers, and structured JSON output. |
| `shard` | Data & Models | [`wiki/modules/shard.md`](modules/shard.md) | PEG-style parser combinators (`<`, `\|`, `*`) and numeric lexers. |
| `fresco` | Data & Models | [`wiki/modules/fresco.md`](modules/fresco.md) | Symbolic mathematical expressions and binary term trees. |
| `fenst` | Data & Models | [`wiki/modules/fenst.md`](modules/fenst.md) | Provider-neutral explorer hierarchy and filesystem streaming. |
| `fleck` | Data & Models | [`wiki/modules/fleck.md`](modules/fleck.md) | Wavefront OBJ and PTS point cloud ingestion and `GeometryAsset` compiling. |
| `heist` | Execution & Acceleration | [`wiki/modules/heist.md`](modules/heist.md) | Work-stealing scheduler, affinity queues (`Require`), monotonic ordering, and chore DAGs. |
| `flock` | Execution & Acceleration | [`wiki/modules/flock.md`](modules/flock.md) | SIMD/CPU compute kernels and disjoint output partitioning (`CpuOutputPartition`). |
| `symph` | Execution & Acceleration | [`wiki/modules/symph.md`](modules/symph.md) | Shared math algorithms, WGSL shaders (`viewport.wgsl`, `composite.wgsl`), and camera uniforms. |
| `drove` | Execution & Acceleration | [`wiki/modules/drove.md`](modules/drove.md) | Rust-GPU SPIR-V shader crate and host entry-point contracts. |
| `swarm` | Execution & Acceleration | [`wiki/modules/swarm.md`](modules/swarm.md) | Hardware-neutral compute engine (`SwarmEngine`, CPU, WGPU, CUDA) and host WGPU viewport canvas. |
| `rube` | Simulation | [`wiki/modules/rube.md`](modules/rube.md) | 4-state logic simulator, SoA `FastWarp`, `CoroWarp`, Q16.16 `FixedPointMacTile`, VCD pipeline, and synchronous cycle/command orchestration. |
| `labyrinth` | Simulation & ML | [`wiki/modules/labyrinth.md`](modules/labyrinth.md) | Affine & byte-level causal transformer decoder across CPU, WGPU, and CUDA with Flux checkpoints and Karst/Rube co-simulation. |
| `karst` | Simulation | [`wiki/modules/karst.md`](modules/karst.md) | Multi-die SoC fabric, NoC routing, DDR5 channels, VPUs, and parallel die stepping. |
| `crew` | Simulation | [`wiki/modules/crew.md`](modules/crew.md) | Guest MMIO window (`0x50000000`), packet routing hub (`CrewHub`), and socket bridge. |
| `zephyr` | Simulation | [`wiki/modules/zephyr.md`](modules/zephyr.md) | Guest VM lifecycle, `LibRuntime` emulation, and external `RenodeRuntime` controller. |
| `fascia` | Presentation | [`wiki/modules/fascia.md`](modules/fascia.md) | Native desktop shell (Iced), 3D viewport canvas, and digital waveform viewer. |
| `python` | Presentation & Scripting | [`wiki/modules/python.md`](modules/python.md) | Embedded CPython REPL host and dual-mode PyO3 bindings for circuits, sketches, geometry, Fresco, and Labyrinth. |

Consult these documents for current architecture, design context, and complete API references:

- [File, Class/Struct, Trait & Method Reference](project-reference.md)
- [Unified Simulation Code Reference](unified-simulation-reference.md)
- [Geometry viewer](geometry-viewer.md)
- [Workbench and simulation evolution roadmap](plans/remaining-implementation-roadmap.md)
- [Zephyr VM design](zephyr-vm-design.md)
- [Firmware setup notes](../tools/zephyr-firmware/README.md)
- [Engineering directives](../agents/AGENTS.md) and [formatting guide](../agents/FORMATTING.md)
