# Trellis workbench and framework evolution roadmap

## Purpose

Open the Full Adder example, run it once, and follow a signal from an input pin to the sum output. Close the tab and reopen that run from **Output**. You should see the same circuit and be able to continue inspecting it. That workflow gives Trellis one goal for both its user interface and its framework. The workbench makes the input, action, result, and failure easy to find. The framework makes it clear who owns the data, which ranges may change, and when the result is safe to use.

Trellis develops a human–AI coworking model for Rust people can read, reason about, and maintain. Humans define the outcome, constraints, and acceptance examples. AI implements the workflow using Trellis conventions. Human reviewers follow data ownership, access, traversal, allocation, synchronization, and publication across the same path the user takes. [Engineering directives](../../agents/AGENTS.md) · [Architecture walkthrough](../architecture.md)

## How the workbench and framework fit together

```mermaid
flowchart LR
    A[Open, edit, or run] --> B[Fascia resolves the command and target]
    B --> C[The owning subsystem prepares the inputs]
    C -->|Background work| D[Heist runs the job]
    C -->|Local operation| E[The owner checks the result and publishes it]
    D --> E
    E --> F[Document, Properties, or Output]
```

Fascia owns command routing, focus, pane state, and presentation. Fenst supplies documents and resource inspection. Fresco, Fleck, Flux, Swarm, and the simulation modules own their model, storage, and execution rules. A background job carries owned inputs and a request identity. Its destination accepts the result when that identity matches the pending request for the document revision or run. The same workflow should expose errors, cancellation, and the last usable result wherever they apply. [Fascia document store](../../src/parvis/fascia/document.rs) · [Heist bridge](../../src/parvis/fascia/heist_bridge.rs) · [Fenst resource interfaces](../../src/parvis/fenst/xplr.rs)

Use `CpuOutputPartition` as the reference contract. It owns a disjoint writable range, preserves global indices when split, and joins scoped workers before returning. At a job or save boundary, identify the equivalent owner, data or range, handoff, and completion or rollback. Reuse a small interface when concrete consumers need the same guarantees. [Flock implementation](../../src/salvus/flock/kernel.rs)

## Starting point and delivery order

Reviewed on 2026-12-05 at `7cc663e`. Math View has owned evaluation snapshots and Heist-backed plot jobs. Example Output links reopen a specific run, and the workspace can show Fresco plots and Fleck geometry. Rube and Karst Explorer rows still open the interactive schematic through a URI. Silo writable slices and casts start from an exclusive view, Flux buffered reads distinguish end of input from I/O failure, and Swarm exposes a CPU operation review example. The default dependency graph still couples the desktop, GPU compute, and shader build. [Workbench dispatch](../../src/parvis/fascia/app.rs) · [Examples Workspace](../../src/parvis/fascia/examples_workspace.rs) · [Flux stream](../../src/pedestel/flux/instream.rs) · [Swarm fixtures](../../src/salvus/swarm/_tests.rs) · [Cargo manifest](../../Cargo.toml)

