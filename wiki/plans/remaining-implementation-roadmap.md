# Trellis workbench and simulation evolution roadmap

## Purpose

Imagine running the Dadda multiplier with inputs `3` and `5`. After the circuit settles, the output should read `15`. Select that sample in the waveform, then look at the same pins in the schematic. Close the tab and reopen the recording from **Output**. You should see the same inputs, trace, and circuit. Trellis should let users explain a simulated result from the input that caused it through the model, execution, and displayed evidence.

Trellis develops a human–AI coworking model for Rust people can read, reason about, and maintain. Humans define the outcome, constraints, and acceptance examples. AI implements the workflow using Trellis conventions. Reviewers follow the model owner, writable state, traversal, allocation, synchronization, and publication across the same path the user takes. This roadmap puts simulation first and carries forward the supporting workbench, storage, compute, and build plans. [Engineering directives](../../agents/AGENTS.md) · [Architecture walkthrough](../architecture.md)

## How a simulation reaches the workbench

```mermaid
flowchart LR
    A[Choose a model and inputs] --> B[Fascia identifies the target and action]
    B --> C[Domain validates an owned request and budget]
    C --> D[Heist worker advances the model]
    D --> E[Run owner accepts the completed observation]
    E --> F[Schematic, waveform, Properties, and Output]
```

Fascia owns commands, selection, panes, and presentation. Fenst adapts retained results for inspection and resolves circuit paths from the selected run. Rube owns signal and cycle semantics, Karst owns link and fabric cycles, Crew owns packet delivery and backpressure, and Zephyr owns guest lifecycle and execution budgets. The worker owns mutable execution state for the duration of the request. The workbench reads accepted snapshots or traces after handoff. [Fascia document store](../../src/parvis/fascia/document.rs) · [Heist bridge](../../src/parvis/fascia/heist_bridge.rs) · [Fenst circuit resource interfaces](../../src/parvis/fenst/xplr.rs)

Use the catalog URI to find a model, the run ID to find the retained result, the job ID to match a particular execution or recording, and a domain identifier to select a signal, link, or guest. A proposed recording carries the model identity and configuration, stimulus, requested budget, work performed, stop reason, and trace range or truncation. Keep cycles, guest instructions, simulated time, and elapsed wall time in their own units. Start with the records already used by each domain. Extract shared code when two working paths establish the same ownership and lifecycle contract.

Use `CpuOutputPartition` as the reference contract. It owns a disjoint writable range, preserves global indices when split, and joins scoped workers before returning. At a job or save boundary, identify the equivalent owner, data or range, handoff, and completion or rollback. Reuse a small interface when concrete consumers need the same guarantees. [Flock implementation](../../src/salvus/flock/kernel.rs)

## Starting point and delivery order

Reviewed on 2026-12-05 at `a191a9b`. Full Adder already supports owned-run schematic navigation, probing, and exact-run reopen. Dadda and Karst Explorer entries still use the URI-backed interactive schematic. Dadda has two recording routes. The standalone route publishes a waveform link keyed by job ID. The Examples Workspace attaches the waveform to its run and marks the Output job complete. Karst already exposes bounded cycle traces and link counters. Crew supports configured links, and Zephyr has library and Renode runtime implementations. The default build still couples the desktop, GPU compute, and shader toolchain. [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Examples Workspace](../../src/parvis/fascia/examples_workspace.rs) · [Dadda runner](../../src/parvis/fenst/rube_resource.rs) · [Karst trace](../../src/nexome/karst/fabric.rs) · [Crew hub](../../src/nexome/crew/hub.rs) · [Zephyr runtime](../../src/nexome/zephyr/runtime.rs) · [Cargo manifest](../../Cargo.toml)

