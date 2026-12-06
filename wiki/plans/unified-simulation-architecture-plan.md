# Unified simulation architecture plan

**Reviewed and revised on 2026-12-06.** Run an RTL circuit, a neural network, or a planar sketch through the same command handshake. Each domain owns its accepted state and prepares its candidate in separate storage. The common runner decides when an attempt is admitted, when completion becomes visible, and when a result can transfer. [Shared runner](../../src/nexome/simulation.rs) · [Rube controller](../../src/nexome/rube/controller.rs)

## Walk through a sketch solve

Suppose a sketch has an anchor at `(0, 0)` and a movable point at `(3, 4)`. A horizontal constraint should bring the movable point to `(3, 0)`. The caller gives a `ConstraintSolveSlot` exclusive access to the solver and hands the slot to a `CycleRunner`.

| Edge | Event | Movable point you can read from the solver |
| --- | --- | --- |
| 1 | The runner accepts a tagged command and the slot copies the starting positions into its candidate buffer. | `(3, 4)` |
| 2 | The first relaxation sweep moves the candidate. The measured residual for this sweep is 4, so the slot requests another sweep. | `(3, 4)` |
| 3 | The next sweep measures zero residual and reports completion. | `(3, 4)` |
| 4 | The caller has indicated it can accept a result. The controller transfers it and the slot writes the converged positions to the solver. | `(3, 0)` |

If the caller resets after edge 2, the next drain edge retires the candidate and the original point remains visible. From the Trellis repository root, run `cargo run --offline -- -t Fleck::SharedCycleConstraintSolve` with the repository Rust toolchain and dependencies installed. The test checks reset, retry, and agreement with a direct solve. In Fascia's Examples workspace, open **Reset and retry a sketch solve** to inspect the same controller waveform. [Solver](../../src/nexome/fleck/sketch_constraint.rs) · [Fleck tests](../../src/nexome/fleck/_tests.rs)

## Review findings

The original review described commit `5fe04a3`. By `93dcf4f`, the tree already routed failed completions into Rube, generated attempt tags, supported optional waveform capture, and drove Labyrinth's Rube command path through `CycleRunner`. Decoder training already had a cancellation-aware slot and `DiscardStaged`, and the Karst fabric loops cited in the original review already used Trellis traversal. [Labyrinth command path](../../src/nexome/labyrinth/cosim.rs) · [Decoder training slot](../../src/nexome/labyrinth/decoder.rs) · [Karst fabric](../../src/nexome/karst/fabric.rs)

| Finding | Resolution in this revision |
| --- | --- |
| A hard controller budget could reject an edge after the work slot had already consumed its completion. | Check the controller budget before polling work or advancing the companion. Cancellation and wall time are sampled again after the caller prepares the edge input. |
| Labyrinth's Heist command slot stored worker output in its published field during polling. | Keep a private candidate until `Publish` transfers it. Count a transfer on the edge where it occurred. |
| A decoder CUDA slot kept a host thread and an Atelier worker loop alive to wait on each projection. | The caller lends a `CudaOxideEngine` to `DecoderTokenSlot::Cuda`. The slot owns a prepared queue and polls Swarm's existing completion event. |
| The first Karst and decoder fixture demonstrated simultaneous stepping with independent inputs. | A second fixture validates a cross-die response before offering the decoder command. The caller owns this dependency and can replay the admission edge. |
| The companion trait had no error result and Zephyr had a separate edge implementation. | One fallible Zephyr edge serves both `StepLockstep` and `ICycleModel`. A guest step error prevents candidate publication and faults the runner. |
| The planar constraint solver exposed only a complete solve. | `ConstraintSolveSlot` runs one serial sweep per poll over private candidate positions. Reset, cancellation, non-finite arithmetic, and exhausted iteration budgets preserve the accepted points. |

## The common lifecycle

The caller owns the clock and drives a `CycleInput`. On each permitted edge, the runner polls eligible work, clocks Rube, steps the companion model, and acts on the controller's decision. The caller can hold an offer or result readiness low to model backpressure, which is the delay while one side is unable to proceed. It can also delay completion visibility to replay an asynchronous run at the same logical edges. The runner starts with one exclusively owned work slot and one companion model.

