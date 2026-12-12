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

Reviewed on 2026-12-12. Full Adder and Dadda open retained schematics from their example runs. The Dadda workspace action and standalone command share a worker and publish links keyed by recording job ID. Karst opens the URI-backed interactive schematic and exposes bounded cycle traces and link counters. Crew supports configured links, and Zephyr has library and Renode runtime implementations. The default build couples the desktop, GPU compute, and shader toolchain. [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Examples Workspace](../../src/parvis/fascia/examples_workspace.rs) · [Dadda runner](../../src/parvis/fenst/rube_resource.rs) · [Karst trace](../../src/nexome/karst/fabric.rs) · [Crew hub](../../src/nexome/crew/hub.rs) · [Zephyr runtime](../../src/nexome/zephyr/runtime.rs) · [Cargo manifest](../../Cargo.toml)

| Stage | What the user can do | Framework outcome and dependency |
| --- | --- | --- |
| [1. Workbench pilot](#stage-1-complete-the-workbench-pilot) | Record Dadda and inspect the same sample in the waveform and schematic. Reopen the recording from Output. | Carry the Full Adder ownership and navigation pattern into one Dadda recording path. Verify stimulus, trace identity, and cancellation. |
| [2. Storage, files, and compute](#stage-2-verify-storage-file-and-compute-boundaries) | Reopen an editable sketch after a save and inspect what a calculation touched. | Flux and Fleck verify publication and rollback. Silo, Flock, and Swarm verify ranges and completion. Start boundary work independently and use the stage 1 shell conventions for its UI. |
| [3. Models across entry points](#stage-3-reuse-proven-model-contracts) | Step a circuit, follow a Karst memory request, and inspect a Crew/Zephyr guest exchange. | Use the tested Dadda recording contract and the relevant stage 2 storage checks. Add domain-specific step and trace records, then compare desktop and command-line results. |
| [4. Independent builds](#stage-4-give-consumers-independent-build-profiles) | Choose the desktop, CPU command line, GPU compute, or Python for the same supported workflow. | Separate dependencies and artifacts while retaining the verified workflows. Dependency audit can start in parallel with the pilot. |
| [5. Headless host and extensions](#stage-5-prove-a-headless-host-and-extend-validated-workloads) | Recover a running job after reconnecting and inspect richer geometry and guest results. | Prove an in-process host first. Start each extension after its workflow, contracts, and build profile pass. |

### Implementation review

The December 12 review followed the public exports, build profiles, registered examples, and the ownership and completion paths referenced by the subsystem plans.

| Area | Evidence in the implementation | Open acceptance check |
| --- | --- | --- |
| Fascia, Fenst, and Python entry points | The desktop catalog retains example results. Full Adder, Dadda, and VectorAdd reopen from exact Output links. The Python circuit interface has its own execution path. | Compare a bounded Rube scenario through desktop, CLI, and Python, then exercise keyboard focus and first paint in the desktop app. [Fascia tests](../../src/parvis/fascia/_tests.rs) · [Python circuit binding](../../src/parvis/python/circuit.rs) |
| Storage and job execution | Sketch saves publish a captured history state through Heist and Flux. Silo views and Flock partitions make the writable extent explicit. | Trace the remaining raw borrows and erased callbacks to their owners. Extend file fault checks to callers using the fallible buffered read operations. [Silo views](../../src/pedestel/silo/arr.rs) · [Heist callbacks](../../src/salvus/heist/choretree.rs) · [Flux tests](../../src/pedestel/flux/_tests.rs) |
| Compute, numerical models, and geometry | VectorAdd exposes its checked CPU ranges. Fresco has prepared math requests, Fleck supplies editable sketch storage and background geometry jobs, and Labyrinth has CPU checkpoint replay and an opt-in CUDA vocabulary projection. | Measure Fresco snapshot and edit costs, characterize larger geometry loads, and validate more device-resident decoder operations before extending training. [Fresco plan](Fresco%20Architecture%20Evolution%20Plan.md) · [Geometry milestones](../geometry-viewer.md#remaining-milestones) · [Labyrinth plan](labyrinth-implementation-plan.md) |
| Circuits, fabric, and guest runtime | Rube provides cycle execution, Karst has bounded trace records, and Crew and Zephyr have routing and guest fixtures. | Publish bounded Rube observations through the workbench, then connect Karst traces and capture the opt-in Renode exchange and reset. [Rube engine](../../src/nexome/rube/engine.rs) · [Karst fixtures](../../src/nexome/karst/_tests.rs) · [Zephyr fixtures](../../src/nexome/zephyr/_test/mod.rs) |
| Packaging | The current manifest couples the desktop, GPU libraries, and Rust-GPU build. Python bindings have their own optional linking mode. | Verify dependency exclusion and workflow parity as each profile separates. Use one in-process host before adding a remote transport. [Manifest](../../Cargo.toml) · [Build script](../../tools/build.rs) |

## Stage 1. Complete the workbench pilot

### Simplify Examples and workbench chrome

**Full Adder pilot.** The current workbench can reopen a retained circuit at the same schematic level. The automated pilot supplies two different circuit results at one catalog URI to check that refresh, theme changes, and navigation read the retained circuit. Use that fixture as the regression baseline for Dadda and Karst. [Pilot walkthrough](../modules/fascia.md#inspect-a-full-adder-run) · [Examples acceptance cases](fascia-examples-workspace.md#acceptance-evidence)

**Shell behavior.** Quick Open searches resources and the Command Palette lists commands. Reuse registry availability across menus, toolbars, context actions, and shortcuts. Keep one visible suite filter and restore it on Back. Resolve aliases and reveal actions to the same resource identity. Keep pane visibility, splitter sizes, and theme in one validated preferences record and use one Settings editor to persist it. The pilot restores focus to the gallery search on return. Extend focus restoration to other popups and inspectors. Move lifecycle decisions from app dispatch into the relevant workflow when the scope is clear. [Command registry](../../src/parvis/fascia/command.rs) · [Launcher](../../src/parvis/fascia/popups.rs) · [Pane layout](../../src/parvis/fascia/shell.rs) · [Settings provider](../../src/parvis/fenst/settings.rs)

**Acceptance.** Walk from Explorer through Run, schematic or result tree, Output, and Back with the keyboard. Count one execution for each Run and zero for browse, renderer switches, and reopen. Check a later failed run, duplicate and late completions, a provider read failure and retry, bounded previews, and fallback to the returned tree. Verify that Run, Stop, and result navigation remain reachable at 1280 × 800 and 900 × 600 logical pixels in light and dark themes. The live focus and narrow-window checks are open. Check preference restoration across restart and cover Crew route inspection, Fresco plots, Fleck geometry, and a Fenst sketch or bounded leaf in the compatibility pass. [Fascia tests](../../src/parvis/fascia/_tests.rs)

Prioritize focus, discoverability, and all current circuit interactions. Take up tree filtering and icons, Welcome actions, plot pan and zoom and secondary bindings, or a read-only sketch canvas when a tested workflow needs them. The sketch view needs a typed handoff that includes geometry and layers. Measure first layout and retained-result costs with Dadda and Karst before changing layout placement or retention. [Original renderer and layout design](fascia-examples-workspace.md#renderer-contracts)

### Record and inspect Dadda

The worker captures the input pairs, runs the same circuit used by the example schematic, and records the simulator cycle and product for each settled pair. It parses the waveform before returning the result. The Output job keeps the recording and, for workspace requests, the ID of the run that asked for it. Output and Quick Open reopen that recording directly. [Dadda fixture](../../src/parvis/fenst/rube_resource.rs) · [Job and run completion](../../src/parvis/fascia/app.rs) · [Dadda walkthrough](../modules/fascia.md#record-a-dadda-multiplication)

The four default pairs produce `0`, `15`, `63`, and `225`. Selecting a sample moves the active waveform cursor to its settled cycle. The schematic Properties panel reads the selected pin or net at that cursor using the full signal scope. The tests compare every input and output bit at each sample, exercise nested aliases, run alternate inputs, check the settling limit, and verify cancellation and exact recording reopen. [Fascia workflow tests](../../src/parvis/fascia/_tests.rs) · [Fenst recording tests](../../src/parvis/fenst/_tests.rs) · [Rube waveform model](../../src/nexome/rube/vcd_model.rs)

Before changing worker placement or retention again, measure input capture, simulation, trace parsing, and first paint separately. Exercise the sample controls and schematic navigation with the keyboard in the desktop app. Use this recording handoff as the reference when introducing bounded circuit steps. [Rube stepping](#step-and-inspect-a-rube-circuit)

### Connect prepared Math View services to Fascia

Use Math View as the reference for the job controls. For `x * x + 1`, submit with `x = 2`, change it to `3`, and submit again. The view should show `10` even if the first job finishes last. Evaluate, plot, Stop, and close should all follow the same command and focus rules, with diagnostics attached to the correct request. Preserve the existing completion, cancellation, supersession, and input invalidation cases. Compare the Math and Sketch worker handoffs before sharing their completion logic. [Math View walkthrough](../modules/fresco.md#evaluate-a-formula-in-the-workbench) · [Math View source](../../src/parvis/fascia/math_view.rs) · [Sketch jobs](../../src/parvis/fascia/sketch_job.rs)

The direct 2D and 3D plot links submit their requests to Heist. Both use the registered `Fresco::FunctionPlotting2dAnd3d` document. The worker builds the document and samples it. A plot command from a Math View passes its own document copy to the same worker path, and the UI publishes the result only if the job is current for its origin. The tests cover completion, Stop, supersession, tab closure, and input invalidation. Document validation rejects opaque extensions before snapshot preparation. [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Fascia tests](../../src/parvis/fascia/_tests.rs) · [Snapshot validation](../../src/parvis/fenst/fresco_document.rs)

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

**Workflow.** Draw a circle, start a save, and change its radius before the save completes. Output reports the saved revision. The newer edit stays in the workbench. **Save and close** waits for the write and keeps the sketch open if saving fails or if a newer edit still needs a decision. [Sketch save walkthrough](../README.md#put-something-on-screen)

**Framework and check.** Fascia tracks each pending save by job and destination, Fleck captures the revision and undo state, and Flux publishes the completed file. The workbench tests exercise successful replacement, undo while a save is pending, overwrite confirmation, and failed replacement. Keep binary and text round trips as the compatibility check. Continue short-read and invalid-input coverage as callers adopt `BuffStream::ReadAt` and `ReadBytesAt`. Tie future minor-version headers to a concrete producer or reader. [Save workflow tests](../../src/parvis/fascia/_tests.rs) · [Flux file contract](../formats/flux-file-format.md) · [Buffered read tests](../../src/pedestel/flux/_tests.rs)

### Make writable views originate at the owner

Follow the sketch and compute paths to their storage. Keep `Arr` read-only and use owner-derived `MutArr` for writable ranges. The previous migration removed the two shared-view write accessors and made slicing and typed casts start from exclusively borrowed storage. Document and review remaining raw boundaries starting with Silo storage, Rube's exclusive atomic bank borrow, and Heist's erased callbacks. For each, record lifetime, initialized extent, and the access guarantee. Keep direct `bytemuck` use for typed byte reinterpretation and preserve backend-specific ownership. Check partition disjointness, global indices, and the untouched output tail. [Silo views](../../src/pedestel/silo/arr.rs) · [Rube trigger access](../../src/nexome/rube/eval.rs) · [Heist callbacks](../../src/salvus/heist/choretree.rs) · [Data abstraction review](../data-abstraction-review.md)

### Expose the Swarm review record

Run `SwarmVectorAddExample` in the workbench. **Compute review** shows the backend, active range, read and write permissions, and the output observed after the CPU workers joined. The result and checked operation record are owned by the same retained run. Output reopens that run. The companion Cove fixture checks that overlapping bindings are rejected and that the untouched output slots retain their guard values. Repeat GPU parity when the independent compute profile is available. [VectorAdd walkthrough](../modules/swarm.md#inspect-a-vectoradd-run) · [Operation descriptors](../../src/salvus/swarm/ops.rs) · [Review design](../trellis-ai-generated-rust-review.md#pilot-a-checked-contract-for-vectoradd)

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

Labyrinth already has an affine reference workload with CPU, WGPU, and CUDA parity, plus a Rube controller co-simulation, a trainable CPU decoder, and Flux checkpoint replay. These fixtures run through the current bundled build. Rerun the relevant cases when accepting the independent CPU-headless and GPU-compute profiles. Labyrinth also loads either Flux record into a CPU generation session and reuses a causal key/value cache. The first decoder device slice uses the prepared Swarm, Heist, and Rube path for CUDA vocabulary projection. Device-resident decoder layers and training are the next stages. Use the planned heat-diffusion workload to check field layout, boundary conditions, refinement, and preservation of the last accepted state after a failed step. Promote numerical contracts when these workloads and an existing consumer agree on layout, lifetime, precision, and error behavior. [Labyrinth implementation plan](labyrinth-implementation-plan.md#delivery-and-acceptance)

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