| Stage | What the user can do | Framework outcome and dependency |
| --- | --- | --- |
| [1. Workbench pilot](#stage-1-complete-the-workbench-pilot) | Record Dadda and inspect the same sample in the waveform and schematic. Reopen the recording from Output. | Carry the Full Adder ownership and navigation pattern into one Dadda recording path. Verify stimulus, trace identity, and cancellation. |
| [2. Storage, files, and compute](#stage-2-verify-storage-file-and-compute-boundaries) | Reopen an editable sketch after a save and inspect what a calculation touched. | Flux and Fleck verify publication and rollback. Silo, Flock, and Swarm verify ranges and completion. Start boundary work independently and use the stage 1 shell conventions for its UI. |
| [3. Models across entry points](#stage-3-reuse-proven-model-contracts) | Step a circuit, follow a Karst memory request, and inspect a Crew/Zephyr guest exchange. | Use the tested Dadda recording contract and the relevant stage 2 storage checks. Add domain-specific step and trace records, then compare desktop and command-line results. |
| [4. Independent builds](#stage-4-give-consumers-independent-build-profiles) | Choose the desktop, CPU command line, GPU compute, or Python for the same supported workflow. | Separate dependencies and artifacts while retaining the verified workflows. Dependency audit can start in parallel with the pilot. |
| [5. Headless host and extensions](#stage-5-prove-a-headless-host-and-extend-validated-workloads) | Recover a running job after reconnecting and inspect richer geometry and guest results. | Prove an in-process host first. Start each extension after its workflow, contracts, and build profile pass. |

## Stage 1. Complete the workbench pilot

### Simplify Examples and workbench chrome

**Full Adder pilot.** The current workbench can reopen a retained circuit at the same schematic level. The automated pilot supplies two different circuit results at one catalog URI to check that refresh, theme changes, and navigation read the retained circuit. Use that fixture as the regression baseline for Dadda and Karst. [Pilot walkthrough](../modules/fascia.md#inspect-a-full-adder-run) · [Examples acceptance cases](fascia-examples-workspace.md#acceptance-evidence)

**Shell behavior.** Quick Open searches resources and the Command Palette lists commands. Reuse registry availability across menus, toolbars, context actions, and shortcuts. Keep one visible suite filter and restore it on Back. Resolve aliases and reveal actions to the same resource identity. Keep pane visibility, splitter sizes, and theme in one validated preferences record and use one Settings editor to persist it. The pilot restores focus to the gallery search on return. Extend focus restoration to other popups and inspectors. Move lifecycle decisions from app dispatch into the relevant workflow when the scope is clear. [Command registry](../../src/parvis/fascia/command.rs) · [Launcher](../../src/parvis/fascia/popups.rs) · [Pane layout](../../src/parvis/fascia/shell.rs) · [Settings provider](../../src/parvis/fenst/settings.rs)

**Acceptance.** Walk from Explorer through Run, schematic or result tree, Output, and Back with the keyboard. Count one execution for each Run and zero for browse, renderer switches, and reopen. Check a later failed run, duplicate and late completions, a provider read failure and retry, bounded previews, and fallback to the returned tree. Verify that Run, Stop, and result navigation remain reachable at 1280 × 800 and 900 × 600 logical pixels in light and dark themes. The live focus and narrow-window checks are open. Check preference restoration across restart and cover Crew route inspection, Fresco plots, Fleck geometry, and a Fenst sketch or bounded leaf in the compatibility pass. [Fascia tests](../../src/parvis/fascia/_tests.rs)

Prioritize focus, discoverability, and all current circuit interactions. Take up tree filtering and icons, Welcome actions, plot pan and zoom and secondary bindings, or a read-only sketch canvas when a tested workflow needs them. The sketch view needs a typed handoff that includes geometry and layers. Measure first layout and retained-result costs with Dadda and Karst before changing layout placement or retention. [Original renderer and layout design](fascia-examples-workspace.md#renderer-contracts)

### Record and inspect Dadda

1. **Use one recording path.** Route the standalone Dadda command and the Examples Workspace action through the same Heist job and result handling. Keep existing waveform links resolving to their original job. Start with the existing four input pairs and per-pair settling limit. Let Rube's request preparation identify the exact circuit and input list, and hand the worker its execution state. The completed recording carries the run ID and recording job ID together. Enable the Dadda Explorer detail route after the interactive schematic and recording paths pass. [Dadda fixture](../../src/parvis/fenst/rube_resource.rs) · [Job and run completion](../../src/parvis/fascia/app.rs)
2. **Show the recording.** Publish one validated waveform result from the job. The schematic, waveform, Properties, and Output read from it. Start with a map from ports on the retained circuit to scoped signal IDs in the trace. Preserve aliases and four-state values, including unknown and high impedance. Cursor movement should look up a value in the accepted trace. Reopen through Output or Quick Open without a second simulation. Measure preparation, simulation, trace parsing, and first paint separately before changing worker placement or retention. [Schematic probe](../../src/parvis/fascia/cask_view.rs) · [Rube waveform model](../../src/nexome/rube/vcd_model.rs)
3. **Prove the handoff and failure behavior.** At settled samples, the default pairs should produce `0`, `15`, `63`, and `225`. Compare a second input sequence and check that each link, cursor, and probe uses its own trace. Reject invalid input, check the settling limit, and cancel both queued and running work. Show the accepted terminal state for the requesting job. Late or duplicate completions leave the current view and previous successful recording usable. Close and reopen the tab, then repeat the selection path with the keyboard. [Fascia waveform and provenance tests](../../src/parvis/fascia/_tests.rs) · [Rube waveform walkthrough](../modules/rube.md#read-a-waveform-from-left-to-right)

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

### Step and inspect a Rube circuit

After the Dadda recording path is stable, let the user step a small circuit through a known stimulus sequence. Show the current cycle, selected signals, and reason execution stopped. Keep `SimEngine` and its mutable signal state with one execution owner. Each step or bounded run has a checked input and a completion boundary. Publish the resulting observation with its cycle and scope. Treat a completed step, an exhausted budget, a cancellation, and a simulator fault as distinct outcomes. Reset starts a new execution state while prior recordings remain inspectable. Use the existing serial and parallel fixtures to check that the same inputs produce the same observable values before extending interactive execution. [Rube engine](../../src/nexome/rube/engine.rs) · [Rube fixtures](../../src/nexome/rube/_tests.rs)

### Trace a Karst memory request

Open the Karst system, post the fixture's write of `0x1234_5678` at address zero, and advance 30 cycles. Use the schematic to select a die and port. Show the corresponding valid and ready signals, stalls, accepted transfers, and destination bytes `78 56 34 12`. Use `KarstCycleTrace` and the existing link and queue counters. Tie the trace selection to the retained fabric by die, port, direction, and cycle. A successful write is verified at memory. Use a read and an invalid address to verify the reply and fault views. [Karst walkthrough](../modules/karst.md#1-trace-a-write-from-the-host-to-memory) · [Fabric trace and counters](../../src/nexome/karst/fabric.rs)

Verify that a trace capacity limit shows which cycles were captured and whether recording overflowed. Show the execution stop reason separately. Compare sequential and worker-batched traces using `CycleTraceMechanicsAndWorkerInvariance` and exercise the lossless saturation fixture. Measure layout cost and check retained schematic controls before switching the Explorer entry to this workflow. [Karst fixtures](../../src/nexome/karst/_tests.rs) · [Circuit explorer adapter](../../src/nexome/karst/circuit_xplr.rs)

### Follow a Crew and Zephyr exchange

Begin with the library-backed guest exchange. Let the workbench show the configured nodes and route, the packet at the receiver, and whether backpressure delayed delivery. Crew owns its queue state and delivery outcomes. Zephyr owns guest start, reset, stop, and the requested instruction or simulated-time budget. For co-simulation, show the observed guest progress, Rube cycles, device access, and interrupts with their original units and order. Verify deterministic routing and guest ordering, full-queue behavior, and that a reset clears the intended state. [Crew routing and backpressure tests](../../src/nexome/crew/_tests.rs) · [Zephyr test scenarios](../../src/nexome/zephyr/_test/mod.rs) · [Co-simulation harness](../../src/nexome/zephyr/cosim.rs)

Use the matching board profile and firmware to capture an opt-in Renode boot, exchange, and reset trace. Record runtime, board and firmware identity, configuration, and observed terminal state. Compare normalized device events and packet results with the expected scenario. Include missing firmware, unsupported configuration, device access or interrupt ordering failures, and a disconnected emulator. Keep runtime-specific diagnostics visible in Output. Use the Renode recording as the executable reference for the later guest runtime extension. [Zephyr runtime design](../zephyr-vm-design.md) · [Firmware setup](../../tools/zephyr-firmware/README.md)

### Compare entry points and reuse proven contracts

Use the Dadda and Karst fixtures to compare what the desktop and command-line paths say about inputs, work, output, and stop state. Use the Rube Python binding as the first scripting comparison after agreeing on the run result. A script and a workbench view should be able to identify the same scenario, signal values, and failure. Keep domain-specific engines and step types behind those entry points. Extract shared validation, cancellation, or publication code when two consumers agree on behavior for success, retry, and failure. [Rube Python binding](../../src/parvis/python/circuit.rs) · [Rube waveform tests](../../src/nexome/rube/_tests.rs)

| Workflow and visible result | Framework change and acceptance |
| --- | --- |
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

Run a Rube waveform job through one CPU-headless host in process. Use Fresco inspection as a second consumer of the resulting host contracts. Compare stimulus, trace observations, stop state, and provenance with the desktop and Python fixtures. Keep run and job identifiers scoped to the host that issued them. After that check, define transport versioning, stale handles, cancellation acknowledgment, bounded event history, snapshot refresh, and result deduplication. Demonstrate a reconnect during a running Rube job, recovery of exactly one waveform for that run, and rejection of a link from an expired host session.

### Reference model workloads

After the CPU-headless and compute gates, check heat diffusion with explicit field layout, boundary conditions, refinement behavior, and preservation of the last accepted state. Check a small affine neural-network layer with a fixed activation, hand-computed outputs, declared precision, and CPU/accelerator parity. Promote numerical contracts when both workloads and an existing consumer agree on layout, lifetime, precision, and error behavior.

### Domain extensions

- **Geometry.** In the workbench, open and cancel a large load while a previous scene remains inspectable. Use a benchmark scene to measure parse, upload, repaint, and cancellation. Prioritize import fidelity, bounded and progressive loading, recovery from device loss and allocation failure, rendering quality, and interaction using that evidence. Check sizing and DPI on supported desktop platforms after desktop, import, and GPU basics pass. [Geometry milestones](../geometry-viewer.md#remaining-milestones)
- **Guest runtimes.** Use the Renode reference trace, board profile, and firmware before adding the hypervisor. Sequence ELF and memory, deterministic instruction stepping, shared Crew MMIO, timer and IRQ handling, then snapshot and restore. Compare normalized traces and terminal state. Full Zephyr RTOS and vendor board integration and a public shared-memory transport need a supported consumer and executable fixture. [Zephyr design](../zephyr-vm-design.md#hypervisor-flavor) · [Firmware prerequisites](../../tools/zephyr-firmware/README.md)
- **Interchange and shaders.** Tie new electronic-design interchange formats beyond VCD to a named consumer and a compatibility fixture. Compare Rust graphics shaders with the renderer used today on a concrete workload. [Implementation boundaries](../architecture.md#6-implementation-status-and-further-reading)

## Verification for every completed work package

Review one successful workflow and one failure case together. Record the initiator, owner, allowed mutation or range, traversal, synchronization, and publication point. Use owning `jeeves_test!` regressions for the framework and run the matching desktop walkthrough for visible changes. Record manual and automated results with the revision, environment, and any checks still pending. For performance work, use repeated matched runs and report variation. Check the MSVC visualizer when changing a core data layout. [Engineering directives](../../agents/AGENTS.md#tests-and-verification)

For simulation changes, compare the deterministic observations in the framework fixture with the ones shown by the workbench. Record the input sequence, selected channel, expected value or event, units, and run or job identity. Keep simulation correctness, trace completeness, and workbench interaction checks separately visible in that review. [Fascia fixtures](../../src/parvis/fascia/_tests.rs) · [Karst fixtures](../../src/nexome/karst/_tests.rs) · [Zephyr fixtures](../../src/nexome/zephyr/_test/mod.rs)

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
