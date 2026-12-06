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

Milestones **1a through 4** are implemented and verified under the bundled build (`-t Labyrinth`, `-t Rube`, `-t Fleck`, `-t Zephyr`, `-t Karst`, `-t Crew` with GPU/CUDA env vars enabled). **Milestone 5 & post-M4 scaling** contain the remaining planned work.

| Milestone | Status & scope | Key evidence / remaining gates |
| --- | --- | --- |
| **1a. Affine step** | **Completed.** Row-major `f32` affine + ReLU + squared loss + SGD across CPU (`CpuOutputPartition`), WGPU, and CUDA. | Exact hand/Fresco gradient parity (`0.5` loss -> `0.08` post-update), bounds/alias guards, cancel-before-publish, and GPU parity (`trellis::labyrinth`). |
| **1b. Rube-controlled affine execution** | **Completed.** `AffineCommand::Run` via `rube::RunDispatchedCommand` (`Cpu`, `HeistCuda`, `RubeCpu`, `RubeCuda`). | Controller acceptance/submission/completion/publication counts, backpressure, reset/drain, stale completion filtering, and VCD waveform replay. |
| **2. Small CPU decoder & checkpoints** | **Completed.** Byte decoder training with causal self-attention, pre-norm LayerNorm, ReLU FFN, and Flux `F64` checkpoints. | Beats uniform next-token loss (`5.5796 → 2.0000` val loss), document window boundaries, finite-diff gradient checks, exact checkpoint resume replay. |
| **3. Cached CPU generation** | **Completed.** Prefill + step-by-step greedy generation with transactional KV cache & score buffer swap. | Matches full-context forward passes (`rtol=1e-5, atol=1e-6`), handles BOS/EOS, context limits, and cancel/retry cleanly. |
| **4. Device-resident decoder execution** | **Completed.** CUDA and WGPU forward, KV-cache inference, backward, candidate SGD, and `PipelineRunner` batch prep adapters. | Full per-op, multi-step training, and KV-cache parity on RTX 3060 (CUDA driver `13030` + Vulkan WGPU); resident buffers drained safely on reset/cancel. |
| **5. Workbench, Python, & scaling** | **Remaining.** Interactive Fascia inspection & Python parity, matched release profiling, larger Karst/hardware models. | **Gates**: (1) Inspect loss/tokens/waveform/stop-reason in Fascia without re-executing on browse; (2) expose decoder/checkpoint/run ops in `parvis::python` with explicit copy/ownership checks; (3) expand Karst fabric traces & multi-layer workloads under matched `--release` throughput/memory/DtoH measurements (`tokio`/`serde`-free, checked `u64` device offsets where needed). |

---

## Scaling guidelines & verification commands

Before adding mixed precision, non-SGD optimizers with running moments, packed-document attention masking, tiled/fused kernels, or fixed-point Rube accelerator circuits:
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
