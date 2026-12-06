# Labyrinth: differentiable neural workloads & synchronous co-simulation

## Follow one training step

Imagine an affine layer with inputs `[2, 1]`, weights `[1, -1]`, bias `0`, and ReLU activation:

- **Forward**: `(2 * 1 + 1 * (-1) + 0) = 1.0`. Half-squared error toward target `0.0` gives loss `0.5`.
- **Backward & candidate update**: Gradients are `[2, 1]` (weights) and `1` (bias). With SGD learning rate `0.1`, the candidate parameters become `[0.8, -1.1]` and `-0.1`, which lower loss to `0.08` (output `0.4`) on replay.
- **Publication boundary**: Only finite, validated updates publish a new revision. Cancellation, non-finiteness, or controller reset releases the candidate while leaving the prior revision intact. [Affine Cove walkthrough](../../src/nexome/labyrinth/_tests.rs)

Karst can read ahead of the decoder. After a reset, the caller rewinds the read cursor to the decoder’s last published position. [Trace the handoff and replay](../unified-simulation.md#reset-retry-and-failure)

**Path:** [`src/nexome/labyrinth/`](../../src/nexome/labyrinth/) · [`src/nexome/rube/mac.rs`](../../src/nexome/rube/mac.rs)

**Rust module:** `trellis::labyrinth`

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
| **Training run** | Accepted weights, `OptimizerKind` (`Sgd` / `Adam` moments), activations, gradients, scratch, corpus cursor, RNG state. | Exclusive `&mut` step; validates finite `w - lr * step` on candidate storage before swapping; supports `ScopedExecutor` + `CpuOutputPartition` workers. |
| **Inference run** | Fixed weight snapshot, KV cache (`[layer, pos, width]`), sampling cursor, generated tokens, two score buffers. | Prefill publishes whole prompt; generation writes only next position and swaps score buffers or reads `4 B/tok` `KvArgmaxLogits` on publish (`rtol=1e-5, atol=1e-6`). |
| **Backend (`Swarm` / `Heist`)** | `CpuOutputPartition` host ranges or resident WGPU/CUDA buffers and streams. | CPU partitions split over output/parameter rows cleanly without scatter collisions; CUDA slots drain pending streams on cancel/timeout before freeing buffers. |

- **No UI leakage**: `src/nexome/labyrinth` stays free of `parvis` dependencies for CPU-headless builds. [Flock partitions](../../src/salvus/flock/kernel.rs) · [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [CUDA ownership](../../src/salvus/swarm/cuda_affine.rs)
- **Byte corpus & checkpoints (`Flux`)**: 256 byte tokens + BOS/EOS markers (`258` vocab); windows stay within one document (`FillOrderedBatch`), or pack multiple documents per sequence with position resets and causal document-boundary masking (`FillPackedDocuments`). Model artifacts and resumable checkpoints encode row-major `F64` Flux arrays with `Sgd` or `Adam` moments (`Beta1`, `Beta2`, `Eps`, `Moment1`, `Moment2`), finiteness, and corpus-fingerprint validation. [Checkpoint schema](../../src/nexome/labyrinth/checkpoint.rs) · [Flux file format](../formats/flux-file-format.md)

### Architecture & module map

| File | Types / entry points | Responsibility |
| --- | --- | --- |
| [affine.rs](../../src/nexome/labyrinth/affine.rs) | `AffineConfig`, `PreparedAffineModel`, `AffineRun`, `AffineCommand` | Row-major `f32` affine + ReLU + MSE across CPU, WGPU, CUDA, and Rube co-simulation |
| [corpus.rs](../../src/nexome/labyrinth/corpus.rs) | `ByteCorpus`, `SplitMix64`, `K_IGNORE_TARGET` | Deterministic byte tokenization, ordered windows, and packed multi-document batching |
| [decoder.rs](../../src/nexome/labyrinth/decoder.rs) | `DecoderConfig`, `PreparedDecoderModel`, `DecoderRun`, `OptimizerKind`, `CorpusBatchPrepSlot`, `DecoderPreparedBatchSlot` | Causal transformer decoder, `CpuOutputPartition` scoped workers, `Sgd`/`Adam` candidate update, packed attention masking, and async batch prep/consumer slots |
| [checkpoint.rs](../../src/nexome/labyrinth/checkpoint.rs) | `EncodeTrainingCheckpoint`, `DecodeTrainingCheckpoint` | Versioned Flux `F64` weight + cursor + RNG + optional Adam moment replay |
| [generation.rs](../../src/nexome/labyrinth/generation.rs) | `DecoderInference`, `DecoderCommand`, `GenerationReport` | Greedy KV-cache generation and stop-reason accounting (`decoder_command.rs`, `decoder_cycle.rs` submodules) |
| [decoder_cycle.rs](../../src/nexome/labyrinth/decoder_cycle.rs) | `DecoderTokenSlot` | `rube::cycle::IStagedWork` single-token KV-cache generation slot (`Cpu`, `Cuda`) |
| [cosim.rs](../../src/nexome/labyrinth/cosim.rs) | `KarstReadSlot` | Upstream work slot that advances the fabric when polled and publishes the token with its decoder position |
| [gpu_decoder.rs](../../src/nexome/labyrinth/gpu_decoder.rs) | `CudaDecoder*`, `WgpuDecoder*` | Device-resident training/KV-cache inference + `KvArgmaxLogits` (`4 B/tok`) over `decoder_kernels.cu` / `.wgsl` |
| [mac.rs](../../src/nexome/rube/mac.rs) | `FixedPointMacTile`, `FloatToQ16`, `Q16ToFloat` | Synthesizable Q16.16 signed MAC + ReLU coroutine hardware tile in `rube::SimEngine` |

---

## Completed milestones & benchmarks (`e9ed304`)

All milestones (`M1a`–`M5+`) and synchronous co-simulation milestones (`M-Sim 0`–`4`) are complete and verified (`-t Labyrinth` 42/42, `-t Rube` 60/60, `-t Karst` 25/25, `-t Fleck` 58/58, `-t Crew` 17/17, `-t Zephyr` 14/14, `--features python -t Python` 15/15 with `TRELLIS_GPU_TEST=1`, `TRELLIS_CUDA_TEST=1`, `TRELLIS_NVRTC_TEST=1` on RTX 3060 Laptop GPU):

- **Affine, Rube control & Q16.16 MAC (`M1a`, `M1b`, `M-Sim 0`)**: Exact hand/Fresco gradient parity, `rube::RunDispatchedCommand` waveforms in Fascia, reset/backpressure drain, and Q16.16 hardware MAC parity (`Labyrinth::RubeFixedPointMacMatchesLabyrinthAffine`).
- **Decoder, scoped CPU, packed documents & Adam (`M2`, `M5+`)**: Validation loss converges below uniform (`5.5796 → 2.0000`), 4-worker `ScopedExecutor` + `CpuOutputPartition` parity, packed document isolation, and Flux `Adam` moment checkpoint replay.
- **Cached & device-resident GPU execution (`M3`, `M4`, `M-Sim 1`–`2`)**: CUDA and WGPU training (`<= 1.19e-7` params/grad, `<= 1.10e-6` logits, `16 B/step` DtoH), 2-layer Karst co-simulation, and `KvArgmaxLogits` greedy token generation (`4 B/tok` DtoH).
- **Python & workbench integration (`M5`)**: Zero-rerun Fascia example inspection (`Fascia::LabyrinthExamplesInspectWaveformAndDecoderRunOnce`) and CPython/NumPy parity (`parvis::python::labyrinth`).

### Matched `--release` benchmarks (`RTX 3060 Laptop GPU`, 5 runs)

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

---

## Verification

```powershell
cargo clippy --all-targets --features python --offline -- -D warnings
$env:TRELLIS_GPU_TEST = '1'; $env:TRELLIS_CUDA_TEST = '1'; $env:TRELLIS_NVRTC_TEST = '1'
cargo run --offline -- -t Labyrinth
cargo run --offline --features python -- -t Python
cargo run --release --example labyrinth_perf --offline
```
