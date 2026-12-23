# Trellis workbench and simulation evolution roadmap

## Purpose

Trellis develops a human–AI coworking model for building Rust software people can read, reason about, and maintain across mathematics, geometry, compute, and simulation. Reviewers should always be able to trace where data lives, who may mutate which range, how work traverses it, where synchronization happens, and when a result becomes visible. `CpuOutputPartition` ([`flock/kernel.rs`](../../src/skene/flock/kernel.rs)) is the canonical boundary pattern. [Engineering directives](../../agents/AGENTS.md) · [Architecture walkthrough](../architecture.md)

## Starting point and delivery order

**Merged baseline updated on 2026-12-23 (`8d3fb45` + Phase 8).** Build profiles (`cpu-core`, `gpu-wgpu`, `spirv-drove`, `desktop`, `python`, `tests`, `examples`), monolith splits (`gpu_decoder`, `fascia/app`, `labyrinth/decoder`, `flux/file`, `examples_workspace`, `sketch_view`, `cask_view`, `exprrepos`, `sketch_tool`), `xeom` analytic CAD diagnosis, theme-aware `SignalColorFor`, `WorkbenchSettings` Flux persistence + Settings tab UI, waveform filter/pin/shortcuts, `OperationReviewRecord::RenderMemoryMapMermaid`, `zero_alloc_gate`, `python_stub_parity`, `safety_comments_gate`, `HeadlessHost`, `HypervisorRuntime`, and `HingeLink::ApplyContactImpulse` are complete and verified.

### Completed foundations