- **Admit.** Rube accepts an offer when the slot can submit. The runner assigns an attempt tag, skipping the reserved idle value when the counter wraps. A caller that supplies its own initial tag does so before the first edge.
- **Stage and poll.** The work slot owns the only writable candidate. `Poll` returns pending, success, or a recoverable attempt error. A cooperative CPU slot can do a bounded unit of computation during a poll. Device-backed slots query completion without waiting.
- **Transfer.** A success transfers the candidate only when the result is ready to be received. A failed completion transfers as a rejection and releases the candidate. A controller, submit, publish, or companion error faults the runner. Domain code remains responsible for any side effects it made before an error. For example, Zephyr samples its circuit before attempting the guest instruction.
- **Reset and drain.** A command reset clears the Rube result, requests early retirement of pending work where supported, and blocks admission until the old slot drains. The companion still gets clock edges. Its own state belongs to the domain. Dropping a pending CUDA slot drains its Swarm stream before freeing its staging memory.
- **Stop and inspect.** `RunUntil` separates logical edges from elapsed wall time. A loop budget or cancellation can pause a run between edges. Use `Reset` and drive drain edges to abandon the attempt, or drop the runner when ending the run. `WithBudget` bounds the controller itself, including any requested VCD trace of its digital signals. Once that hard budget is exhausted, drop the slot to finish cleanup. [Runner and contracts](../../src/nexome/simulation.rs) · [CUDA stream ownership](../../src/salvus/swarm/cuda_affine.rs)

Heist owns CPU worker scheduling. A scoped CPU kernel can take a `CpuOutputPartition`, which specifies the disjoint writable range and its global index base. The worker scope joins before a consumer can use the result. Swarm owns device buffers, streams, and completion events. The domain adapter chooses and owns its concrete execution path, so the control plane can use the same handshake for an inline CPU sweep, a scoped partition, or a device event. [CPU partition](../../src/salvus/flock/kernel.rs) · [Heist scoped execution](../../src/salvus/heist/scoped.rs) · [Swarm backend contract](../../src/salvus/swarm/backend.rs)

## How each domain plugs into the common controller

| Domain | Accepted state | Candidate or companion edge |
| --- | --- | --- |
| **Labyrinth** | Decoder parameters and optimizer cursor, or accepted tokens, logits, and cache prefix. | `DecoderBatchSlot` owns the staged CPU update. `DecoderTokenSlot` owns the next token and its scratch output, with optional prepared CUDA projection. [Training](../../src/nexome/labyrinth/decoder.rs) · [Token slot](../../src/nexome/labyrinth/decoder_cycle.rs) |
| **Rube and Karst** | Circuit signals and the fabric's queues and memory state. | Rube arbitrates transfer. `KarstFabric` advances as a companion, and the caller can wait for a verified response before issuing a dependent command. [Rube](../../src/nexome/rube/controller.rs) · [Karst and decoder fixture](../../src/nexome/labyrinth/_tests.rs) |
| **Zephyr and Crew** | The circuit, guest runtime, and Crew endpoints. | `ZephyrCosimHarness` borrows the hub and steps hardware, samples IRQ, then steps the runtime. The runtime's driver retains its existing Crew ownership. MMIO helper calls keep their current ordering. [Zephyr edge](../../src/nexome/zephyr/cosim.rs) |
| **Fleck** | Accepted planar sketch control points. | `ConstraintSolveSlot` owns candidate points and publishes only a successful solve. The direct `Solve` path shares the relaxation sweep and preserves its existing writeback behavior. [Constraint solver](../../src/nexome/fleck/sketch_constraint.rs) |

## Delivery and remaining milestones

**Karst input prefetch.** The test stores the token IDs for `t` and `r` at byte addresses `0x1000` and `0x1004`. Each returned word selects an embedding row in the decoder. Both schedules reproduce the accepted tokens and final CPU logits from feeding the whole sequence directly. Posting the second read after the first transfer takes 15 simulated edges. Posting it when the first token is admitted takes 13. The two saved edges overlap the next read with completion and transfer of the first token. These counts begin after memory setup. Run `cargo run --offline -- -t SharedCycleKarstTokenPrefetch -v 2` from the repository root to see the measured counts. [Read and projection fixture](../../src/nexome/labyrinth/_tests.rs) · [Token slot](../../src/nexome/labyrinth/decoder_cycle.rs)

