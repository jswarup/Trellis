# Trellis integrated evolution roadmap

## Purpose

Trellis develops a human–AI coworking model for building Rust software people can read, reason about, and maintain across mathematics, geometry, compute, and simulation. Reviewers should always be able to trace where data lives, who may mutate which range, how work traverses it, where synchronization happens, and when a result becomes visible. `CpuOutputPartition` ([`flock/kernel.rs`](../../src/salvus/flock/kernel.rs)) is the canonical boundary pattern. [Engineering directives](../../agents/AGENTS.md) · [Architecture walkthrough](../architecture.md)

## Starting point and delivery order

**Baseline reviewed on 2026-12-06 at `e9ed304`.** Several foundational workstreams are now complete, leaving five focused integration stages below.

### Completed foundations

| Area | Delivered state | Reference |
| --- | --- | --- |
| **Unified simulation (M-Sim 0–4)** | Rube drives one work slot or a two-slot pipeline. Karst memory reads, Labyrinth decoder steps, Fleck geometry updates and Zephyr guest reads use the shared command lifecycle. | [Runnable walkthrough](../unified-simulation.md) · [Cycle kernel](../../src/nexome/rube/cycle.rs) |
| **Labyrinth affine & decoder (M1–M5+)** | CPU (`CpuOutputPartition` scoped workers), WGPU, and CUDA affine + device-resident decoder training (`decoder_kernels.cu` / `.wgsl`) with `Sgd`/`Adam` optimizers, packed-document attention masking, KV-cache & `4 B/tok` `KvArgmaxLogits` generation, Flux `F64` checkpoints, Karst 2-layer CPU/CUDA/WGPU co-simulation, synthesizable `rube::mac::FixedPointMacTile`, Fascia single-run inspection, Python bindings (`parvis::python::labyrinth`), and `--release` benchmarks (`labyrinth_perf.rs`) pass parity and replay checks. | [Labyrinth specification](../modules/labyrinth.md) |
| **Fresco packages 0–5 (first pass)** | Per-pass DAG memoization, opt-in derivative interning, compact `Inspect` read views, optional evaluator diagnostics, and generation-tagged owned Math View / 2D & 3D plot jobs via Heist. | [Fresco module & packages](../modules/fresco.md#evaluation-and-storage-packages-05) |
| **Flux & Silo boundaries** | `Arr::GetMut` / `MutView` removed so writable views originate from `MutArr`; `BuffStream::ReadAt` / `ReadBytesAt` distinguish short reads at EOF from I/O errors; structured errors and descriptor codecs landed. | [Flux implementation](../../src/pedestel/flux/file.rs) · [Silo views](../../src/pedestel/silo/arr.rs) |
| **Fascia workbench & Swarm core** | Explorer tree tabs (`Explorer`, `Examples`, `Settings`), Heist UI bridge (`examples.rs`, `examples_workspace.rs`), Math View cancellation, `SketchXplr` viewer integration, and Swarm `VectorAdd` / `Collatz` validation work. | [Fascia dispatch](../../src/parvis/fascia/app.rs) · [Swarm descriptors](../../src/salvus/swarm/ops.rs) |

### Unified simulation acceptance

| Acceptance case | Passing result | Cove test |
| --- | --- | --- |
| Reset after a memory handoff and again during decoding | The decoder keeps its published prefix. Rewinding the reader and replaying produces the same tokens and CPU scores as a serial run. | `Labyrinth::PipelineKarstDecoderOverlapAndBackpressure` |
| Upstream fails while downstream is busy | Taking the diagnostic still allows rejection on the next edge. The failed result never reaches the downstream slot. | `Labyrinth::PipelineFailureWhileDownstreamStalled` |
| A companion faults during GPU training or inference | The faulted runner stops. A fresh training runner can publish on the same healthy session. Inference can retry with a different token at the same position. | `Labyrinth::GpuDecoderCycleRunnerAndCancellation` |

Run a named case with `cargo run --offline -- -t` followed by its Cove test name from the repository root. For the device case, enable the backend you intend to check. In PowerShell, set `$env:TRELLIS_GPU_TEST='1'` for WGPU or `$env:TRELLIS_CUDA_TEST='1'` for CUDA before running it. [Test implementation](../../src/nexome/labyrinth/_tests.rs) · [GPU setup](../modules/labyrinth.md)

### Remaining delivery stages

| Stage | Outcome | Dependency and acceptance gate |
| --- | --- | --- |
| **1. Complete the workbench pilot** | Finish desktop polish, interactive schematic/plot ergonomics, keyboard accessibility, and zero-rerun Output links across all 20 registered suites. | Start on current desktop build; verify one execution per Run, zero runs on browse/reopen, and clean theme/keyboard navigation. |
| **2. Verify storage, file, and compute boundaries** | Finish raw-view boundary documentation, atomic file replacement & parse validation in Flux, and GPU-only Swarm parity build verification. | Independent of Stage 1. |
| **3. Reuse proven model contracts** | Measure release-profile Fresco optimization decisions, compare transactional staging across Fresco/Flux/Fleck, and verify Python boundary parity. | Uses Stage 1 & 2 evidence; requires matched `--release` measurements before adopting storage changes. |
| **4. Give consumers independent build profiles** | Decouple CPU-headless, GPU-compute, desktop, SPIR-V artifact, and Python profiles via Cargo features without breaking the `trellis` facade. | Independent build audit across `Cargo.toml` and `tools/build.rs`. |
| **5. Prove a headless host and extend workloads** | Run Fresco/Rube jobs through an in-process CPU-headless host first, then add versioned remote transport, Fleck contacts, and Zephyr hypervisor work. | Depends on Stage 3 contracts & Stage 4 CPU profile. |

---

## Stage 1. Complete the workbench pilot

### Connect prepared Math View services to Fascia

Math View evaluation and direct 2D/3D plot opens (`Fresco::FunctionPlotting2dAnd3d`) submit owned snapshots to Heist and filter completions by document ID, revision, and request generation ([`fresco_document.rs`](../../src/parvis/fenst/fresco_document.rs), [`math_view.rs`](../../src/parvis/fascia/math_view.rs)). Baseline 2026-12-05 median Windows release timings (`fresco_perf.rs`, 11 runs, µs): `Evaluate 1 root` (`6.0` UI / `17.6` handoff / `3.0` eval), `2D Plot` (`6.2` UI / `14.2` handoff / `90.1` sample), `3D Surface` (`7.8` UI / `20.8` handoff / `867.5` sample).

**Remaining**: Review keybindings, the **Actions** menu, pane focus, narrow layouts, and all 5 themes in the desktop app to close the pilot.

### Simplify Examples and workbench chrome

The live catalog derives from `XplrExample::Registered()` (1:1 visibility, excluding legacy `FRESCO_EXAMPLE_URI`), runs via `HeistUiRuntime::Submit` with `CancellationToken` support, and inspects `CircuitXplr`, `BuildFrescoDocument` (`MathView | 2D Plot | 3D Surface | Result tree`), `DaddaMult4x4` traces, and `SketchXplr` trees ([`examples_workspace.rs`](../../src/parvis/fascia/examples_workspace.rs), [`heist_bridge.rs`](../../src/parvis/fascia/heist_bridge.rs)).

**Stage 1 progress & remaining checklist**:
- **Zero-rerun inspection & circuit probing**: Measure Dadda and Karst layout/retention costs; ensure every Output link restores owned run results without re-execution and that Rube/Karst detail rows support probing and drill-down from the owned run.
- **Unified navigation & state**: Use one availability check across Quick Open (`Ctrl+P`), Command Palette (`Ctrl+Shift+P`), menus, toolbars, context menus, and shortcuts; persist pane sizes/visibility across restart; unify `Settings` persistence and file-identity path aliases; share Math and Sketch completion checks where lifecycle guarantees match.
- **Workbench UI enhancements**:
  1. **Done** (`e9ed304` follow-up): Replaced Explorer/Cask2d view Unicode glyphs with vector `ViewIcon(...)`, added inline `Filter tree…` across `Filesystem`, `Examples`, and `Settings` in [`explorer.rs`](../../src/parvis/fascia/explorer.rs), wired live `Cask2d` module pin counts into [`properties.rs`](../../src/parvis/fascia/properties.rs), added wheel zoom and left-drag pan to [`plot2d.rs`](../../src/parvis/fascia/plot2d.rs), added Welcome quick-launch cards (`New Sketch`, `New Math View`, `Browse Examples`, `Open Explorer`) in [`app.rs`](../../src/parvis/fascia/app.rs), and gated `PopupAction::MoveSelection` on open modals (`Fascia::ExplorerFilterPlot2dZoomPanAndCaskPortInspection`).
  2. **Remaining**: Add net-connection count Breakdown on selected `Cask2d` modules in [`properties.rs`](../../src/parvis/fascia/properties.rs), secondary parameter inputs in [`plot2d.rs`](../../src/parvis/fascia/plot2d.rs), inspector `focus()` restoration on Escape, and consider a read-only sketch canvas once typed primitive/layer handoff is verified end-to-end.
- **Desktop acceptance checks**: Verify interactively with keyboard across all 5 themes (sidebar open/closed): exact catalog set equality, run count = `1` across tab/view switching and Output links, readable failure/retry beside prior pass, stale/duplicate completion rejection, and Dadda trace cancellation isolation ([`fascia/_tests.rs`](../../src/parvis/fascia/_tests.rs), [`command.rs`](../../src/parvis/fascia/command.rs), [`document.rs`](../../src/parvis/fascia/document.rs)).

---

## Stage 2. Verify storage, file, and compute boundaries

### Make writable views originate at the owner

Audit and document lifetime, initialized extent, and exclusive access proofs across every remaining raw boundary (`Silo` owned-buffer views, [`rube/eval.rs`](../../src/nexome/rube/eval.rs) bank borrows, [`heist/choretree.rs`](../../src/salvus/heist/choretree.rs) type-erased callbacks), verifying out-of-range immutability on disjoint partitions. [Data abstraction review](../data-abstraction-review.md)

### Complete Flux file boundaries

Audit `BuffStream` parse, validation, and atomic file replacement edge cases against [the Flux v1 contract](../formats/flux-file-format.md): verify failed import preserves the live model, failed save preserves the destination and dirty state, and binary/text golden round trips remain covered ([`flux/instream.rs`](../../src/pedestel/flux/instream.rs), [`flux/_tests.rs`](../../src/pedestel/flux/_tests.rs)).

### Expose the Swarm review record

Keep `cargo run --offline -- -t SwarmVectorAddExample` and opt-in WGPU `VectorAdd` / `Collatz` parity green (prefix validation, `[11.0, 22.0, -1.0, -1.0]`, alias rejection). Finish verifying the parity fixture under a dedicated GPU-only build profile in Stage 4. [`swarm/_tests.rs`](../../src/salvus/swarm/_tests.rs) · [Compute review guide](../trellis-ai-generated-rust-review.md#pilot-a-checked-contract-for-vectoradd)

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

- **Geometry & mechanical assemblies**: After desktop, import, and GPU checks pass, profile benchmark-scene parsing, first upload, repaint, and cancellation (`geometry-viewer.md`). Extend `Fleck` assemblies (`HingeLink`, `CoupledLinkage`) with **contact impulses**, and check multi-DPI desktop scaling. [Geometry milestones](../geometry-viewer.md#remaining-milestones) · [Linkage models](../../src/nexome/fleck/hinge.rs)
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

Enable `$env:TRELLIS_GPU_TEST='1'`, `TRELLIS_CUDA_TEST='1'`, `TRELLIS_NVRTC_TEST='1'` on GPU hosts and `TRELLIS_RUN_RENODE_TESTS='1'` when testing Renode firmware; record any unverified hardware/UI checks explicitly alongside automated results. [Cove walkthrough](../README.md#run-one-small-check) · [Swarm fixtures](../../src/salvus/swarm/_tests.rs) · [Renode fixtures](../../src/nexome/zephyr/_test/mod.rs)