| Area | Delivered state | Reference |
| --- | --- | --- |
| **Unified simulation (M-Sim 0–4)** | Rube drives one work slot or a two-slot pipeline. Karst memory reads, Labyrinth decoder steps, Fleck geometry updates and Zephyr guest reads use the shared command lifecycle. | [Runnable walkthrough](../unified-simulation.md) · [Cycle kernel](../../src/atrium/rube/cycle.rs) |
| **Labyrinth affine & decoder (M1–M5+)** | CPU (`CpuOutputPartition` scoped workers), WGPU, and CUDA affine + device-resident decoder training (`decoder_kernels.cu` / `.wgsl`) with `Sgd`/`Adam` optimizers, packed-document attention masking, KV-cache & `4 B/tok` `KvArgmaxLogits` generation, Flux `F64` checkpoints, Karst 2-layer CPU/CUDA/WGPU co-simulation, synthesizable `rube::mac::FixedPointMacTile`, Fascia single-run inspection, Python bindings (`parvis::python::labyrinth`), and `--release` benchmarks (`labyrinth_perf.rs`) pass parity and replay checks. | [Labyrinth specification](../modules/labyrinth.md) |
| **Fresco packages 0–5 (first pass)** | Per-pass DAG memoization, opt-in derivative interning, compact `Inspect` read views, optional evaluator diagnostics, and generation-tagged owned Math View / 2D & 3D plot jobs via Heist. | [Fresco module & packages](../modules/fresco.md#evaluation-and-storage-packages-05) |
| **Flux, Silo & Fleck boundaries** | `Arr::GetMut` / `MutView` removed so writable views originate from `MutArr`; `BuffStream::ReadAt` / `ReadBytesAt` distinguish short reads at EOF from I/O errors; `SketchSavePoint` preserves dirty-state tracking across async saves. | [Flux implementation](../../src/pedestel/flux/instream.rs) · [Silo views](../../src/pedestel/silo/arr.rs) |
| **Fascia workbench & Swarm core** | Explorer tree tabs (`Explorer`, `Examples`, `Settings`), Heist UI bridge (`examples.rs`, `examples_workspace.rs`), Dadda recording (`RecordDadda` / `DaddaRecording`), Math View cancellation, `SketchXplr` viewer integration, and Swarm `VectorAdd` / `Collatz` validation (`ExampleOperationReview`) work. | [Fascia dispatch](../../src/parvis/fascia/app/update.rs) · [Swarm descriptors](../../src/skene/swarm/ops.rs) |

### Unified simulation acceptance

| Acceptance case | Passing result | Cove test |
| --- | --- | --- |
| Reset after a memory handoff and again during decoding | The decoder keeps its published prefix. Rewinding the reader and replaying produces the same tokens and CPU scores as a serial run. | `Labyrinth::PipelineKarstDecoderOverlapAndBackpressure` |
| Upstream fails while downstream is busy | Taking the diagnostic still allows rejection on the next edge. The failed result never reaches the downstream slot. | `Labyrinth::PipelineFailureWhileDownstreamStalled` |
| A companion faults during GPU training or inference | The faulted runner stops. A fresh training runner can publish on the same healthy session. Inference can retry with a different token at the same position. | `Labyrinth::GpuDecoderCycleRunnerAndCancellation` |

Run a named case with `cargo run --offline -- -t` followed by its Cove test name from the repository root. For the device case, enable the backend you intend to check. In PowerShell, set `$env:TRELLIS_GPU_TEST='1'` for WGPU or `$env:TRELLIS_CUDA_TEST='1'` for CUDA before running it. [Test implementation](../../src/atrium/labyrinth/_tests.rs) · [GPU setup](../modules/labyrinth.md)

### Remaining delivery stages

| Stage | What the user can do | Framework outcome and dependency |
| --- | --- | --- |
| [1. Complete the workbench pilot](#stage-1-complete-the-workbench-pilot) | Finish desktop polish, Dadda waveform/schematic inspection, interactive plot ergonomics, keyboard accessibility, and zero-rerun Output links across all registered suites. | Start on current desktop build; verify one execution per Run, zero runs on browse/reopen, and clean theme/keyboard navigation. |
| [2. Verify storage, file, and compute boundaries](#stage-2-verify-storage-file-and-compute-boundaries) | Finish raw-view boundary documentation, atomic file replacement & parse validation in Flux, and GPU-only Swarm parity build verification. | Independent of Stage 1. |
| [3. Reuse proven model contracts](#stage-3-reuse-proven-model-contracts) | Measure release-profile Fresco optimization decisions, compare transactional staging across Fresco/Flux/Fleck, and verify Python boundary parity. | Uses Stage 1 & 2 evidence; requires matched `--release` measurements before adopting storage changes. |
| [4. Give consumers independent build profiles](#stage-4-give-consumers-independent-build-profiles) | Decouple CPU-headless, GPU-compute, desktop, SPIR-V artifact, and Python profiles via Cargo features without breaking the `trellis` facade. | Independent build audit across `Cargo.toml` and `tools/build.rs`. |
| [5. Prove a headless host and extend workloads](#stage-5-prove-a-headless-host-and-extend-validated-workloads) | Run Fresco/Rube jobs through an in-process CPU-headless host first, then add versioned remote transport, Fleck contacts, and Zephyr hypervisor work. | Depends on Stage 3 contracts & Stage 4 CPU profile. |

---

## Stage 1. Complete the workbench pilot

### Simplify Examples and workbench chrome

**Full Adder pilot.** The current workbench can reopen a retained circuit at the same schematic level. The automated pilot supplies two different circuit results at one catalog URI to check that refresh, theme changes, and navigation read the retained circuit. Use that fixture as the regression baseline for Dadda and Karst. [Pilot walkthrough](../modules/fascia.md#inspect-a-full-adder-run) · [Fascia module](../modules/fascia.md)

**Shell behavior.** Quick Open searches resources and the Command Palette lists commands. Reuse registry availability across menus, toolbars, context actions, and shortcuts. Keep one visible suite filter and restore it on Back. Resolve aliases and reveal actions to the same resource identity. Keep pane visibility, splitter sizes, and theme in one validated preferences record and use one Settings editor to persist it. The pilot restores focus to the gallery search on return. Extend focus restoration to other popups and inspectors. Move lifecycle decisions from app dispatch into the relevant workflow when the scope is clear. [Command registry](../../src/parvis/fascia/command.rs) · [Launcher](../../src/parvis/fascia/popups.rs) · [Pane layout](../../src/parvis/fascia/shell.rs) · [Settings provider](../../src/parvis/fenst/settings.rs)

**Acceptance.** Walk from Explorer through Run, schematic or result tree, Output, and Back with the keyboard. Count one execution for each Run and zero for browse, renderer switches, and reopen. Check a later failed run, duplicate and late completions, a provider read failure and retry, bounded previews, and fallback to the returned tree. Verify that Run, Stop, and result navigation remain reachable at 1280 × 800 and 900 × 600 logical pixels in light and dark themes. The live focus and narrow-window checks are open. Check preference restoration across restart and cover Crew route inspection, Fresco plots, Fleck geometry, and a Fenst sketch or bounded leaf in the compatibility pass. [Fascia tests](../../src/parvis/fascia/_tests.rs)

Prioritize focus, discoverability, and all current circuit interactions. Take up tree filtering and icons, Welcome actions, plot pan and zoom and secondary bindings, or a read-only sketch canvas when a tested workflow needs them. The sketch view needs a typed handoff that includes geometry and layers. Measure first layout and retained-result costs with Dadda and Karst before changing layout placement or retention. [Fascia module](../modules/fascia.md)

### Record and inspect Dadda

The worker captures the input pairs, runs the same circuit used by the example schematic, and records the simulator cycle and product for each settled pair. It parses the waveform before returning the result. The Output job keeps the recording and, for workspace requests, the ID of the run that asked for it. Output and Quick Open reopen that recording directly. [Dadda fixture](../../src/parvis/fenst/rube_resource.rs) · [Job and run completion](../../src/parvis/fascia/app/math_examples.rs) · [Dadda walkthrough](../modules/fascia.md#record-a-dadda-multiplication)

The four default pairs produce `0`, `15`, `63`, and `225`. Selecting a sample moves the active waveform cursor to its settled cycle. The schematic Properties panel reads the selected pin or net at that cursor using the full signal scope. The tests compare every input and output bit at each sample, exercise nested aliases, run alternate inputs, check the settling limit, and verify cancellation and exact recording reopen. [Fascia workflow tests](../../src/parvis/fascia/_tests.rs) · [Fenst recording tests](../../src/parvis/fenst/_tests.rs) · [Rube waveform model](../../src/atrium/rube/vcd_model.rs)

Before changing worker placement or retention again, measure input capture, simulation, trace parsing, and first paint separately. Exercise the sample controls and schematic navigation with the keyboard in the desktop app. Use this recording handoff as the reference when introducing bounded circuit steps. [Rube stepping](../modules/rube.md#46-co-simulation-stepping-simenginestepcycle)

### Connect prepared Math View services to Fascia

Math View evaluation and direct 2D/3D plot opens (`Fresco::FunctionPlotting2dAnd3d`) submit owned snapshots to Heist and filter completions by document ID, revision, and request generation ([`fresco_document.rs`](../../src/parvis/fenst/fresco_document.rs), [`math_view.rs`](../../src/parvis/fascia/math_view.rs)). Baseline 2026-12-05 median Windows release timings (`fresco_perf.rs`, 11 runs, µs): `Evaluate 1 root` (`6.0` UI / `17.6` handoff / `3.0` eval), `2D Plot` (`6.2` UI / `14.2` handoff / `90.1` sample), `3D Surface` (`7.8` UI / `20.8` handoff / `867.5` sample).

**Remaining**: Review keybindings, the **Actions** menu, pane focus, narrow layouts, and all 5 themes in the desktop app to close the pilot.

### Simplify Examples and workbench chrome

The live catalog derives from `XplrExample::Registered()` (1:1 visibility, excluding legacy `FRESCO_EXAMPLE_URI`), runs via `HeistUiRuntime::Submit` with `CancellationToken` support, and inspects `CircuitXplr`, `BuildFrescoDocument` (`MathView | 2D Plot | 3D Surface | Result tree`), `DaddaMult4x4` traces, and `SketchXplr` trees ([`examples_workspace.rs`](../../src/parvis/fascia/examples_workspace.rs), [`heist_bridge.rs`](../../src/parvis/fascia/heist_bridge.rs)).

**Stage 1 progress & remaining checklist**:
- **Zero-rerun inspection & circuit probing**: Measure Dadda and Karst layout/retention costs; ensure every Output link restores owned run results without re-execution and that Rube/Karst detail rows support probing and drill-down from the owned run.
- **Unified navigation & state**: Use one availability check across Quick Open (`Ctrl+P`), Command Palette (`Ctrl+Shift+P`), menus, toolbars, context menus, and shortcuts; persist pane sizes/visibility across restart; unify `Settings` persistence and file-identity path aliases; share Math and Sketch completion checks where lifecycle guarantees match.
- **Workbench UI enhancements**:
  1. **Done** (`e9ed304` follow-up): Replaced Explorer/Cask2d view Unicode glyphs with vector `ViewIcon(...)`, added inline `Filter tree…` across `Filesystem`, `Examples`, and `Settings` in [`explorer.rs`](../../src/parvis/fascia/explorer.rs), wired live `Cask2d` module pin and net-connection counts into [`properties.rs`](../../src/parvis/fascia/properties.rs), added wheel zoom, left-drag pan, and Y-range inputs (`SetYMin`/`SetYMax`) to [`plot2d.rs`](../../src/parvis/fascia/plot2d.rs), added Welcome quick-launch cards (`New Sketch`, `New Math View`, `Browse Examples`, `Open Explorer`) and Escape inspector/modal focus restoration in the [view](../../src/parvis/fascia/app/view.rs) and [event handler](../../src/parvis/fascia/app/update.rs), and gated `PopupAction::MoveSelection` on open modals (`Fascia::ExplorerFilterPlot2dZoomPanAndCaskPortInspection`).
  2. **Remaining**: Consider a read-only sketch canvas once typed primitive/layer handoff is verified end-to-end.
- **Desktop acceptance checks**: Verify interactively with keyboard across all 5 themes (sidebar open/closed): exact catalog set equality, run count = `1` across tab/view switching and Output links, readable failure/retry beside prior pass, stale/duplicate completion rejection, and Dadda trace cancellation isolation ([`fascia/_tests.rs`](../../src/parvis/fascia/_tests.rs), [`command.rs`](../../src/parvis/fascia/command.rs), [`document.rs`](../../src/parvis/fascia/document.rs)).

---

## Stage 2. Verify storage, file, and compute boundaries

### Make writable views originate at the owner

For each raw pointer, document who owns the storage, how long it stays valid, which elements are initialized, and who can write them. Review Silo’s owned-buffer views, the bank borrows in [`rube/eval.rs`](../../src/atrium/rube/eval.rs), and the callbacks in [`heist/choretree.rs`](../../src/skene/heist/choretree.rs). Test that writes stay inside each assigned partition. [Data abstraction review](../data-abstraction-review.md)

### Complete Flux file boundaries

Audit `BuffStream` parse, validation, and atomic file replacement edge cases against [the Flux v1 contract](../formats/flux-file-format.md): verify failed import preserves the live model, failed save preserves the destination and dirty state, and binary/text golden round trips remain covered ([`flux/instream.rs`](../../src/pedestel/flux/instream.rs), [`flux/_tests.rs`](../../src/pedestel/flux/_tests.rs)).

### Expose the Swarm review record

Use the [compute review guide](../trellis-ai-generated-rust-review.md#review-a-vectoradd-run) to check that the CPU example rejects repeated buffers and writes only the first two results. Keep comparing WGPU and CPU results for `VectorAdd` and `Collatz` in the opt-in tests. Run those comparisons under the dedicated GPU-only build profile in Stage 4. [Swarm tests](../../src/skene/swarm/_tests.rs)

---

## Stage 3. Reuse proven model contracts

Synchronous cycle-driven orchestration (`rube::cycle`, `rube::command`, private `rube::controller`, `KarstFabric`, `ZephyrCosimHarness`, `CrewDmaSlot`/`CrewReceiveSlot`, `Fleck` linkages/solver slots, and `Labyrinth` CPU/CUDA/WGPU slots) is **completed and verified**. Remaining work in this stage:

- **Stage, validate, and publish**: Compare Fresco `ExprTransaction`, Flux imports, and Fleck sketch patches (`fresco/exprrepos.rs`, `fleck/sketch_flux.rs`) under failed numerical prep, failed import, and rejected patch fixtures; extract shared helpers only where invariants match identically.
- **Validate numerical and Python boundaries**: Run matched `--release` benchmarks on Fresco (`examples/fresco_perf.rs`) for sparse graphs, repeated subexpressions, Math View snapshots, and compact storage (`CompactExprStore` promotion gate); promote only when repeated release runs exceed noise without breaking rollback or cancellation ([Fresco packages](../modules/fresco.md#evaluation-and-storage-packages-05)). Document Python repository ownership, handle lifetimes, and NumPy copy rules; compare context-owned handles with the tensor API while preserving cross-context rejection, installed-package/embedded behavior, and type-stub parity ([`python/fresco.rs`](../../src/parvis/python/fresco.rs), [`test_smoke.py`](../../truss/kaa/tests/test_smoke.py)).

---

## Stage 4. Give consumers independent build profiles

Split Cargo features cleanly so CPU-headless, GPU-compute, desktop, SPIR-V artifact, and Python builds compile only required dependencies while keeping `trellis` as the root compatibility facade (`Cargo.toml`, `tools/build.rs`, `src/lib.rs`).

| Profile | Acceptance gate |
| --- | --- |
| **CPU headless** | Runs a CPU example through the CLI with Iced, WGPU, Cosmic Text, and `spirv-builder` excluded from its dependency graph. |
| **GPU compute** | Runs the Swarm WGSL parity fixture on a real adapter without Iced or Rust-GPU builder dependencies. |
| **Desktop & SPIR-V artifacts** | Retains all workbench viewers/providers/tests while building Drove SPIR-V explicitly with an acyclic workspace graph. |
| **Python** | Installs a freshly built wheel into a clean environment passing smoke tests (`truss/kaa/`) plus embedded-console checks. |

---

## Stage 5. Prove a headless host and extend validated workloads

### Local and remote host

After Stage 3 contracts and Stage 4 CPU-headless builds pass:
1. Run Fresco inspection and a Rube waveform job through one **in-process CPU-headless host** using local document, job, diagnostic, and result contracts.
2. Layer transport versioning, stale handle errors, cancellation acks, bounded event history, snapshot refresh, and run deduplication so desktop/Python reconnect clients recover an interrupted Rube run and waveform identically once.

### Reference model workloads

Labyrinth Milestones 1–5 and post-M5 plan extensions are complete: affine CPU/WGPU/CUDA/Rube co-simulation, trainable byte decoder (`CpuOutputPartition` scoped workers, packed multi-document attention masking, `Sgd`/`Adam` moment state + Flux checkpoints), cached & `4 B/tok` GPU argmax generation, device-resident CUDA/WGPU decoder layers, Karst 2-layer co-simulation, synthesizable Q16.16 `rube::mac::FixedPointMacTile`, Fascia run-once inspection, Python parity bindings, and matched `--release` benchmarks in [`examples/labyrinth_perf.rs`](../../examples/labyrinth_perf.rs). Future model scaling (e.g. mixed precision or multi-token GPU step batching) builds on those verified contracts and repeated `--release` comparisons. [Labyrinth module guide](../modules/labyrinth.md)

### Domain extensions

- **Geometry & mechanical assemblies**: After desktop, import, and GPU checks pass, profile benchmark-scene parsing, first upload, repaint, and cancellation (`geometry-viewer.md`). Extend `Fleck` assemblies (`HingeLink`, `CoupledLinkage`) with **contact impulses**, and check multi-DPI desktop scaling. [Geometry milestones](../geometry-viewer.md#remaining-milestones) · [Linkage models](../../src/atrium/fleck/hinge.rs)
- **Guest runtimes (`Zephyr`)**: With Renode reference traces matched cleanly to board profile + firmware, build the planned hypervisor (ELF loading, deterministic instruction stepping, shared Crew MMIO, timer/IRQ semantics, snapshot/restore, trace comparison) and gate full Zephyr RTOS/shared-memory transport on concrete consumers. [Zephyr VM design](../zephyr-vm-design.md#hypervisor-flavor) · [Firmware notes](../../tools/zephyr-firmware/README.md)
- **Interchange & Rust-GPU shaders**: Add non-VCD EDA formats or Rust-written graphics shaders only with a named consumer, fixture, and matched performance check. [Architecture status](../architecture.md#6-implementation-status-and-further-reading)

---

## Verification for every completed work package

1. Human specifies concrete pass/fail examples; implementation review identifies owner, writable ranges (`Arr`/`MutArr`/`USeg`), synchronization, and rollback.
2. Put regressions in `<module>/_tests.rs` via `jeeves_test!`; check `tools/trellis.natvis` if core storage layouts change.
3. Run before finishing:

```powershell
cargo build --offline
cargo check --all-targets --offline
cargo test --offline
cargo clippy --all-targets --offline -- -D warnings
cargo run --offline -- -t
git diff --check
```

Enable `$env:TRELLIS_GPU_TEST='1'`, `TRELLIS_CUDA_TEST='1'`, `TRELLIS_NVRTC_TEST='1'` on GPU hosts and `TRELLIS_RUN_RENODE_TESTS='1'` when testing Renode firmware; record any unverified hardware/UI checks explicitly alongside automated results. [Cove walkthrough](../README.md#run-one-small-check) · [Swarm fixtures](../../src/skene/swarm/_tests.rs) · [Renode fixtures](../../src/atrium/zephyr/_test/mod.rs)