| Milestone | Implementation and acceptance |
| --- | --- |
| **M-Sim 0 · Core hardening** | Completed and verified. `CycleRunner` cleans up active `Pending`/`Draining` work on companion `ICycleModel` errors (`CancelPending` + `Discard`), `DecoderTokenSlot` implements `Drop`, failed completions flow through `CommandController`, and CUDA/CPU replay fixtures pass. |
| **M-Sim 1 · Measured overlap** | Completed and verified. `PipelineRunner<A, B, M>` runs two Rube-controlled slots and one companion model (`SlotChannel` shared with `CycleRunner`). `KarstReadSlot` + `DecoderTokenSlot` (`PipelineKarstDecoderOverlapAndBackpressure`) reduces 3 cross-die tokens from `30` serial edges to `24` overlapped edges with exact token/logit/VCD/CUDA parity, downstream backpressure stall, and dual-slot reset + cursor rewind. `CorpusBatchPrepSlot` + `DecoderPreparedBatchSlot` (`PipelineHeistBatchPrepOverlap`) runs double-buffered Heist `Atelier` batch prep concurrently with training, enforces strict sequence ordering, verifies backpressure & mid-run reset parity (`Params`, `StepCount`, `Cursor`, `RngState`, `LastLoss`), and records 8-batch single-slot (`24` ticks, `954.7ms`) vs stalled+reset overlapped (`43` ticks, `1.114s`) measurements. [Pipeline runner](../../src/nexome/simulation.rs) · [Overlap fixtures](../../src/nexome/labyrinth/_tests.rs) |
| **M-Sim 2 · Device-resident decoder (Completed)** | Implemented full device-resident forward, KV cache inference, backward, and candidate SGD + atomic finiteness kernels on both `CudaOxide` (`decoder_kernels.cu`) and `Wgpu` (`decoder_kernels.wgsl`) via `CudaDecoderTrainingSession` / `WgpuDecoderTrainingSession` and `CudaDecoderInferenceSession` / `WgpuDecoderInferenceSession` with transactional candidate swap/discard and `IStagedWork` cycle slots (`CudaDecoderBatchSlot`, `WgpuDecoderBatchSlot`, `CudaDecoderTokenSlot`, `WgpuDecoderTokenSlot`). Verified per-op & multi-step parity (`<= 1.2e-7` params/grad, `<= 1.1e-6` logits) and KV-cache parity (`<= 8.34e-7` logits), cancellation/reset preservation, and 16 B/step DtoH telemetry (`B=8, T=32, D=64, L=2, steps=4`: CPU `4998.59 ms` vs WGPU `84.95 ms` vs CUDA `9.37 ms`). [Decoder GPU kernels](../../src/nexome/labyrinth/gpu_decoder.rs) · [Labyrinth milestones](labyrinth-implementation-plan.md#delivery-and-acceptance) |
| **M-Sim 3 · Assembly dynamics** | Start from the planar transactional solver. Define accepted rigid-body pose and joint state and demonstrate a fixed-step linkage under an RTL command. Verify divergence rollback and stabilization against a CPU reference. Choose parallel constraints only after establishing which writes are independent. [Geometry milestones](../geometry-viewer.md#remaining-milestones) |
| **M-Sim 4 · Firmware transactions and inspection** | Model a bounded MMIO or DMA transaction through the shared lifecycle, including guest order, disconnect, and backpressure. Build on the Fleck waveform example to expose cycle count, wall time, and bounded domain traces in Fascia. [Zephyr runtime design](../zephyr-vm-design.md) |

## Verification

From the repository root, use `cargo check --all-targets --offline`, `cargo clippy --all-targets --offline -- -D warnings`, and `cargo test --offline`. To run the Cove examples individually, pass `-t Labyrinth`, `-t Karst`, `-t Rube`, `-t Fleck`, or `-t Zephyr` to `cargo run --offline --`. Set `TRELLIS_GPU_TEST=1`, `TRELLIS_CUDA_TEST=1`, and `TRELLIS_NVRTC_TEST=1` to run WGPU and CUDA hardware parity and throughput benchmarks (`RTX 3060 Laptop GPU`, Driver API `13030`, Vulkan `Wgpu`). The replay compares accepted tokens, parameters, gradients, and logits and checks the simulated fabric trace independently of device timing. [Engineering directives](../../agents/AGENTS.md) · [Replay fixture](../../src/nexome/labyrinth/_tests.rs)
