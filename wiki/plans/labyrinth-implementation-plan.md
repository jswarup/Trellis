# Labyrinth neural simulation implementation plan

**Proposed on 2026-12-05.** This plan describes work for `src/nexome/labyrinth` and the eventual `trellis::labyrinth` library entry point. It extends the integrated roadmap’s affine neural-network workload into a local language model that Trellis can train, checkpoint, reload, and use to generate text. [Integrated evolution roadmap](remaining-implementation-roadmap.md#reference-model-workloads)

## Follow one training step

Imagine a model with two inputs, `2` and `1`. It multiplies them by weights `1` and `-1`, adds a bias of `0`, and applies ReLU, which replaces negative results with zero. The output is `1`. We want an output of `0`, so the training step measures the error, calculates how each weight contributed to it, and changes the weights and bias.

This is a hand-worked example for the first planned Cove fixture. With loss equal to half the squared error, the loss is `0.5`. The two weight gradients are `[2, 1]`, and the bias gradient is `1`. A stochastic gradient descent (SGD) update with learning rate `0.1` gives weights `[0.8, -1.1]` and bias `-0.1`. Running the same input again gives output `0.4` and loss `0.08`, up to floating-point rounding. A reviewer can follow every value from input to output and from the gradient back to the parameter that changes.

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

Use `TensorShape` from Fresco for the first shape contract. Reconstruct incoming dimensions through checked constructors during preparation, since the existing type also has a dimension setter. Start with contiguous row-major `f32` data, where the last dimension varies fastest. Fix supported batch and context bounds before allocation. Check dimensions, element counts, byte counts, and ranges against both Labyrinth and backend limits. A large tensor that exceeds the first addressable layout gets a preparation error. `TensorExpr` stores symbolic expression IDs. Use it and the compiled `f64` evaluator to check small expressions and gradients while Labyrinth operates on whole numeric tensors. [Fresco shape code](../../src/nexome/fresco/shape.rs) · [Symbolic tensors](../../src/nexome/fresco/tensor.rs) · [Fresco compiled differentiation](../../src/nexome/fresco/compiled.rs)

Build variable-length metadata in `Stash` where needed and seal prepared tables into `Buff`. Allocate persistent numeric storage and scratch as owned buffers during preparation. Use `Arr`, `MutArr`, and `USeg` for reads, writes, and traversal. Start with named scratch regions and reuse them once a following operation no longer needs their contents. Record the arena or device buffer, tensor shape, offset, and length for each binding. Expose run state through methods and give writable views to the operation that owns the write. [Silo](../modules/silo.md) · [Engineering directives](../../agents/AGENTS.md)

For CPU work, start with a serial reference kernel. A scoped kernel can then split a `CpuOutputPartition` by independent elements or complete output rows and keep each worker’s global offset. Reduce gradients or statistics with bounded worker-local scratch and a defined merge order. A worker count or reduction scheme can change floating-point rounding, so tests should distinguish replay on one configuration from numerical agreement across configurations. [Flock partition implementation](../../src/salvus/flock/kernel.rs) · [Heist scoped executor](../../src/salvus/heist/scoped.rs)

For device work, use Swarm’s backend-specific buffer ownership and dispatch contract. Review how the affine operation maps dimensions to buffer ranges before extending the standard operation descriptor. Add shape-dependent validation where the existing binding rules need it. Prepare reusable kernels and bindings outside the step loop, order dependent work on the backend, and synchronize at publication or readback. Keep weights and intermediates resident across operations and measure bytes transferred. A submitted write stays owned by the backend until completion even when the run is cancelled. Use the existing Symph operation and shader path, with Drove where the selected GPU path needs Rust-GPU artifacts. [Swarm descriptors](../../src/salvus/swarm/ops.rs) · [Swarm dispatch and synchronization](../../src/salvus/swarm/engine.rs) · [Symph](../modules/symph.md) · [Drove](../modules/drove.md)

## Define what a run publishes

### Training

1. Read the next batch and validate its shape, token IDs, and labels. Stage the cursor and any random choices made to select the batch.
2. Run forward, compute the loss, then traverse the prepared operations in reverse to compute gradients. Keep activations for the operations that need them and explicitly accumulate contributions where a tensor has multiple consumers. Clear reused gradient ranges before their next accumulation.
3. Reject nonfinite loss, gradients, or candidate parameter and optimizer values before publication. The reference CPU path may update the live buffers after all fallible work is over if the update is infallible. An execution path whose update can fail partway needs candidate state with a separate completion and publication point.
4. Publish the weights, optimizer state, cursor, random-number state, and completed step count as one accepted step. Report loss and valid-token count with the revision that produced them. If execution fails or cancellation wins before publication, the accepted state remains available and the uncommitted batch can be retried.

An evaluation pass borrows committed weights, uses its own scratch and data cursor, and reports metrics for that revision. It does not advance training state.

### Inference

1. **Prefill** processes the prompt to produce the scores for the next token and a key/value cache. The cache stores earlier attention inputs so generation can reuse them. Empty input starts from the start marker. Validate the prompt and its capacity before writing, and publish the prompt state when prefill completes.
2. **Generate one token** from the last accepted scores using a deterministic highest-score choice for the first fixture. Stage the new token, the cache entries for its position, and the next scores. Publish these together with the new position and any updated sampling state. A committed end marker stops generation. The context limit stops generation before a write outside the cache.
3. Cancel or retry at safe boundaries. Bytes written to an uncommitted cache region remain inaccessible to readers and can be reused after the backend releases them. The last accepted prefix, scores, and sampling state remain usable after a failed step.

### Budgets and inspection

A bounded training request specifies the maximum number of updates. A generation request specifies the maximum number of new tokens and an allowed context length. The run report carries request and model revision identity, work requested and completed, and a stop reason such as budget reached, end of input, end marker, context limit, cancellation, or failure. Label progress by the last committed step or token. Record backend and elapsed time separately from those counts. A trace has a configured capacity, a truncation indicator, and enough operation and range information to follow a step. Retain summaries by default so an enabled trace has a predictable memory cost. [Karst trace records](../../src/nexome/karst/fabric.rs) · [Heist cancellation token](../../src/salvus/heist/token.rs)

## Follow tokens through the first decoder

| Operation | Inputs and result |
| --- | --- |
| Embedding lookup | Map token IDs and positions to a dense activation with axes `[batch, sequence, model width]`. During training, repeated input IDs contribute to the same embedding gradient rows. |
| Causal attention | Project activations into query, key, and value tensors. For each position, compute attention over positions up to and including that position. Subtract the maximum eligible score before exponentiation when normalizing. Prefill fills the cache in sequence order, and generation appends one position per layer. |
| Feed-forward and residual operations | Apply normalization and per-position dense operations, with residual additions that carry each layer’s input into its output. Save the values the backward rules need in the training workspace. |
| Vocabulary projection and loss | Produce one score per vocabulary entry per position. Training uses a stable log-sum-exp calculation to score the expected next token. Prefill and incremental generation need next-token scores at the last accepted position. |

Validate that model width divides evenly into attention heads. Inventory the weights, saved activations, gradients, optimizer state, scratch, and cache separately when preparing a run. With one `f32` inference session, one layer, 32 positions, and total head width 32, key and value storage occupy `2 × 32 × 32 × 4 = 8,192` bytes before alignment or allocator overhead. Use the same sizing rule with checked arithmetic for every prepared model. For the first decoder, keep the operation order explicit in Labyrinth and use it to validate ranges and run backward traversal. Revisit a general tensor compiler once another concrete model needs it.

## Data and files

Start with a deterministic local corpus and byte tokenization. Split training and validation by document before constructing fixed-length input and target windows. Each target is the next token in the same document. Use a fixture with explicit sequence boundaries and no padding at first. Compute loss as the mean over label positions that contribute to the batch. Keep token IDs visible in diagnostics so generation checks can compare sequences directly. Shard can handle structured text formats when a dataset or tokenizer adapter requires parsing. [Shard](../modules/shard.md)

Use Flux for two versioned records with a shared tensor representation. A **model artifact** contains topology, tokenizer identity, precision and layout, parameter identities and values, and the weight revision. A **training checkpoint** also contains optimizer configuration and state, completed step, data identity and cursor, and the random-number state needed to replay the run. An inference run can start from either record’s accepted weights. Restore into staged storage, validate the schema and version, shapes, unique IDs, element counts and allocation limits, and publish only after validation succeeds. Save from a committed revision and exercise the write and replacement behavior on the supported platforms. The first fixture should fit within Flux’s existing limits. Larger models supply the evidence for streaming tensor payloads and sharded storage. [Flux file format](../formats/flux-file-format.md) · [Flux limits and file implementation](../../src/pedestel/flux/file.rs)

## Delivery and acceptance

The affine slice belongs to the roadmap’s reference workload stage, after the CPU-headless and compute acceptance gates. Use the existing CPU fixtures for preparatory experiments. Headless here means running without the desktop and GPU build dependencies. The current root build still invokes the Rust-GPU builder. The affine parity fixture should use the GPU profile when that profile is available. [Build-profile acceptance](remaining-implementation-roadmap.md#stage-4-give-consumers-independent-build-profiles) · [Root manifest](../../Cargo.toml) · [Shader build script](../../tools/build.rs)

| Milestone | Deliverable | Acceptance evidence |
| --- | --- | --- |
| 1. Affine step | Add the Nexome module and public export. Prepare one row-major `f32` affine layer with ReLU, squared loss, and SGD. Wire one Cove walkthrough through the normal library entry point. Validate the CPU implementation first, then add a Swarm accelerator forward path for the same fixture. | Match the hand calculation and Fresco’s scalar gradients. Check selected gradients with central finite differences away from the ReLU corner. Reject invalid dimensions and insufficient ranges before writing. Verify writes using guard values and an uneven worker split. Cancel before publication and retry from the same accepted state. Compare accelerators with declared absolute and relative tolerances and record which adapter ran. |
| 2. Small CPU decoder | Add token and position embeddings, one causal self-attention block, layer normalization, a feed-forward layer, and a vocabulary projection. Train with next-token cross-entropy and extend persistence to a resumable training checkpoint. | Check that changing a future token cannot affect earlier scores. Use a stable loss calculation and compare tiny forward and backward cases with independent references. Under a fixed seed and update budget, show that held-out loss beats uniform next-token prediction on the fixture. Verify that uninterrupted and resumed runs consume the same batches and reach the same state under the same CPU configuration. Replay includes weights, cursor, optimizer state, and step count. |
| 3. Cached CPU generation | Load the saved weights, prefill a prompt, and advance generation one token at a time through the same model. Start with one session and greedy generation. | At each accepted prefix, compare cached scores with a full-context forward pass. Check token identity across save and load, the end marker, the last valid cache position, and retry after cancellation or a failed append. |
| 4. Decoder device execution | Use a baseline profile to choose the first decoder kernels to accelerate. Connect them through Swarm and make host/device transfers and workspace ownership visible. Extend device training after the forward path passes model-level comparisons. | Compare per-operation outputs and full-model loss or scores to CPU within declared tolerances. For training, compare gradients and one accepted update. Check synchronization on cancellation or failure, then benchmark end to end with the same workload and record transfer volume and peak memory. |
| 5. Workbench, Python, and co-simulation | Run and inspect the same model lifecycle from Fascia Examples and the Python adapter. Use an operation trace from a decoder run to drive a bounded Karst experiment with stated compute and memory assumptions. | Browsing a workbench example runs no work. Run submits once, Stop returns the last accepted result, and superseded results stay out of the view. Rust and Python agree on model identity and output for matched inputs. The Karst experiment traces dependencies and buffer traffic and reports simulated cycles separately from observed device time. |

The first decoder fixture can use a context of 32 tokens, model width 32, two attention heads, and one block. These are proposed fixture settings. Keep positional embeddings learned and the output projection independent of the input embedding to keep parameter ownership visible. Start with SGD to prove updates and replay. Add an optimizer with running statistics when training measurements justify it, with a reference update and checkpoint replay case. Mixed precision, quantization, imported model formats, long contexts, distributed training, and request serving each need a workload that exposes the relevant limit and a reference result for verification.

## Run entry points and co-simulation

- **Cove and the local host.** Use the same library entry point for the small examples and a headless request. Put component cases in `labyrinth/_tests.rs` and register them with `jeeves_test!`. When the first cases exist, run `cargo run --offline -- -t Labyrinth` from the repository root with the pinned toolchain and cached dependencies. Look for a positive test count and zero failures. Run the GPU parity case with `TRELLIS_GPU_TEST=1` and a compatible adapter, and record when hardware verification is pending. [Cove walkthrough](../modules/cove.md) · [Roadmap verification](remaining-implementation-roadmap.md#verification-for-every-completed-work-package)
- **Fascia and Python.** Have Fascia submit jobs through Heist and display the returned loss, tokens, termination reason, and bounded trace. Inspecting a retained result operates on that result’s own revision. Expose the same model, checkpoint, and bounded run operations through the existing Python boundary. Keep ownership and copy behavior explicit when inputs or results cross into Python. [Fascia Examples plan](fascia-examples-workspace.md) · [Heist bridge](../../src/parvis/fascia/heist_bridge.rs) · [Python integration](../modules/python.md)
- **Karst, Rube, Crew, and Zephyr.** Start the first co-simulation experiment by replaying tensor operation dependencies and logical reads and writes in Karst. Use named buffer regions and measured or declared compute and transfer assumptions. Add a Rube circuit model when a specific accelerator design needs logic-level verification. Use Crew and Zephyr when a guest must exercise register access, dispatch, or completion through firmware. [Karst](../modules/karst.md) · [Rube](../modules/rube.md) · [Zephyr and Crew](../zephyr-vm-design.md)

## Evidence to collect before broadening the framework

Record preparation time and allocation separately from repeated step execution. For matched workloads and hardware, report training tokens per second, prompt prefill latency, time to first generated token, steady decode tokens per second, peak host and device memory, and bytes transferred. Include model and batch sizes, context, backend, worker count, build profile, and a repeated-run spread. A math change needs its numerical check even if it improves throughput.

Use the affine slice to review a single complete handoff. The review should identify who owns each input and writable range, how execution traverses it, where workers join, what completion makes visible, and where cancellation leaves the run. Apply the same questions to the decoder and heat-diffusion workload before extracting shared numerical contracts. Promote a contract when concrete consumers agree on layout, ownership, precision, and failure behavior. [Engineering review rules](../../agents/AGENTS.md) · [Reference model workloads](remaining-implementation-roadmap.md#reference-model-workloads)
