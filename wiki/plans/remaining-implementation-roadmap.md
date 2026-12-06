# Trellis integrated evolution roadmap

## Purpose

Trellis develops a human–AI coworking model for building Rust software people can read, reason about, and maintain. The library and workbench put that model to work in mathematics, geometry, compute, and simulation. Humans define the intent, constraints, and expected behavior. AI implements the change using Trellis conventions. A human reviewer should be able to follow where the data lives, who may read or change which range, how work traverses the data, where allocation and synchronization happen, and when a result becomes usable. [Engineering directives](../../agents/AGENTS.md) · [Architecture walkthrough](../architecture.md)

Imagine entering `x = 2` in Math View for the formula `x * x + 1`. You choose **Eval**, change `x` to `3`, and choose **Eval** again. Even if the first job finishes last, the workbench should show `10` for the current inputs. The reviewer follows the document, the inputs each worker owns, and the request identity that lets the workbench accept the right result. Apply the same reasoning to a sketch save, a compute kernel, and a simulated circuit trace. [Math View walkthrough](../modules/fresco.md#evaluate-a-formula-in-the-workbench)

`CpuOutputPartition` is the reference. It owns one disjoint writable range, preserves the global starting index when split, and returns control to the caller after scoped workers join. At a file or job boundary, ask which state gets published, who can publish it, and what remains usable if the operation fails or is cancelled. Use existing Trellis views, traversal, and execution facilities. Introduce a shared interface when concrete callers need the same guarantees and the owning subsystem boundaries remain clear. [Reference implementation](../../src/salvus/flock/kernel.rs) · [Flock walkthrough](../modules/flock.md)

## Starting point and delivery order

Source reviewed on 2026-12-05 at `a449a22`. Math View already uses owned evaluation snapshots and cancels stale jobs. Fresco has the first pass of its six architecture packages, including compact snapshots and optional evaluator diagnostics. Fascia has a command registry, document store, Heist bridge, and Examples Workspace. Some direct built-in plot opens still sample inside the UI handler. Flux has file limits, structured errors, descriptor codecs, and inspect, verify, and conversion APIs. Swarm already plans and validates standard operation bindings. Zephyr has library and Renode runtime implementations. The root Cargo manifest still couples CPU builds to desktop, GPU, and the Rust-GPU builder. [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Fresco design record](Fresco%20Architecture%20Evolution%20Plan.md) · [Flux implementation](../../src/pedestel/flux/file.rs) · [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [Zephyr runtimes](../../src/nexome/zephyr/runtime.rs) · [Cargo manifest](../../Cargo.toml)

| Stage | Outcome | Dependency and acceptance gate |
| --- | --- | --- |
| 1. Complete the workbench pilot | Follow a Math View job and an example run from request to visible result. | Start from the current app. Stale results stay out, inspection never reruns an example, and preparation costs are measured. |
| 2. Verify storage, file, and compute boundaries | Writable ranges come from their owner, import distinguishes I/O failure from end of input, and compute exposes the validated range and handoff. | Begin independently of stage 1. Sketch failure cases also exercise the desktop lifecycle verified there. |
| 3. Reuse proven model contracts | Publication and bounded execution have consistent meanings across domains and Python. | Use relevant evidence from stages 1 and 2. Demonstrate outcomes in existing workflows before extracting shared code. |
| 4. Give consumers independent build profiles | CPU, GPU, desktop, shader artifacts, and Python build and run with the dependencies each needs. | Build work can begin independently. Acceptance uses established CPU and GPU fixtures and the verified desktop and Python workflows. |
| 5. Prove a headless host and extend validated workloads | A local host runs existing models before a remote client is introduced. Reference workloads and domain extensions test specific limits. | Each extension starts after its relevant contract and build profile pass. Remote transport follows in-process host acceptance. |

## Stage 1. Complete the workbench pilot

### Connect prepared Math View services to Fascia

The direct 2D and 3D plot links submit their requests to Heist. Both use the registered `Fresco::FunctionPlotting2dAnd3d` document. The worker builds the document and samples it. A plot command from a Math View passes its own document copy to the same worker path, and the UI publishes the result only if the job is current for its origin. The tests cover completion, Stop, supersession, tab closure, and input invalidation. Document validation rejects opaque extensions before snapshot preparation. [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Fascia tests](../../src/parvis/fascia/_tests.rs) · [Snapshot validation](../../src/parvis/fenst/fresco_document.rs)

The 2026-12-05 benchmark used Windows, the pinned Rust nightly, and 11 release runs per case. Times below are medians in microseconds. UI time covers preparation before submission, and handoff covers submission to the start of an idle worker. The benchmark prints the spread in elapsed times and the process allocations during preparation and execution. [Performance harness](../../examples/fresco_perf.rs)

| Workload | UI preparation | Handoff | Worker preparation | Evaluation or sampling |
| --- | ---: | ---: | ---: | ---: |
| Evaluate one small root | 6.0 | 17.6 | 0.1 | 3.0 |
| Evaluate one root with 99 unrelated roots | 13.1 | 17.6 | 0.1 | 2.7 |
| 2D Plot command | 6.2 | 14.2 | 0.1 | 90.1 |
| Direct 2D Plot link | 0.1 | 12.8 | 58.6 | 63.3 |
| 3D Surface command | 7.8 | 20.8 | 0.1 | 867.5 |
| Direct 3D Surface link | 0.1 | 28.0 | 53.9 | 845.2 |

Review bindings, the **Actions** menu, focus, narrow layouts, and light and dark themes in the desktop app to finish the pilot.

### Simplify Examples and workbench chrome

- The Explorer **Examples** tree opens an example's detail for inspection and explicit execution. Rube and Karst rows open the interactive schematic. The workspace's circuit results still need equivalent probing and drill-down from the owned run before those rows can use the detail path. The two Fresco examples prepare their plots through Heist, and the Fleck extrusion example shows its geometry. An Output link restores the exact run, including after a newer failure or after the tab is closed. Measure layout costs and retained results on Dadda and Karst before changing layout preparation or retention.
- Use one availability decision for command search, Quick Open, menus, toolbars, context actions, and shortcuts. Give documents and commands distinct launcher modes. Restore pane sizes and visibility across restart, use one validated Settings editor with durable persistence, and preserve file identity through path aliases and reveal operations. Move feature decisions to the owning workflow and share Math and Sketch completion handling when their lifecycle guarantees match.
- Review with the keyboard from discovery through Run, Output, and Back. Exercise the full adder schematic, Crew route inspection, Fresco plots, Fleck geometry, Fenst sketch and bounded leaf, Karst hierarchy, and Dadda waveform recording. Verify one execution per Run and zero executions on browse or reopen. Check duplicate and late completion, a failed run alongside a previous pass, provider errors and retry, truncated previews, and renderer fallback to the returned tree.
- Prioritize focus and discoverability, then consider tree filtering and icons, schematic-to-Properties selection, plot pan/zoom and secondary bindings, Welcome shortcuts, and a read-only sketch canvas with a typed geometry and layer handoff. [Examples design and acceptance cases](fascia-examples-workspace.md) · [Command registry](../../src/parvis/fascia/command.rs) · [Document store](../../src/parvis/fascia/document.rs)

## Stage 2. Verify storage, file, and compute boundaries

### Make writable views originate at the owner

The audit found no in-tree callers of `Arr::GetMut` or `Arr::MutView`, and both entry points are removed. Slicing and typed casts derive writable ranges from the exclusive `MutArr` borrow. Silo storage constructs views over owned initialized buffers, Rube constructs atomic views within an exclusive bank borrow, and Heist reconstructs mutable views at its erased chore callbacks. Record and review the lifetime, initialized extent, and access proof for each remaining raw boundary. Verify disjoint partitions, global indices, and preserved output outside the writable range. Retain direct `bytemuck` use for typed byte reinterpretation and preserve backend-specific ownership. [Silo views](../../src/pedestel/silo/arr.rs) · [Rube trigger access](../../src/nexome/rube/eval.rs) · [Heist callbacks](../../src/salvus/heist/choretree.rs) · [Data abstraction review](../data-abstraction-review.md)

### Complete Flux file boundaries

`BuffStream::ReadAt` now distinguishes a byte, end of input, and a read error. `ReadBytesAt` returns a short successful view at end of input and propagates an I/O failure. The legacy parser interface keeps its byte and view behavior. The in-tree `BuffStream` file client is a test. Check the file and descriptor behavior against the specification and fill gaps in parse, validation, and file replacement coverage. Verify that failed import leaves the live model usable and that failed save preserves the previous destination and the dirty sketch state. Retain binary/text golden vectors, round trips, and sketch persistence. Treat future minor-version headers as compatibility work for a concrete producer or reader. [Stream](../../src/pedestel/flux/instream.rs) · [Short-read tests](../../src/pedestel/flux/_tests.rs) · [File contract and fixtures](../formats/flux-file-format.md)

### Expose the Swarm review record

From the repository root, run `cargo run --offline -- -t SwarmVectorAddExample` with the pinned toolchain and cached dependencies. The Cove example prints the planned bindings and ranges before dispatch. The short input limits the active prefix to two elements. The scoped CPU dispatch rejects aliased inputs before writing and produces `[11.0, 22.0, -1.0, -1.0]` after the workers join. On 2026-12-05, the opt-in WGPU parity fixture dispatched and read back VectorAdd and Collatz on the available adapter and verified alias rejection. The profile work still needs a GPU-only build that runs the parity fixture. Add a scoped kernel check when a concrete property needs evidence beyond the existing descriptor and tests. [Swarm fixtures](../../src/salvus/swarm/_tests.rs) · [Operation descriptors](../../src/salvus/swarm/ops.rs) · [Compute review experiment](../trellis-ai-generated-rust-review.md#pilot-a-checked-contract-for-vectoradd)

## Stage 3. Reuse proven model contracts

- **Stage, validate, and publish.** Compare Fresco expression transactions, Flux imports, and Fleck sketch patches. Identify the authorized owner, changed state, point of publication, and what stays usable after rejection. Exercise failed numerical preparation, a failed import, and a rejected patch. Share checks or helpers when the guarantees match. [Fresco repository](../../src/nexome/fresco/exprrepos.rs) · [Fleck sketch persistence](../../src/nexome/fleck/sketch_flux.rs)
- **Budget, step, and report (common simulation control).** Compare a Rube waveform, a Karst cycle trace, a Labyrinth decoder/training slot, a Fleck mechanical constraint solve, and a Crew/Zephyr co-simulation run. Use `nexome::simulation` (`CycleRunner`, `IStagedWork`, `ICycleModel`) paired with `rube::controller::CommandController` for handshake arbitration/VCD, Heist (`Atelier`/`ScopedExecutor`/`CancellationToken`) for bounded asynchronous and scoped worker execution, and Swarm/Flock (`CpuOutputPartition`, `WgpuComputeEngine`, `CudaOxideEngine`) for compute so RTL, neural networks, and mechanical assemblies share one stage-poll-publish/drain lifecycle. Keep simulated time distinct from elapsed wall time. For Zephyr, move `ZephyrCosimHarness` off `Arc<CrewHub>` onto `ICycleModel`, check configured routing and deterministic guest order, and verify MMIO/IRQ ordering, backpressure, disconnects, and lifecycle errors against the runtime design. [Unified simulation plan](unified-simulation-architecture-plan.md) · [Shared simulation kernel](../../src/nexome/simulation.rs) · [Rube walkthrough](../modules/rube.md) · [Karst trace](../../src/nexome/karst/fabric.rs) · [Co-simulation harness](../../src/nexome/zephyr/cosim.rs) · [Zephyr runtime design](../zephyr-vm-design.md)
- **Validate numerical and Python boundaries.** Reproduce Fresco measurements with matched inputs, profile, and toolchain. Measure sparse and shared graphs, construction, snapshot preparation, evaluation, import, and solve before adopting storage, caching, or solver changes. Retain rollback, diagnostic limits, occurrence identity, and numerical results under regression coverage. Document Python repository ownership, handle lifetime, and copy behavior, including NumPy exchange. Compare context-owned handles with the existing tensor operator interface before changing it. Preserve cross-context rejection, embedded and installed-package behavior, and type-stub parity. [Fresco performance harness](../../examples/fresco_perf.rs) · [Fresco acceptance design](Fresco%20Architecture%20Evolution%20Plan.md#verification-and-release-decision) · [Python bindings](../../src/parvis/python/fresco.rs) · [Python smoke tests](../../truss/kaa/tests/test_smoke.py)

## Stage 4. Give consumers independent build profiles

Use Cargo features to define CPU-headless, GPU-compute, desktop, SPIR-V artifact, and Python profiles. A headless build can run without opening a desktop window or compiling its toolkit. Gate exports, CLI branches, registration, examples, and shader generation together. Include the root build script and the workspace's default members in the dependency audit. Keep the root crate as the compatibility facade. Extract a package when an independent consumer or measured build improvement justifies it. [Root manifest](../../Cargo.toml) · [Shader build script](../../tools/build.rs) · [Compatibility exports](../../src/lib.rs)

| Profile | Evidence to accept it |
| --- | --- |
| CPU headless | A CPU example runs through the CLI. The selected build and dependency graph exclude Iced, WGPU, Cosmic Text, and `spirv-builder`. |
| GPU compute | A real adapter runs the WGSL parity fixture. The build excludes Iced and the Rust-GPU builder. |
| Desktop and SPIR-V artifacts | The default workbench retains its viewer, providers, and test registration. The artifact profile builds the shader explicitly. The resulting package graph is acyclic. |
| Python | A freshly built wheel installs into a clean environment and passes smoke tests. The embedded console passes its own checks with the appropriate linking mode. |

## Stage 5. Prove a headless host and extend validated workloads

### Local and remote host

First run Fresco inspection and a Rube waveform job through one CPU-headless host **in process**, using local document, job, diagnostic, and result contracts where they fit. Then define transport versioning, stale handles, cancellation acknowledgment, bounded event history, snapshot refresh, and result deduplication. A reconnecting client should recover the same Rube run and waveform once, with input and run identity that desktop and Python callers can also verify. Use the stage 3 execution contracts and the stage 4 CPU profile as prerequisites.

### Reference model workloads

Labyrinth already has an affine reference workload with CPU, WGPU, and CUDA parity, a Rube controller co-simulation, a trainable CPU decoder with Flux checkpoint replay, cached CPU generation, opt-in CUDA vocabulary projection, and initial `CycleRunner` bindings (`DecoderTokenSlot`, `DecoderBatchSlot`) alongside `KarstFabric`. The next steps harden the shared simulation kernel (`PollStatus`, attempt tags, optional VCD capture, shared `Atelier` workers instead of raw per-slot threads), couple decoder steps to Karst fabric dependencies, and move full decoder layers and training onto Swarm WGPU/CUDA under the same runner. Use the planned heat-diffusion and mechanical assembly workloads to validate continuous field/constraint layouts, boundary conditions, convergence/rejection rollback, and closed-loop co-simulation before broadening shared numerical traits. [Labyrinth implementation plan](labyrinth-implementation-plan.md#delivery-and-acceptance) · [Unified simulation plan](unified-simulation-architecture-plan.md)

### Domain extensions

- **Geometry and mechanical assemblies.** After desktop, import, and GPU checks pass, measure parsing, first upload, repaint, and cancellation on a benchmark scene. Expose `Fleck` geometric constraint relaxation (`GeometricConstraintSolver`), rigid-body/joint kinematics, and contact/mesh steps through `ICycleModel` and `AssemblyStepSlot: IStagedWork` over Heist CPU partitions (`CpuOutputPartition`) and Swarm GPU kernels so mechanical assembly simulations support incremental workbench stepping, Rube/Labyrinth closed-loop control, and clean candidate rollback on divergence or `Stop`. Check sizing and DPI scaling on supported desktop platforms when the affected path is available. [Geometry milestones](../geometry-viewer.md#remaining-milestones) · [Mechanical assembly plan](unified-simulation-architecture-plan.md#c-mechanical-assembly--cad-solvers-fleck) · [Constraint solver](../../src/nexome/fleck/sketch_constraint.rs)
- **Guest runtimes.** Use the stage 3 Renode reference trace and matching board profile and firmware before starting the planned hypervisor. Establish ELF loading and memory, deterministic instruction stepping, shared Crew MMIO, timer and IRQ semantics, then snapshot and restore. Compare normalized traces and terminal state under the same inputs. Full Zephyr RTOS and vendor board integration and a public shared-memory transport each need a supported consumer and executable fixture. [Zephyr delivery design](../zephyr-vm-design.md#hypervisor-flavor) · [Firmware prerequisites](../../tools/zephyr-firmware/README.md)
- **Interchange and shaders.** Bring a named consumer and compatibility fixture before extending EDA interchange beyond VCD. Evaluate Rust graphics shaders against the existing rendering path when a concrete workload needs them. [Current implementation boundaries](../architecture.md#6-implementation-status-and-further-reading)

## Verification for every completed work package

For each change, the human defines a concrete example and failure case. The implementation review points to the owner, ranges and traversal, allocation and synchronization, and completion or rollback. Record the acceptance evidence and any pending checks. Use the owning component's `jeeves_test!` tests for regressions. When a core data layout changes, check the MSVC debugger visualizer. For a performance decision, report repeated before and after measurements and their variation. [Engineering and verification rules](../../agents/AGENTS.md#tests-and-verification)

Run focused tests first. For a broad change, run these from the repository root with the pinned toolchain and dependencies available locally.

```powershell
cargo build --offline
cargo check --all-targets --offline
cargo test --offline
cargo clippy --all-targets --offline -- -D warnings
cargo run --offline -- -t
git diff --check
```

Look for successful command exits, passing Rust and Cove summaries, and an empty diff check. Add the profile-specific build and package checks that apply. Test GPU execution with `TRELLIS_GPU_TEST=1` and a compatible adapter. Test Renode with `TRELLIS_RUN_RENODE_TESTS=1`, the emulator, and the matching guest ELF. Record manual desktop checks and unavailable hardware or external tools alongside the automation results. [Contributor walkthrough](../README.md#run-one-small-check) · [GPU fixtures](../../src/salvus/swarm/_tests.rs) · [Renode fixtures](../../src/nexome/zephyr/_test/mod.rs)
