# Labyrinth neural simulation implementation plan

**Proposed on 2026-12-05.** The `trellis::labyrinth` library already runs a small affine layer on CPU, WGPU, and CUDA. This plan uses that layer to connect Labyrinth to Heist scheduling, Swarm device execution, and Rube control simulation before extending it into a local language model that Trellis can train, checkpoint, reload, and use to generate text. [Labyrinth module](../../src/nexome/labyrinth/mod.rs) · [Integrated evolution roadmap](remaining-implementation-roadmap.md#reference-model-workloads)

## Follow one training step

Imagine a model with two inputs, `2` and `1`. It multiplies them by weights `1` and `-1`, adds a bias of `0`, and applies ReLU, which replaces negative results with zero. The output is `1`. We want an output of `0`, so the training step measures the error, calculates how each weight contributed to it, and changes the weights and bias.

This is the hand calculation for the existing Cove fixture. With loss equal to half the squared error, the loss is `0.5`. The two weight gradients are `[2, 1]`, and the bias gradient is `1`. A stochastic gradient descent (SGD) update with learning rate `0.1` gives weights `[0.8, -1.1]` and bias `-0.1`. Running the same input again gives output `0.4` and loss `0.08`, up to floating-point rounding. The proposed integration fixture starts with the forward pass and carries the original output `1.0` through a modeled command and completion. [Affine Cove walkthrough](../../src/nexome/labyrinth/_tests.rs)

That is the first Labyrinth simulation step. A training run advances when an optimizer update is accepted. An inference run advances when a generated token and its session state are accepted. A **token** is a numbered input or output unit. The first language-model fixture uses one token per byte, plus explicit start and end markers. Like a Rube circuit or a Karst fabric, each run has a prepared model, an owner for changing state, a bounded step, and an inspectable result. Each domain defines what its step advances. [Trellis glossary](../glossary.md) · [Simulation contracts](remaining-implementation-roadmap.md#stage-3-reuse-proven-model-contracts)

## Model, memory, and execution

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

| Owner | What it holds | How callers get access |
| --- | --- | --- |
| Prepared model | Ordered tensor operations, stable parameter and tensor IDs, validated shapes, and buffer and scratch requirements | Read-only after preparation. Training and inference use the same layer definitions and forward rules, with separate schedules for the work each mode requires. |
| Training run | Current weights, optimizer state, activations saved for the backward pass, gradients, scratch, data cursor, and random-number state | A step borrows the run exclusively. Evaluation reads a committed revision. A longer-lived inference job can own or borrow a published snapshot with a lifetime independent of the next update. |
| Inference run | One fixed weight revision, session position, sampling state, output history, and key/value cache | The run owns the writable cache. An operation sees only the accepted prefix and the region it may fill. The caller sees tokens and metadata after publication. |
| Backend execution | CPU views or device-owned buffers, compiled kernels, and outstanding work | Each operation names the input and output ranges it uses. CPU results become usable after workers join. Device results become usable at the required synchronization or readback boundary. |

Use `TensorShape` from Fresco for the first shape contract. Reconstruct incoming dimensions through checked constructors during preparation, since `TensorShape::SetDim` bypasses validation. Because `TensorShape::FromArr` checks element-count `u32` overflow while `TotalElements` saturates and neither checks byte size, preparation must also verify `elements * 4` (`checked_mul`) against `u32::MAX` (for `Arr`, `MutArr`, and `USeg` indexing) and backend storage buffer limits. Start with contiguous row-major `f32` data, where the last dimension varies fastest, and fix supported batch and context bounds before allocation. `TensorExpr` stores symbolic expression IDs; use it and the compiled `f64` evaluator to check small expressions and gradients while Labyrinth operates on whole numeric tensors. [Fresco shape code](../../src/nexome/fresco/shape.rs) · [Symbolic tensors](../../src/nexome/fresco/tensor.rs) · [Fresco compiled differentiation](../../src/nexome/fresco/compiled.rs)

Build variable-length metadata in `Stash`, seal prepared tables into `Buff`, and prefer sorted arrays over `HashMap` and `u32::MAX` sentinels over `Option<u32>`. Keep `src/nexome/labyrinth` free of `parvis` dependencies so it works in a CPU-headless build. Allocate persistent numeric storage and scratch as owned buffers during preparation, and use `Arr`, `MutArr`, and `USeg` for reads, writes, and traversal. Start with named scratch regions and reuse them once a following operation no longer needs their contents. Record the arena or device buffer, tensor shape, offset, and length for each binding. Expose run state through methods and give writable views to the operation that owns the write. [Silo](../modules/silo.md) · [Engineering directives](../../agents/AGENTS.md)

For CPU work, start with a serial reference kernel. A scoped kernel can then split a `CpuOutputPartition` by independent elements or complete output rows and keep each worker’s global offset. For embedding scatter-add and shared-weight gradient accumulations—where partitioning over `(batch, sequence)` would cause write conflicts—partition the reduction over output or parameter rows (`vocab_size` or output width) so each worker writes a disjoint `CpuOutputPartition` with bounded scratch and a deterministic merge order. A worker count or reduction scheme can change floating-point rounding, so tests should distinguish replay on one configuration from numerical agreement across configurations. [Flock partition implementation](../../src/salvus/flock/kernel.rs) · [Heist scoped executor](../../src/salvus/heist/scoped.rs)

For device work, use Swarm’s backend-specific buffer ownership and dispatch contract. As of 2026-12-05, Swarm provides `WgpuComputeEngine` for WGSL and SPIR-V and `CudaOxideEngine` for CUDA driver execution of PTX, with NVRTC available to compile CUDA C++ at runtime. Standard operation descriptors validate linear invocation prefixes from byte zero. The current Labyrinth GPU sessions allocate one device buffer per tensor or scratch region and validate the affine dimensions during preparation. [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [WGPU backend](../../src/salvus/swarm/wgpu_engine.rs) · [CUDA backend](../../src/salvus/swarm/cuda_engine.rs) · [Labyrinth GPU sessions](../../src/nexome/labyrinth/gpu.rs)

`WgpuAffineSession` compiles the WGSL kernel and uses `WgpuPreparedDispatch` to retain its bindings and workgroup geometry. `CudaAffineSession` delegates argument preparation and completion to Swarm’s `CudaPreparedAffine`. A prepared binding must be rebuilt when its shape, dispatch geometry, or buffer identity changes. [Labyrinth GPU sessions](../../src/nexome/labyrinth/gpu.rs) · [Swarm CUDA affine workspace](../../src/salvus/swarm/cuda_affine.rs)

Target WGSL and PTX for the first affine and decoder GPU kernels. The Drove lookup currently supplies SPIR-V for `Double`, and the build script requires a single SPIR-V module. Keep weights and intermediates resident across operations. The CUDA affine workspace retains its buffers across cancellation and timeout until completion or resource teardown. [Drove SPIR-V lookup](../../src/salvus/drove/compute.rs) · [Shader build script](../../tools/build.rs) · [CUDA affine resource ownership](../../src/salvus/swarm/cuda_affine.rs)

## Define what a run publishes

### Training

1. Read the next batch and validate its shape, token IDs, and labels. Stage the cursor and any random choices made to select the batch.
2. Run forward, compute the loss, then traverse the prepared operations in reverse to compute gradients. Keep activations for the operations that need them and explicitly accumulate contributions where a tensor has multiple consumers. Clear reused gradient ranges before their next accumulation.
3. Reject nonfinite loss, gradients, or candidate parameter and optimizer values before publication. Because `w - lr * grad` can itself overflow `f32` to `Inf` or `NaN` even when inputs are finite, stage candidate parameter and optimizer updates (for example via double-buffered weights or a pre-write finiteness/overflow check on every candidate element) before mutating live buffers so a rejected step never leaves accepted weights partially modified.
4. Publish the weights, optimizer state, cursor, deterministic random-number state, and completed step count as one accepted step. Report the evaluated weight revision with loss and valid-token count, and the published weight revision with the accepted update. In the hand calculation, the first step reports loss `0.5` for revision `0` and publishes revision `1`. If execution fails or cancellation wins before publication, the accepted state remains available and the uncommitted batch can be retried.

An evaluation pass borrows committed weights, uses its own scratch and data cursor, and reports metrics for that revision. It does not advance training state.

### Inference

1. **Prefill** processes the prompt to produce the scores for the next token and a key/value cache. The cache stores earlier attention inputs so generation can reuse them. Empty input starts from the start marker. Validate the prompt and its capacity before writing, and publish the prompt state when prefill completes.
2. **Generate one token** from the last accepted scores using deterministic greedy selection (highest score, breaking ties toward the lowest token ID) for the first fixture. Stage the new token, the cache entries for its position, and the next scores. Publish these together with the new position and any updated sampling state. A committed end marker stops generation. The context limit stops generation before a write outside the cache.
3. Cancel or retry at safe boundaries. Bytes written to an uncommitted cache region remain inaccessible to readers and can be reused after the backend releases them. The last accepted prefix, scores, and sampling state remain usable after a failed step.

### Budgets and inspection

A bounded training request specifies the maximum number of updates. A generation request specifies the maximum number of new tokens and an allowed context length. The run report carries request and model revision identity, work requested and completed, and a stop reason such as budget reached, end of input, end marker, context limit, cancellation, or failure. Label progress by the last committed step or token. Record backend and elapsed time separately from those counts. A trace has a configured capacity, a truncation indicator, and enough operation and range information to follow a step. Retain summaries by default so an enabled trace has a predictable memory cost. [Karst trace records](../../src/nexome/karst/fabric.rs) · [Heist cancellation token](../../src/salvus/heist/token.rs)

## Follow tokens through the first decoder

| Operation | Inputs and result |
| --- | --- |
| Embedding lookup | Map token IDs and positions to a dense activation with axes `[batch, sequence, model width]`. During training, repeated input IDs contribute to the same embedding gradient rows. |
| Causal attention | Project activations into query, key, and value tensors. For each position, compute attention only over eligible positions `0..=pos`, subtracting the maximum score over `0..=pos` before exponentiation (avoiding `-inf` arithmetic and `NaN` propagation). Prefill fills the cache in sequence order, and generation appends one position per layer. |
| Feed-forward and residual operations | Apply pre-norm `LayerNorm` (mean and variance over model width with `eps = 1e-5`, learned scale and shift) before attention and before the two-layer feed-forward block (ReLU activation, matching the affine fixture, and `4×` inner width `128`), with residual additions carrying each sublayer's input into its output and a final `LayerNorm` before vocabulary projection. Save the values the backward rules need in the training workspace. |
| Vocabulary projection and loss | Produce one score per vocabulary entry per position. Training uses a stable log-sum-exp calculation to score the expected next token. Prefill and incremental generation need next-token scores at the last accepted position. |

Validate that model width divides evenly into attention heads. Inventory the weights, saved activations, gradients, optimizer state, scratch, and cache separately when preparing a run. With one `f32` inference session, one layer, 32 positions, and total head width 32, key and value storage occupy `2 × 32 × 32 × 4 = 8,192` bytes before alignment or allocator overhead. Use the same sizing rule with checked arithmetic for every prepared model. For the first decoder, keep the operation order explicit in Labyrinth and use it to validate ranges and run backward traversal. Revisit a general tensor compiler once another concrete model needs it.

## Data and files

Start with a deterministic local corpus and byte tokenization. The vocabulary has 256 byte tokens and two markers for the start and end of a document. Split training and validation by document before constructing windows. Give each framed fixture document at least `context + 1` tokens. A window takes `context` consecutive inputs from one document and the same number of targets shifted by one token. All positions in these rectangular batches contribute to the mean loss. Keep token IDs visible in diagnostics so generation checks can compare sequences directly. [Shard](../modules/shard.md)

If a later corpus needs several documents packed into one window, mask attention across document boundaries, reset positions at each document start, and exclude targets that would cross a boundary. Reject an all-ignored batch before an optimizer update. Verify that each packed document produces the same scores as when evaluated on its own.

Use Flux for two versioned records with a shared tensor representation. A **model artifact** contains topology, tokenizer identity, precision and layout, parameter identities and values, and the weight revision. A **training checkpoint** also contains optimizer configuration and state, completed step, data identity, cursor, and deterministic random-number state needed to replay the run. Checkpoints from corpus training carry a stable fingerprint of the ordered document splits and context length. Resume validates that fingerprint and the saved cursor before training. Older checkpoints and checkpoints written from caller-supplied batches carry the caller’s dataset label and bind to a corpus on the first accepted corpus update. An inference run can start from either record’s accepted weights. [Corpus and checkpoint schema](../../src/nexome/labyrinth/checkpoint.rs)

For the first decoder, store each tensor’s values in row-major order as an array of Flux `F64` scalars in a binary `.flx` file. Every finite `f32` value widens exactly to `f64`, and Flux handles the on-disk numeric encoding. Verify the expected scalar count, finiteness, and `f32` range before narrowing into staged tensor storage. Flux applies a decoding budget to its own storage. Labyrinth separately checks the planned parameter, metadata, and workspace footprint before allocating a decoder. Save from a committed revision and exercise file replacement on the supported platforms. If later workloads outgrow scalar arrays, define a versioned binary tensor representation with an explicit byte order and validated lengths. [Flux file format](../formats/flux-file-format.md) · [Decoder preparation](../../src/nexome/labyrinth/decoder.rs)

## Delivery and acceptance

As of 2026-12-06, milestones 1a, 1b, and 2 run through the current bundled build. The CPU-headless profile and independent GPU profile have separate acceptance gates. Use the same fixtures to verify those profiles when they are available. Cached CPU generation is the next Labyrinth milestone. [Labyrinth tests](../../src/nexome/labyrinth/_tests.rs) · [Build-profile acceptance](remaining-implementation-roadmap.md#stage-4-give-consumers-independent-build-profiles)

| Milestone | Deliverable | Acceptance evidence |
| --- | --- | --- |
| 1a. Affine step | Add the Nexome module and public export. Prepare one row-major `f32` affine layer with ReLU, squared loss, and SGD. Wire one Cove walkthrough through the normal library entry point. Validate the CPU implementation first, then add a prepared Swarm accelerator forward path for the same fixture. | Match the hand calculation and Fresco’s scalar gradients. Check selected gradients with central finite differences away from the ReLU corner. Reject invalid dimensions and insufficient ranges before writing. Verify CPU writes using guard values and an uneven worker split. Cancel before publication and retry from the same accepted state. On a compatible adapter, reject an invalid GPU binding during preparation, reuse a valid prepared dispatch, and compare its outputs with the CPU under declared tolerances. |
| 1b. Rube-controlled affine execution | Run the same prepared affine command directly on CPU, through Heist and CudaOxide, and through Rube co-simulation using the Heist submission path. Use a CPU responder for deterministic replay and a CUDA responder for hardware verification. | Compare accepted output against `1.0` with declared tolerances. Record one controller acceptance, one backend submission, and one publication on the Rube/CUDA success path. Verify backpressure, cancellation, reset, timeout, and stale completion handling before moving the handoff into the decoder. |
| 2. Small CPU decoder | Add token and position embeddings, one causal self-attention block, layer normalization, a feed-forward layer, and a vocabulary projection. Train with next-token cross-entropy and extend persistence to a resumable training checkpoint. | Verify that windows stay within one document and targets are shifted by one token. Check that changing a future token cannot affect earlier scores, and compare tiny forward and backward cases with independent references. Under a fixed seed and update budget, show that held-out loss beats uniform next-token prediction. Round-trip the Flux scalar tensors, reject a malformed tensor without publishing it, and verify that checkpoint replay matches uninterrupted training on the same CPU configuration. |
| 3. Cached CPU generation | Load the saved weights, prefill a prompt, and advance generation one token at a time through the same model. Start with one session and greedy generation. | At each accepted prefix, compare cached scores with a full-context forward pass within declared `f32` absolute and relative tolerances (accounting for summation order). Check token identity across save and load, the end marker, the last valid cache position, and retry after cancellation or a failed append. |
| 4. Decoder device execution | Extend the Milestone 1b command and completion contract to prepared decoder operations. Use measurements to choose the first kernels to accelerate. Extend device training after the forward path passes model-level comparisons. | Compare per-operation outputs and full-model loss or scores to CPU within declared tolerances. For training, compare gradients and one accepted update. Verify cancellation with resident buffers and compare end-to-end throughput, transfer volume, and peak memory on the same workload. |
| 5. Workbench, Python, and fabric co-simulation | Run and inspect the same model lifecycle from Fascia Examples and the Python adapter. Show the Rube controller trace for a selected run. Use decoder operation traces to drive a bounded Karst experiment with stated compute and memory assumptions. | Browsing a workbench example runs no work. Run submits once, Stop returns the last accepted result, and superseded results stay out of the view. Rust and Python agree on model identity and output for matched inputs. The Karst experiment reports fabric cycles alongside separately measured device time. |

The first decoder fixture uses a context of 32 tokens, model width 32, two attention heads (head width 16), one block, pre-norm `LayerNorm` (`eps = 1e-5`), ReLU feed-forward inner width 128, explicit linear biases, and no dropout. These are proposed fixture settings. Keep positional embeddings learned and the output projection independent of the input embedding to keep parameter ownership visible. Start with SGD to prove updates and replay. Add an optimizer with running statistics when training measurements justify it, with a reference update and checkpoint replay case. Mixed precision, quantization, imported model formats, long contexts, distributed training, and request serving each need a workload that exposes the relevant limit and a reference result for verification.

## Integrate the affine workload with CudaOxide, Heist, and Rube

Submit the input `[2, 1]` with the original weights and bias from the walkthrough. In co-simulation, Rube decides when the modeled controller accepts the command. Heist hands that command to Swarm, and CudaOxide computes `1.0`. Heist feeds the completed command back to the modeled controller. Labyrinth can publish `1.0` once the controller offers the result and the receiving run accepts it. Use the same affine preparation and numeric reference in the direct CPU, Heist/CUDA, and Rube co-simulation cases.

`AffineCommand::Run` is the first in-process entry point. It accepts one owned command, a logical tick budget, a wall-time budget, and a cancellation token. `RubeCpu` runs the controller with a CPU responder and `RubeCuda` uses the same controller with the real device job. The caller receives the bounded waveform and the accepted result. This call joins its Heist job before returning. The wall-time budget stops further publication, and device cleanup can extend elapsed time. [Labyrinth co-simulation](../../src/nexome/labyrinth/cosim.rs)

```mermaid
flowchart LR
    Model[Labyrinth prepared affine command] -->|Offer command in co-simulation| Controller[Rube controller]
    Model -->|Submit directly| Job[Heist owning job]
    Controller -->|Command accepted| Job
    Job -->|Submit validated bindings| Device[Swarm CudaOxide]
    Device -->|Device completion| Job
    Job -->|Present completion in co-simulation| Controller
    Job -->|Return direct result| Publish[Labyrinth accepts result]
    Controller -->|Result transferred| Publish
    Controller --> Waveform[Rube waveform]
```

### Who owns the handoff

| Owner | Data it controls | Point of handoff |
| --- | --- | --- |
| **Labyrinth run** | Immutable model revision, affine dimensions, tensor IDs, and the accepted result. The request identifies the run, step, operation, and attempt. | Moves the prepared batch into the owning job and reserves one writable output region. Matches a completion to the active attempt before making the result visible. |
| **Heist job** | One admitted command, its cancellation state, and the outstanding submission. Start with one owning job and one in-flight slot per session. | Takes the validated request, submits once, and returns completion through the same bounded run interface used by direct execution. |
| **Swarm and CudaOxide** | CUDA context, prepared kernel and arguments, input and output bindings, and device completion state. | Reports completion only after the output is safe for the next consumer. Retains kernel and buffer ownership through completion, including after cancellation or an expired wait. |
| **Rube controller and bridge** | Simulated clock, handshake state, command tag, completion status, and a bounded waveform. The bridge keeps the mapping from port tags to host attempts. | Samples acceptance at a defined clock edge and presents the matching completion at a later clock boundary. Tensor storage stays with Labyrinth and Swarm. |

### Prepare and submit CUDA work through Swarm

Start with the built-in affine operation and its four bindings. For a batch of `B` rows, input width `I`, and output width `O`, input is `[B, I]`, weights are `[O, I]`, bias is `[O]`, and output is `[B, O]`. Record each buffer identity, shape, access mode, byte offset, and byte length. The first fixture uses whole buffers and offset zero. Validate the checked element and byte counts, initialized inputs, writable output, incompatible aliases, device ownership, and launch limits before submission. Use the same dimensions to generate CUDA arguments. When a binding changes, validate the new binding before reuse. [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [Labyrinth tensor descriptors](../../src/nexome/labyrinth/tensor.rs)

Keep the typed affine launch in Swarm. Seal the built-in kernel’s parameter contract during preparation. Give custom kernels an explicit argument and lifetime contract at the unsafe FFI boundary. Save and restore the caller’s CUDA context during backend calls and resource cleanup. Resolve driver and optional NVRTC libraries from trusted locations, and check the supported driver and device baseline for the bundled PTX. The affine fixture uses the bundled kernel. NVRTC compilation has its own verification case. [CUDA driver loading and execution](../../src/salvus/swarm/cuda_engine.rs)

Queue input upload, the affine kernel, and output readback in order on one stream. Use a completion event for the submitted work, including any transfer required before CPU publication. Give the outstanding submission ownership of its writable range and retain the buffers until Swarm confirms completion. A wait limit can end the request while the submission is still outstanding. The device owner keeps draining it or retires failed resources before making the slot available again. [Current Swarm backend contract](../../src/salvus/swarm/backend.rs) · [Current CUDA affine session](../../src/nexome/labyrinth/gpu.rs)

### Schedule the command and completion in Heist

Use `Atelier` and `ChorePlacement::Require` for the first device owner when calls need to stay on a designated worker. `PriorityScheduler` can queue independent preparation work, including input loading, and workers may steal those jobs. Move host staging storage into any job that can outlive the caller, and lend Silo views only within that owner’s scope. Reserve the single slot before admitting a command. A full slot applies backpressure until the pending operation has finished and its result has been accepted or discarded. Keep the first workspace and staging storage bounded. [Heist placement](../../src/salvus/heist/placement.rs) · [Priority scheduler](../../src/salvus/heist/scheduler.rs) · [Heist job submission](../../src/salvus/heist/maestro.rs)

Check the request token before submission and again at publication. Before submission, cancellation can release the reservation. After submission, cancellation prevents further work for that request and suppresses its result. The completion and cleanup path still runs, even if Heist skips a cancelled job’s normal body. Keep the job terminal result distinct from workspace availability. The run can report cancellation or timeout while Swarm still owns the outstanding ranges. A retry waits for a reusable workspace and receives a new attempt identity. [Heist job cancellation](../../src/salvus/heist/scheduler.rs) · [Cancellation token](../../src/salvus/heist/token.rs)

### Clock the Rube controller

Build a small `SimEngine` controller with one command slot, a command ready/valid handshake, a completion input, a result ready/valid handshake, and reset. Keep the bridge in the Labyrinth co-simulation fixture and use Rube’s existing port and clock APIs. With ready/valid, a transfer happens at the sampling edge when the sender offers a value and the receiver can take it. The command tag stays stable while the command waits. The result tag and status stay stable until the receiver accepts them. The bridge maps these small port values to the host attempt and drives a completion into Rube only when it matches the active command and reset generation. Use a bounded trace for the host command and the Rube waveform for signal changes. [Rube stepping](../../src/nexome/rube/engine.rs) · [Rube waveform writer](../../src/nexome/rube/vcd.rs) · [Zephyr lockstep example](../../src/nexome/zephyr/cosim.rs)

| Sampling edge in the hand-worked fixture | Controller and job state | What the caller can observe |
| --- | --- | --- |
| 1 | Command is offered while the slot is unavailable. | The command is held and submission count is `0`. |
| 2 | Command valid and command ready are both asserted. | Rube accepts the tag and Heist submits once. |
| 3 | The matching completion is presented. | Rube advances to a pending result for the tag. The receiver still holds result ready low. |
| 4 | Result valid remains asserted while result ready is low. | The tag and status are stable and the output remains unpublished. |
| 5 | Result valid and result ready are both asserted. | Labyrinth accepts `1.0` and returns the slot. |

Drive inputs and sample the transfer signals at documented clock phases. Bound both modeled clock ticks and the settling work within each phase. Check stability and known control values before accepting a transfer. Rube’s `Settle` returns the number of cycles it ran, so check pending edges when the limit is reached before sampling. Reset advances the bridge’s generation, clears the controller state, and invalidates the old result. An older device completion still releases its resources through Swarm and never publishes into the new generation. [Rube settle implementation](../../src/nexome/rube/engine.rs) · [Pending edge check](../../src/nexome/rube/trigger.rs)

Run the same bridge with a CPU responder and scripted completion edges for deterministic replay. In the hardware case, present the CUDA completion at the next eligible simulation boundary. The harness may pause logical time while waiting for its only external completion. Track wall-clock wait separately from modeled clocks and settle cycles. Compare transition ordering, identities, and numeric results between the two runs. Report simulated timing as a property of the controller and replay inputs. [Rube simulation](../modules/rube.md) · [Roadmap simulation contracts](remaining-implementation-roadmap.md#stage-3-reuse-proven-model-contracts)

### Accept the integration in Cove

1. Use the same affine input and model revision for direct CPU execution, direct Heist/CUDA execution, and Rube-controlled execution. Check `1.0` within the declared tolerance. Replay the Rube protocol with a CPU responder as part of the ordinary suite. Run the live Rube/CUDA case on a compatible adapter.
2. Assert one accepted command, one submission, one matched completion, and one publication on the success path. Stall both command and result reception and check that the tag remains stable. Confirm a second command cannot take the active workspace slot.
3. Cover cancellation before submission, cancellation while the device owns the write range, and cancellation after completion but before publication. Inject a late and a duplicate completion, a submission failure, and a reset with work outstanding. Check that the last accepted result survives each rejected attempt and that every pending slot is released only when safe. Run an independent Heist job while a device submission is outstanding to exercise the scheduling handoff.
4. Check that an invalid tensor binding fails before dispatch. Force a short wait budget in the responder and verify that the completion path still drains. Reproduce the expected controller trace under deterministic replay. Record CUDA adapter and driver, accepted output, counts, stop reason, simulated cycles, and elapsed time for the hardware run.

## Scale the same execution path

- **Keep decoder state resident.** Extend the prepared affine command to the ordered operations for one decoder step. Keep weights, optimizer state, activations, gradients, and the key/value cache in Swarm buffers across operations. Submit dependent kernels in order and request completion at the point Labyrinth publishes an update or a token. Measure host/device traffic and copy back the result and diagnostics that consumers need.
- **Overlap host preparation with execution.** Once the single-slot handoff passes, let Heist prepare the next batch in separately owned staging storage while the active batch runs. Add a second slot only when it improves measured throughput. Bound queue depth and exercise backpressure and cancellation at both slots. Use `ScopedExecutor` and `CpuOutputPartition` for the CPU numerical path. [Scoped executor](../../src/salvus/heist/scoped.rs) · [Flock partition ownership](../../src/salvus/flock/kernel.rs)
- **Grow device storage and kernels with measurements.** Use more buffers or checked `u64` device byte ranges when a workload exceeds the initial per-tensor layout. Keep individual Silo host views within their supported range. Track scratch lifetime and writable overlap before reusing arena ranges. Profile matrix multiplication and attention before choosing tiled kernels, fusion, or a library implementation. Keep the affine kernel as a readable reference. [Tensor byte limits](../../src/nexome/labyrinth/tensor.rs)
- **Extend the modeled hardware as it becomes concrete.** Use Labyrinth outputs to verify a custom circuit, such as a fixed-point multiply-accumulate tile, against its declared precision. Treat GPU execution of Rube `FastWarp` as a separate experiment. Compare CPU and device traces for the same circuits and include setup, transfers, settle behavior, and end-to-end elapsed time before setting a workload threshold. [Rube execution](../../src/nexome/rube/engine.rs) · [Rube trigger storage](../../src/nexome/rube/trigger.rs)

## Run entry points and co-simulation

- **Cove and the local host.** Use the same library entry point for the small examples and a headless request. Put component cases in `labyrinth/_tests.rs` and register them with `jeeves_test!`. Run `cargo run --offline -- -t Labyrinth` from the repository root with the pinned toolchain and cached dependencies. Look for a positive test count and zero failures. Set `TRELLIS_GPU_TEST=1` for WGPU, `TRELLIS_CUDA_TEST=1` for CUDA, and `TRELLIS_NVRTC_TEST=1` for the optional Swarm runtime compiler fixture. The bundled affine PTX targets compute capability 7.5 or newer and requires a CUDA 13.3-capable driver. Record which hardware checks ran. [Cove walkthrough](../modules/cove.md) · [Roadmap verification](remaining-implementation-roadmap.md#verification-for-every-completed-work-package)
- **Fascia and Python.** Have Fascia submit jobs through Heist and display the returned loss, tokens, termination reason, and bounded trace. Inspecting a retained result operates on that result’s own revision. Expose the same model, checkpoint, and bounded run operations through the existing Python boundary. Keep ownership and copy behavior explicit when inputs or results cross into Python. [Fascia Examples plan](fascia-examples-workspace.md) · [Heist bridge](../../src/parvis/fascia/heist_bridge.rs) · [Python integration](../modules/python.md)
- **Karst, Crew, and Zephyr.** Use the accepted Rube controller protocol to define the command and completion boundaries for a later Karst fabric experiment. Replay the tensor operation dependencies and logical reads and writes using named buffer regions and stated compute and transfer assumptions. Use Crew and Zephyr when a guest must exercise register access, dispatch, or completion through firmware. [Karst](../modules/karst.md) · [Zephyr and Crew](../zephyr-vm-design.md)

## Evidence to collect before broadening the framework

Record preparation time and allocation separately from repeated step execution. For matched workloads and hardware, report training tokens per second, prompt prefill latency, time to first generated token, steady decode tokens per second, peak host and device memory, and bytes transferred. Include model and batch sizes, context, backend, worker count, build profile, and a repeated-run spread. A math change needs its numerical check even if it improves throughput.

Use the affine slice to review a single complete handoff. The review should identify who owns each input and writable range, how execution traverses it, where workers join, what completion makes visible, and where cancellation leaves the run. Apply the same questions to the decoder and heat-diffusion workload before extracting shared numerical contracts. Promote a contract when concrete consumers agree on layout, ownership, precision, and failure behavior. [Engineering review rules](../../agents/AGENTS.md) · [Reference model workloads](remaining-implementation-roadmap.md#reference-model-workloads)
