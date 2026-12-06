# Labyrinth neural & unified co-simulation plan

**Reviewed and updated on 2026-12-06 at `6f50a4c`.** `trellis::labyrinth` executes affine and autoregressive transformer decoder workloads across CPU, WGPU, and CUDA, coordinated with `trellis::rube` synchronous cycle-driven execution, `trellis::karst` NoC memory routing, `trellis::zephyr`/`crew` guest transactions, and `trellis::fleck` mechanical/constraint solvers. [Labyrinth module](../../src/nexome/labyrinth/mod.rs) · [Rube simulation module](../../src/nexome/rube/mod.rs) · [Integrated roadmap](remaining-implementation-roadmap.md#reference-model-workloads)

---

## Follow one training step

Imagine an affine layer with inputs `[2, 1]`, weights `[1, -1]`, bias `0`, and ReLU activation:

- **Forward**: `(2 * 1 + 1 * (-1) + 0) = 1.0`. Half-squared error toward target `0.0` gives loss `0.5`.
- **Backward & candidate update**: Gradients are `[2, 1]` (weights) and `1` (bias). With SGD learning rate `0.1`, the candidate parameters become `[0.8, -1.1]` and `-0.1`, which lower loss to `0.08` (output `0.4`) on replay.
- **Publication boundary**: Only finite, validated updates publish a new revision. Cancellation, non-finiteness, or controller reset releases the candidate while leaving the prior revision intact. [Affine Cove walkthrough](../../src/nexome/labyrinth/_tests.rs)

Like a Rube circuit, a Karst fabric, a Fleck solver, or a Zephyr guest step, every Labyrinth run owns its accepted state separately from its staged candidate and exposes progress only at an explicit publication boundary.

---

## Model, memory, and execution contract

```mermaid
flowchart TD
    Config[Model configuration] --> Prepare[Validate shapes and plan buffer ranges]
    Prepare --> Model[Prepared model]
    Model --> Train[Training run]
    Model --> Infer[Inference run]
    Data[Token batches] --> Train
    Prompt[Prompt tokens] --> Infer
    Train --> Checkpoint[Committed training checkpoint]
    Train --> Weights[Published weight revision]
    Weights --> Infer
    Train --> Report[Bounded run reports]
    Infer --> Report
    Infer --> Tokens[Accepted output tokens]
```

| Owner | What it holds | Access & synchronization contract |
| --- | --- | --- |
| **Prepared model** | Ordered operations, parameter IDs, validated `TensorShape` dims, and byte/scratch budgets. | Immutable after preparation; validates `elements * 4` against `u32::MAX` (`TensorShape::FromArr` does not check byte size). |
| **Training run** | Accepted weights, optimizer state, activations, gradients, scratch, corpus cursor, RNG state. | Exclusive `&mut` step; checks non-finiteness of `w - lr * grad` on candidate storage before swapping or committing. |
| **Inference run** | Fixed weight snapshot, KV cache (`[layer, pos, width]`), sampling cursor, generated tokens, two score buffers. | Prefill publishes whole prompt; generation writes only next position and swaps score buffers on publish (`rtol=1e-5, atol=1e-6`). |
| **Backend (`Swarm` / `Heist`)** | `CpuOutputPartition` host ranges or resident WGPU/CUDA buffers and streams. | CPU partitions split over output/parameter rows cleanly without scatter collisions; CUDA slots drain pending streams on cancel/timeout before freeing buffers. |

- **No UI leakage**: `src/nexome/labyrinth` stays free of `parvis` dependencies for CPU-headless builds. [Fresco shape contract](../../src/nexome/fresco/shape.rs) · [Flock partitions](../../src/salvus/flock/kernel.rs) · [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [CUDA ownership](../../src/salvus/swarm/cuda_affine.rs)
- **Byte corpus & checkpoints (`Flux`)**: 256 byte tokens + BOS/EOS markers (`258` vocab); windows stay within one document with next-token shifted targets. Model artifacts and resumable training checkpoints encode row-major `F64` Flux arrays with exact finiteness, range, and corpus-fingerprint validation. [Checkpoint schema](../../src/nexome/labyrinth/checkpoint.rs) · [Flux file format](../formats/flux-file-format.md)

### First decoder reference geometry & operations

Default fixture uses context `32`, model width `32`, `2` attention heads (`16` width), `1` causal pre-norm transformer block (`LayerNorm eps = 1e-5`, `4×` ReLU FFN `128`), and unshared token/vocabulary projections (`8,192` KV cache bytes at `32` positions). Shared kernels serve both training and cached generation (`decoder.rs`, `generation.rs`, `gpu_decoder.rs`).

---

## Unified synchronous cycle-driven architecture (`rube`)

All synchronous cycle-driven coordination — including RTL command control, generic slot arbitration, two-stage overlap pipelines, ordered ping-pong buffer queues, and bounded Heist command execution — is owned by **`trellis::rube`**:

- **[`rube::cycle`](../../src/nexome/rube/cycle.rs)**: `IStagedWork`, `ICycleModel`, `CycleRunner`, `PipelineRunner`, `OrderedHandoffQueue<B>`, `CycleInput`/`CycleEvent`/`CycleReport`, `RunStop`.
- **[`rube::command`](../../src/nexome/rube/command.rs)**: `RunDispatchedCommand`, `CommandBudget`, `CommandDispatch`, `CommandOutcome`/`CommandReport`/`CommandReply`, `IsValidCommandTag`.
- **[`rube::controller`](../../src/nexome/rube/controller.rs)**: Private RTL `CommandController` FSM (`u32::MAX` idle sentinel) arbitrates command admission, reset/drain stalling, tag matching, result hold/transfer, and VCD traces without exposing raw controller internals outside `rube`.

On each edge (`CycleRunner::Step` / `PipelineRunner::Step`):
1. **Budget & cancellation**: Check `CycleRunner` tick budget (`WithBudget`) and optional cancellation before polling or advancing models.
2. **Poll**: Eligible `Pending` / `Draining` `IStagedWork` performs bounded cooperative CPU progress or non-blocking GPU completion checks on private candidate storage.
3. **Clock & step**: Clock Rube's `CommandController` and advance the companion `ICycleModel::AdvanceCycle` (if any). Companion errors fault cleanly while draining active work (`CancelPending` + `Discard`).
4. **Admit / Transfer / Drain**: `Accepted` invokes `Submit` with the active attempt tag; `Published` invokes `Publish` when `result_ready` is high; `Rejected` releases candidate storage while preserving accepted state; `Reset` blocks admission until `Draining` completes.

### Cross-domain slot & companion bindings

| Domain | Accepted state | Candidate `IStagedWork` / `ICycleModel` adapters |
| --- | --- | --- |
| **Labyrinth** | Parameters/optimizer cursor or tokens/logits/KV cache. | `DecoderBatchSlot`, `CorpusBatchPrepSlot`, `DecoderPreparedBatchSlot`, `DecoderTokenSlot`, `KarstReadSlot`; device-resident `CudaDecoder*Slot` and `WgpuDecoder*Slot`. [Training/CPU slots](../../src/nexome/labyrinth/decoder.rs) · [Token slots](../../src/nexome/labyrinth/decoder_cycle.rs) · [GPU slots](../../src/nexome/labyrinth/gpu_decoder.rs) · [Cosim bridge](../../src/nexome/labyrinth/cosim.rs) |
| **Karst** | NoC queues, die links, DDR5 channels, VPUs. | `KarstFabric` implements `ICycleModel`; paired with `KarstReadSlot` for cross-die prefetched decoder feeds. [Fabric](../../src/nexome/karst/fabric.rs) |
| **Zephyr & Crew** | Circuit ports, guest VM state, Crew FIFOs/queues. | `ZephyrCosimHarness` implements fallible `ICycleModel`; `CrewReceiveSlot` and `CrewDmaSlot` (`PopRxBlock`) consume bytes/frames atomically only on `Publish`. [Zephyr cosim](../../src/nexome/zephyr/cosim.rs) · [Crew drivers](../../src/nexome/zephyr/driver.rs) |
| **Fleck** | Sketch point coordinates, hinge/linkage poses. | `ConstraintSolveSlot` stages planar relaxation sweeps; `HingeLink` and `CoupledLinkage` compute Heist `CpuOutputPartition` dynamics behind candidate swap. [Constraint solver](../../src/nexome/fleck/sketch_constraint.rs) · [Linkage models](../../src/nexome/fleck/hinge.rs) |

### Completed synchronous simulation milestones (`M-Sim 0` – `M-Sim 4`)

- **M-Sim 0 · Core hardening**: Completed. `CycleRunner` retires active work on companion `ICycleModel` errors, `CommandController` propagates failed completions and tags, and deterministic VCD replay fixtures pass.
- **M-Sim 1 · Measured two-stage overlap**: Completed (`PipelineRunner`, `OrderedHandoffQueue`). Three-token Karst + decoder prefetch reduced edges (`15 → 13`, 3-token full flow `30 → 24`); eight-batch Heist preparation + execution overlap preserves exact numerical/cursor/RNG parity through stalls and resets.
- **M-Sim 2 · Device-resident decoder**: Completed (`gpu_decoder.rs`). Full device-resident forward, KV-cache inference, backward, candidate SGD + atomic finiteness kernels on both CUDA (`decoder_kernels.cu`) and WGPU (`decoder_kernels.wgsl`), with parity `<= 1.19e-7` params/grad, `<= 1.10e-6` logits, and `16 B/step` DtoH telemetry (`B=8, T=32, D=64, L=2, steps=4`: CPU `4565.13 ms`, WGPU `44.08 ms`, CUDA `9.43 ms` on RTX 3060 Laptop GPU).
- **M-Sim 3 · Assembly dynamics**: Completed (`hinge.rs`). `HingeLink` + Rube enable feedback emits VCD in Fascia; `CoupledLinkage` verifies bit-exact serial vs 4-worker `CpuOutputPartition` parity, reset drain, and non-finite rollback.
- **M-Sim 4 · Firmware transactions**: Completed (`zephyr/driver.rs`). `CrewReceiveSlot` and `CrewDmaSlot` verify ordered MMIO delivery, partial-frame hold, IRQ sampling (`IrqCount`), reset preservation, backpressure, and disconnect handling.

---

## Delivery and acceptance

Milestones **1a through 5+** (including post-M5 scoped CPU, packed documents, Adam checkpoints, 4 B/tok device argmax, and the Q16.16 Rube MAC tile) are implemented and verified under the bundled build (`-t Labyrinth` 42/42, `-t Rube` 60/60, `-t Karst` 25/25, `-t Fleck` 58/58, `-t Crew` 17/17, `-t Zephyr` 14/14, and `--features python -t Python` 15/15 with GPU/CUDA/NVRTC env vars enabled). Future extensions beyond this plan (such as mixed precision) follow the scaling measurement gates below.

| Milestone | Status & scope | Key evidence / verification |
| --- | --- | --- |
| **1a. Affine step** | **Completed.** Row-major `f32` affine + ReLU + squared loss + SGD across CPU (`CpuOutputPartition`), WGPU, and CUDA. | Exact hand/Fresco gradient parity (`0.5` loss -> `0.08` post-update), bounds/alias guards, cancel-before-publish, and GPU parity (`trellis::labyrinth`). |
| **1b. Rube-controlled affine execution** | **Completed.** `AffineCommand::Run` via `rube::RunDispatchedCommand` (`Cpu`, `HeistCuda`, `RubeCpu`, `RubeCuda`) and `rube::mac::FixedPointMacTile` (Q16.16 MAC + ReLU). | Controller acceptance/submission/completion/publication counts, backpressure, reset/drain, stale completion filtering, VCD waveform replay, and `RubeFixedPointMacMatchesLabyrinthAffine` Q16.16 parity against `AffineRun`. |
| **2. Small CPU decoder & checkpoints** | **Completed.** Byte decoder training with causal self-attention, packed multi-document masking (`FillPackedDocuments` + `DocIds`), pre-norm LayerNorm, ReLU FFN, `CpuOutputPartition` scoped workers, `OptimizerKind` (`Sgd` / `Adam`), and Flux `F64` checkpoints. | Beats uniform next-token loss (`5.5796 → 2.0000` val loss), document/packed attention isolation (`DecoderPackedDocumentMaskingParity`), 4-worker `ScopedExecutor` parity (`DecoderScopedCpuParity`), Adam moment replay (`DecoderAdamCheckpointReplay`), finite-diff gradients, and exact checkpoint resume replay. |
| **3. Cached CPU & 4 B/tok GPU generation** | **Completed.** Prefill + step-by-step greedy generation with transactional KV cache & score buffer swap plus device-side `KvArgmaxLogits` (`PrefillFastSync` / `StepTokenFastSync`). | Matches full-context forward passes (`rtol=1e-5, atol=1e-6`), handles BOS/EOS, context limits, cancel/retry, and `GpuDecoderArgmax4ByteParity` (`4 B/tok` DtoH with exact token parity across CUDA and WGPU). |
| **4. Device-resident decoder execution** | **Completed.** CUDA and WGPU forward, KV-cache inference, backward, candidate SGD, and `PipelineRunner` batch prep adapters. | Full per-op, multi-step training, and KV-cache parity on RTX 3060 (CUDA driver `13030` + Vulkan WGPU); resident buffers drained safely on reset/cancel. |
| **5. Workbench, Python, & scaling** | **Completed.** Interactive Fascia inspection without browse-triggered reruns, Python decoder/checkpoint/inference bindings (`parvis::python::labyrinth`), expanded 2-layer Karst co-simulation (`CudaDecoderTokenSlot`/`WgpuDecoderTokenSlot`), and matched `--release` benchmarks. | `Fascia::LabyrinthExamplesInspectWaveformAndDecoderRunOnce` verifies waveform + loss/tokens/stop-reason preview and zero rerun on Output links; `Python::LabyrinthDecoderCheckpointAndParity` + `truss/kaa/tests/test_smoke.py` verify Rust/Python bit parity and explicit copy/checkpoint boundaries; `Labyrinth::KarstMultiLayerDecoderCoSimulation` measures 25 Karst fabric cycles alongside CPU (`7.47 ms`), CUDA (`2.74 ms`, `logitDiff=7.15e-7`), and WGPU (`18.82 ms`, `logitDiff=9.16e-7`); matched `--release` [`labyrinth_perf.rs`](../../examples/labyrinth_perf.rs) benchmarks quantify training vs batch-1 inference trade-offs below. |

---

## Matched `--release` performance measurements (`RTX 3060 Laptop GPU`, 5 runs)

Measured via `cargo run --release --example labyrinth_perf --offline` (`Decoder-M`: `B=8, T=32, D=64, H=4, L=2, FFN=256, params=135,426`, `steps=4`):

| Workload | Backend | Median (min..max ms) | Prep ms | Throughput / latency | Resident / peak / DtoH |
| --- | --- | --- | --- | --- | --- |
| **Batched training** | CPU (`CpuSerial`) | `139.93` (`125.39..144.58`) | — | `7,318 tok/s` (`loss=4.2930`) | `481` allocs, `6,047 KB` peak |
| **Batched training** | WGPU (Vulkan) | `59.69` (`55.20..70.87`) | `186.92` | `17,156 tok/s` (`loss=4.2930`) | `5,953 KB` resident, `16 B/step` DtoH |
| **Batched training** | CUDA (Driver `13030`) | `10.30` (`9.63..14.47`) | `1030.64` | `99,432 tok/s` (`loss=4.2930`) | `5,697 KB` resident, `16 B/step` DtoH |
| **KV-cache infer** (`prompt=8, gen=16`) | CPU | `1.285` decode (`1.001..1.363`) | — | `0.517 ms` prefill, `0.601 ms` TTFT, `11,669 tok/s` | Direct host arrays |
| **KV-cache infer** (`prompt=8, gen=16`) | CUDA (`logits`) | `6.610` decode (`6.138..14.364`) | — | `7.321 ms` prefill, `7.756 ms` TTFT, `2,269 tok/s` | `1,032 B/tok` logit DtoH + sync |
| **KV-cache infer** (`prompt=8, gen=16`) | CUDA (`4B max`) | `11.197` decode (`5.581..14.537`) | — | `4.940 ms` prefill, `5.358 ms` TTFT, `1,340 tok/s` | `4 B/tok` `KvArgmaxLogits` DtoH |
| **KV-cache infer** (`prompt=8, gen=16`) | WGPU (`logits`) | `42.033` decode (`38.303..49.547`) | — | `20.620 ms` prefill, `23.559 ms` TTFT, `357 tok/s` | `1,032 B/tok` logit DtoH + readback |
| **KV-cache infer** (`prompt=8, gen=16`) | WGPU (`4B max`) | `41.676` decode (`37.517..48.111`) | — | `23.450 ms` prefill, `26.573 ms` TTFT, `360 tok/s` | `4 B/tok` `KvArgmaxLogits` DtoH |

These matched measurements show CUDA delivers a **13.6×** training speedup (`99,432` vs `7,318 tok/s`) on batched multi-layer work, while host CPU leads tiny batch-1 greedy decoding (`0.601 ms` TTFT, `11,669 tok/s`). Device-side `KvArgmaxLogits` drops greedy token readback from `1,032 B/tok` to `4 B/tok` and reduces CUDA prefill/TTFT (`4.940 / 5.358 ms` vs `7.321 / 7.756 ms`), while single-block argmax latency (`11.197 ms`) reflects unparallelized vocab scan vs host CPU on `V=258`.

---

## Future scaling guidelines & verification commands

Before adding mixed precision or multi-token GPU step batching:
1. Measure preparation vs steady-state step time separately across matched `--release` runs (reporting tok/s, prefill latency, TTFT, decode tok/s, peak host/device memory, and transfer bytes with spread).
2. Verify numeric agreement and exact failure/reset rollback on the existing affine and decoder invariants before generalizing numerical traits.

```powershell
# Core + cycle co-simulation suites
cargo clippy --all-targets --offline -- -D warnings
cargo run --offline -- -t Rube
cargo run --offline -- -t Labyrinth

# Hardware-accelerated CUDA + WGPU + NVRTC parity & benchmarks
$env:TRELLIS_GPU_TEST = '1'; $env:TRELLIS_CUDA_TEST = '1'; $env:TRELLIS_NVRTC_TEST = '1'
cargo run --offline -- -t Labyrinth
```