| Stage | What the user can do | Framework outcome and dependency |
| --- | --- | --- |
| [1. Workbench pilot](#stage-1-complete-the-workbench-pilot) | Discover, run, inspect, and reopen the same example. Use the keyboard through the full sequence. | Fascia and Fenst use the owned run for interactive views, with consistent commands and stable identity. Start with Full Adder. |
| [2. Storage, files, and compute](#stage-2-verify-storage-file-and-compute-boundaries) | Reopen an editable sketch after a save and inspect what a calculation touched. | Flux and Fleck verify publication and rollback. Silo, Flock, and Swarm verify ranges and completion. Start boundary work independently and use the stage 1 shell conventions for its UI. |
| [3. Models across entry points](#stage-3-reuse-proven-model-contracts) | Inspect a waveform, cycle trace, or numerical result and see its inputs, limits, and stopping reason. | Use the tested job and result rules from stages 1 and 2. Reuse contracts across desktop, command-line, and Python callers when the domain guarantees agree. |
| [4. Independent builds](#stage-4-give-consumers-independent-build-profiles) | Choose the desktop, CPU command line, GPU compute, or Python for the same supported workflow. | Separate dependencies and artifacts while retaining the verified workflows. Dependency audit can start in parallel with the pilot. |
| [5. Headless host and extensions](#stage-5-prove-a-headless-host-and-extend-validated-workloads) | Recover a running job after reconnecting and inspect richer geometry and guest results. | Prove an in-process host first. Start each extension after its workflow, contracts, and build profile pass. |

## Stage 1. Complete the workbench pilot

### Simplify Examples and workbench chrome

**Full Adder pilot.** Explorer and Quick Open can find Full Adder. The run owns the returned circuit, and Fenst resolves module paths inside that result. Fascia uses its interactive schematic for pin and net highlighting, module drill-down, breadcrumbs, and Properties. Output links and Quick Open can reopen the exact run at the retained level. The automated pilot also supplies two different circuit results at one catalog URI to check that refresh, theme changes, and navigation read the retained circuit. Extend the Explorer detail path to Dadda and Karst after checking their interactions and layout costs. [Pilot walkthrough](../modules/fascia.md#inspect-a-full-adder-run) · [Example run owner](../../src/parvis/fascia/examples_workspace.rs) · [Examples acceptance cases](fascia-examples-workspace.md#acceptance-evidence)

**Shell behavior.** Quick Open searches resources and the Command Palette lists commands. Reuse registry availability across menus, toolbars, context actions, and shortcuts. Keep one visible suite filter and restore it on Back. Resolve aliases and reveal actions to the same resource identity. Keep pane visibility, splitter sizes, and theme in one validated preferences record and use one Settings editor to persist it. The pilot restores focus to the gallery search on return. Extend focus restoration to other popups and inspectors. Move lifecycle decisions from app dispatch into the relevant workflow when the scope is clear. [Command registry](../../src/parvis/fascia/command.rs) · [Launcher](../../src/parvis/fascia/popups.rs) · [Pane layout](../../src/parvis/fascia/shell.rs) · [Settings provider](../../src/parvis/fenst/settings.rs)

**Acceptance.** Walk from Explorer through Run, schematic or result tree, Output, and Back with the keyboard. Count one execution for each Run and zero for browse, renderer switches, and reopen. Compare a successful run and a later failed run. Check duplicate and late completion, a provider read failure and retry, bounded previews, and fallback to the returned tree. Verify that Run, Stop, and result navigation remain reachable at 1280 × 800 and 900 × 600 logical pixels in light and dark themes. Restart after setting a pane size and visibility, then check what was restored. Exercise Crew route inspection, Fresco plots, Fleck geometry, a Fenst sketch or bounded leaf, and Dadda waveform recording alongside the circuit pilot. [Fascia tests](../../src/parvis/fascia/_tests.rs)

Prioritize focus, discoverability, and all current circuit interactions. Take up tree filtering and icons, Welcome actions, plot pan and zoom and secondary bindings, or a read-only sketch canvas when a tested workflow needs them. The sketch view needs a typed handoff that includes geometry and layers. Measure first layout and retained-result costs with Dadda and Karst before changing layout placement or retention. [Original renderer and layout design](fascia-examples-workspace.md#renderer-contracts)

### Connect prepared Math View services to Fascia

Use Math View as the reference for the job controls. For `x * x + 1`, submit with `x = 2`, change it to `3`, and submit again. The view should show `10` even if the first job finishes last. Evaluate, plot, Stop, and close should all follow the same command and focus rules, with diagnostics attached to the correct request. Preserve the existing completion, cancellation, supersession, and input invalidation cases. Compare the Math and Sketch worker handoffs before sharing their completion logic. [Math View walkthrough](../modules/fresco.md#evaluate-a-formula-in-the-workbench) · [Math View source](../../src/parvis/fascia/math_view.rs) · [Sketch jobs](../../src/parvis/fascia/sketch_job.rs)

The 2026-12-05 benchmark used Windows, the pinned Rust nightly, and 11 release runs per case. These are medians in microseconds. Preparation measures input capture before submission. Handoff measures submission to the start of an idle worker. The harness prints the timing spread and process allocations. Use these measurements when revisiting the document copy used by plot commands. [Performance harness](../../examples/fresco_perf.rs)

| Workload | UI preparation | Handoff | Worker preparation | Evaluation or sampling |
| --- | ---: | ---: | ---: | ---: |
| Evaluate one small root | 6.0 | 17.6 | 0.1 | 3.0 |
| Evaluate one root with 99 unrelated roots | 13.1 | 17.6 | 0.1 | 2.7 |
| 2D Plot command | 6.2 | 14.2 | 0.1 | 90.1 |
| Direct 2D Plot link | 0.1 | 12.8 | 58.6 | 63.3 |
| 3D Surface command | 7.8 | 20.8 | 0.1 | 867.5 |
| Direct 3D Surface link | 0.1 | 28.0 | 53.9 | 845.2 |

## Stage 2. Verify storage, file, and compute boundaries

### Complete Flux file boundaries

**Workflow.** Draw a circle, save it, change its radius while a save is pending, and reopen the saved file. Show which revision was saved. A failed replacement keeps the previous file and the unsaved edit. A failed import reports the cause and leaves the open document usable.

**Framework and check.** Fascia owns visible save state and the save request. Fleck maps the sketch fields. Flux validates the encoding and publishes the completed file. Reuse the fallible `BuffStream::ReadAt` and `ReadBytesAt` boundary where a caller needs it. Keep the legacy parser entry points and use binary and text round trips as the compatibility check. Inject short reads, read and validation failures, and failed file replacement. Verify that a completed save marks exactly the accepted revision clean. Tie future minor-version headers to a concrete producer or reader. [Flux file contract](../formats/flux-file-format.md) · [Fleck persistence](../../src/nexome/fleck/sketch_flux.rs) · [Buffered read tests](../../src/pedestel/flux/_tests.rs)

### Make writable views originate at the owner

Follow the sketch and compute paths to their storage. Keep `Arr` read-only and use owner-derived `MutArr` for writable ranges. The previous migration removed the two shared-view write accessors and made slicing and typed casts start from exclusively borrowed storage. Document and review remaining raw boundaries starting with Silo storage, Rube's exclusive atomic bank borrow, and Heist's erased callbacks. For each, record lifetime, initialized extent, and the access guarantee. Keep direct `bytemuck` use for typed byte reinterpretation and preserve backend-specific ownership. Check partition disjointness, global indices, and the untouched output tail. [Silo views](../../src/pedestel/silo/arr.rs) · [Rube trigger access](../../src/nexome/rube/eval.rs) · [Heist callbacks](../../src/salvus/heist/choretree.rs) · [Data abstraction review](../data-abstraction-review.md)

### Expose the Swarm review record

Use the current `SwarmVectorAddExample` as the acceptance fixture. From the repository root with the pinned toolchain and cached dependencies, run `cargo run --offline -- -t SwarmVectorAddExample`. Look for two active elements, the planned binding ranges, and `[11.0, 22.0, -1.0, -1.0]` after scoped workers join. The fixture also verifies that alias rejection leaves the output intact. Use one registered workbench example to pass that operation review record and its completion observations to inspection or Output. Opening the inspector reads the retained result. On 2026-12-05 the opt-in WGPU fixture verified VectorAdd and Collatz on the available adapter. Repeat it under the stage 4 GPU-only build. [Swarm fixtures](../../src/salvus/swarm/_tests.rs) · [Operation descriptors](../../src/salvus/swarm/ops.rs) · [Review design](../trellis-ai-generated-rust-review.md#pilot-a-checked-contract-for-vectoradd)

## Stage 3. Reuse proven model contracts

| Workflow and visible result | Framework change and acceptance |
| --- | --- |
| **Run and inspect a circuit or guest.** From a Dadda run, record a waveform, find that result in Output, and inspect the channels from the requesting run. Use Karst and Crew/Zephyr to show cycle and guest progress. | Compare each run's budget, simulated work, stop reason, trace truncation, and result owner. Retain each domain's step type. Verify deterministic guest routing and order, then capture a normalized Renode boot, exchange, and reset trace. Check MMIO and interrupt ordering, backpressure, disconnects, and lifecycle errors. [Rube waveform guide](../modules/rube.md) · [Karst trace](../../src/nexome/karst/fabric.rs) · [Zephyr co-simulation](../../src/nexome/zephyr/cosim.rs) |
| **Reject a change and keep working.** Leave the current model available after rejected formula preparation, sketch edit, or file import. | Compare Fresco transactions, Fleck patches, and Flux imports. In each, identify who stages the data, when validation finishes, and which owner publishes. Share checks or code when the rollback guarantees match. Preserve existing serialization and active document identity. [Fresco transactions](../../src/nexome/fresco/exprrepos.rs) · [Flux format](../formats/flux-file-format.md) |
| **Repeat a numerical task from desktop and Python.** Use matching inputs to compare the result and diagnostic meaning. | Document repository and handle lifetime, copy and NumPy behavior, and cross-context rejection. Keep embedded and installed-package behavior and type stubs in agreement. Use [matched Fresco workloads](../../examples/fresco_perf.rs) for sparse and shared graphs, preparation, evaluation, import, and solve. Require semantic parity, rollback, occurrence identity, and a measured benefit before changing storage, caching, or solvers. [Fresco acceptance design](Fresco%20Architecture%20Evolution%20Plan.md#verification-and-release-decision) · [Python smoke tests](../../truss/kaa/tests/test_smoke.py) |

## Stage 4. Give consumers independent build profiles

Define Cargo features for CPU-headless, GPU compute, desktop, SPIR-V artifacts, and Python. Headless means that a workflow runs without a desktop toolkit or window. Gate the root build script, workspace default members, exports, CLI branches, examples, and test registration together. Keep the root crate as the compatibility facade. Extract packages when an independent consumer or measured build improvement justifies it. [Root manifest](../../Cargo.toml) · [Shader build script](../../tools/build.rs) · [Public exports](../../src/lib.rs)

| Profile | Evidence to accept it |
| --- | --- |
| CPU headless | Run a shared CPU fixture from the command line. The selected dependency graph excludes Iced, WGPU, Cosmic Text, and `spirv-builder`. |
| GPU compute | Run the WGSL parity fixture on an available adapter and record dispatch and readback. The build excludes Iced and the Rust-GPU builder. |
| Desktop and SPIR-V | Run the workbench pilot, providers, and test registration with the default build. Build GPU shader artifacts in the explicit profile and check that the package graph is acyclic. |
| Python | Install a freshly built wheel in a clean environment and run smoke tests. Verify the embedded console separately with its linking mode. |

## Stage 5. Prove a headless host and extend validated workloads

### Local and remote host

Run Fresco inspection and a Rube waveform job through one CPU-headless host in process. The workbench, Python, and headless paths should agree on the input, job identity, stop state, and result provenance. After that check, define transport versioning, stale handles, cancellation acknowledgment, bounded event history, snapshot refresh, and result deduplication. Demonstrate a reconnect during a running Rube job and recovery of one waveform for that run.

### Reference model workloads

After the CPU-headless and compute gates, check heat diffusion with explicit field layout, boundary conditions, refinement behavior, and preservation of the last accepted state. Check a small affine neural-network layer with a fixed activation, hand-computed outputs, declared precision, and CPU/accelerator parity. Promote numerical contracts when both workloads and an existing consumer agree on layout, lifetime, precision, and error behavior.

### Domain extensions

- **Geometry.** In the workbench, open and cancel a large load while a previous scene remains inspectable. Use a benchmark scene to measure parse, upload, repaint, and cancellation. Prioritize import fidelity, bounded and progressive loading, recovery from device loss and allocation failure, rendering quality, and interaction using that evidence. Check sizing and DPI on supported desktop platforms after desktop, import, and GPU basics pass. [Geometry milestones](../geometry-viewer.md#remaining-milestones)
- **Guest runtimes.** Use the Renode reference trace, board profile, and firmware before adding the hypervisor. Sequence ELF and memory, deterministic instruction stepping, shared Crew MMIO, timer and IRQ handling, then snapshot and restore. Compare normalized traces and terminal state. Full Zephyr RTOS and vendor board integration and a public shared-memory transport need a supported consumer and executable fixture. [Zephyr design](../zephyr-vm-design.md#hypervisor-flavor) · [Firmware prerequisites](../../tools/zephyr-firmware/README.md)
- **Interchange and shaders.** Tie new electronic-design interchange formats beyond VCD to a named consumer and a compatibility fixture. Compare Rust graphics shaders with the renderer used today on a concrete workload. [Implementation boundaries](../architecture.md#6-implementation-status-and-further-reading)

## Verification for every completed work package

Review one successful workflow and one failure case together. Record the initiator, owner, allowed mutation or range, traversal, synchronization, and publication point. Use owning `jeeves_test!` regressions for the framework and run the matching desktop walkthrough for visible changes. Record manual and automated results with the revision, environment, and any checks still pending. For performance work, use repeated matched runs and report variation. Check the MSVC visualizer when changing a core data layout. [Engineering directives](../../agents/AGENTS.md#tests-and-verification)

Run focused checks first. For broad changes, run from the repository root with the pinned toolchain and cached dependencies.

```powershell
cargo build --offline
cargo check --all-targets --offline
cargo test --offline
cargo clippy --all-targets --offline -- -D warnings
cargo run --offline -- -t
git diff --check
```

Expect successful command exits, passing Rust and Cove summaries, and an empty diff check. Enable GPU verification with `TRELLIS_GPU_TEST=1` on a compatible adapter. Enable Renode verification with `TRELLIS_RUN_RENODE_TESTS=1` and the matching emulator and guest ELF. [Contributor walkthrough](../README.md#run-one-small-check) · [GPU fixtures](../../src/salvus/swarm/_tests.rs) · [Renode fixtures](../../src/nexome/zephyr/_test/mod.rs)
