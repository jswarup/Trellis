# Unified simulation code reference

To trace the letter `t` from memory into the decoder, start with `PipelineRunner::Step`. Follow the upstream slot’s `Publish`, the caller’s handoff, then the downstream slot’s `Submit` on a later edge. The [three-letter walkthrough](unified-simulation.md) shows the same sequence from the caller’s perspective.

In Rust, the class-like components here are **structs**. A struct holds data, an `impl` block supplies its methods, a **trait** defines behavior several types can implement, and an **enum** names the possible states or outcomes. For the repository-wide index covering all 20 modules, see the [Trellis Project Reference](project-reference.md).

## Source files

| File | Types and responsibility |
| --- | --- |
| [rube/mod.rs](../src/atrium/rube/mod.rs) | Public entry point. Callers can import the runners, traits, and command types from `trellis::rube`. |
| [rube/cycle.rs](../src/atrium/rube/cycle.rs) | `CycleRunner` and `PipelineRunner` own the slots and companion. `IStagedWork` and `ICycleModel` connect domain implementations to the clock. `OrderedHandoffQueue` owns batches between producer and consumer. |
| [rube/controller.rs](../src/atrium/rube/controller.rs) | Internal `CommandController` models one tagged command handshake. `ControllerDrive` carries the input signals. `ControllerEdge` records admission, result status and transfer. |
| [rube/command.rs](../src/atrium/rube/command.rs) | One-shot dispatch. `RunDispatchedCommand` selects direct execution, a Heist worker, or a Rube-controlled worker via `CommandDispatch`. It accepts a `CommandBudget` and returns a `CommandReport` with outcome, counters, elapsed time and waveform. |

## Trait methods

| Method | When it runs and what it owns |
| --- | --- |
| `IStagedWork::CanSubmit` | Checks whether the slot can accept a command with its current input and storage. The runner samples it before admission. |
| `IStagedWork::Submit` | Starts the admitted command with exclusive access to the slot. A decoder can write scratch data while the caller continues to see the previous accepted result. |
| `IStagedWork::Poll` | Checks progress without waiting for a worker or device. Returns `PollStatus::Pending`, `CompletedOk`, or `CompletedErr(error)`. A completed candidate stays in the slot until transfer or discard. |
| `IStagedWork::CancelPending` | Requests early retirement. The default does nothing. During reset the runner continues polling until the slot can safely discard its work. |
| `IStagedWork::Publish` | Applies a successful transfer. The decoder appends a token, a hinge accepts a new pose, or a guest read consumes a queued byte. |
| `IStagedWork::Discard` | Releases the unpublished candidate. A terminal fault can call this while device work is pending, so the slot must retire that submission before reusing its storage. |
| `ICycleModel::AdvanceCycle` | Advances the companion once after the controllers tick and before the slots apply their decisions. A companion error faults the runner. |
| `ICommandProtocolError::FromProtocol` | Converts a command-protocol diagnostic into the domain’s error type for one-shot dispatch. |

## Runner methods and return types

| Operation | Single slot | Two-slot pipeline |
| --- | --- | --- |
| Construct | `CycleRunner::New(work, model)` takes ownership. `WithTrace` enables waveform capture. | `PipelineRunner::New(upstream, downstream, model)` takes both slots. Both runner types offer `WithBudget` for a hard edge limit and optional tracing. |
| Drive one edge | `Step(CycleInput)` returns a `CycleEvent` or `CycleError`. Set `offer` to present work and `result_ready` to accept its result. | `Step(PipelineInput, handoff)` returns a `PipelineStep` containing both events. After upstream publication, the handoff receives mutable access to both slots. `PipelineError` identifies an upstream, downstream, model or controller failure, a spent budget, or an already faulted runner. |
| Drive several edges | `RunUntil` calls the input function for each edge and tests a stop condition afterwards. `RunUntilWithCancel` also accepts a cancellation token. | `RunUntil` accepts the cancellation token and handoff directly. Both runners return a `CycleReport` with edges driven, elapsed wall time and a `RunStop` reason. A loop limit pauses the drive. |
| Reset and inspect | `Reset` drives a reset edge. `Work` borrows the slot, `Tick` reads the clock, and `PublishedCount` counts successful transfers. `LastError` borrows a recorded poll error and `TakeLastError` takes it. | `Reset` drives both slots. `Upstream` and `Downstream` borrow each slot. `UpstreamIsStalledReady` reports a result awaiting transfer. `TakeUpstreamError` and `TakeDownstreamError` take the diagnostic without changing the controller’s decision. |
| Retrieve a trace or finish | `Waveform` borrows the trace. `IntoParts` consumes the runner and returns the work slot, companion and trace string. | `UpstreamWaveform` and `DownstreamWaveform` expose the two traces. Both runners provide `IntoModel` to consume the runner and return the companion. |

**Inside an edge.** The private `SlotChannel` holds one slot, its controller, its active tag and its counters. `EnsureReady` checks fault and budget state before polling. `PrepareDrive` samples the work and packages its prior state and signals in a `PreparedSlotTick`. `CommandController::Tick` clocks the circuit. After the companion advances, `CommitEdge` applies admission, transfer, reset or drain. On a companion fault, `AbortActive` retires active work. [Runner implementation](../src/atrium/rube/cycle.rs) · [Controller implementation](../src/atrium/rube/controller.rs)

## Domain structs and handoff methods

| Struct and source | What the caller or runner does |
| --- | --- |
| `KarstReadSlot` · [cosim.rs](../src/atrium/labyrinth/cosim.rs) | `New` borrows the fabric and copies the address list. `Poll` advances an outstanding read. `Publish` advances the read cursor. `TakePublished` takes the position and token once. `SeekCursor` realigns an idle or drained reader for replay. |
| `DecoderTokenSlot` · [decoder_cycle.rs](../src/atrium/labyrinth/decoder_cycle.rs) | `Cpu` borrows the inference session. `Cuda` also prepares the vocabulary projection on the supplied engine. `WithExternalInput` selects caller-supplied tokens. `TrySupplyToken` returns true when it queues the token at the expected position. `Session` exposes the accepted prefix. |
| `CorpusBatchPrepSlot`, `DecoderPreparedBatchSlot` · [decoder.rs](../src/atrium/labyrinth/decoder.rs) | The producer’s `TakePublished` hands over a prepared batch. The consumer’s `AcceptBatch` checks its sequence. `TakeRecycled` moves a spare buffer back to the producer via `RecycleSpare`. `RewindTo` realigns the producer with the consumer’s committed sequence and cursor. |
| `OrderedHandoffQueue` · [cycle.rs](../src/atrium/rube/cycle.rs) | `Accept` checks occupancy and sequence before storing the item. `Active` borrows it. `CompletePublish` increments the expected sequence and recycles the buffer. `RecycleActive` releases the item on discard while preserving the expected sequence. |
| `CudaDecoderPreparedBatchSlot`, `WgpuDecoderPreparedBatchSlot` · [gpu_decoder.rs](../src/atrium/labyrinth/gpu_decoder.rs) | The device-backed consumers expose the same `AcceptBatch` and `TakeRecycled` handoff. Their staged-work methods submit the device update, observe completion and publish or discard the candidate. |
| `HingeLink`, `HingePose` · [hinge.rs](../src/atrium/fleck/hinge.rs) | `TryCommand` queues a torque. `Pose` returns the accepted angle and angular velocity. `Tip` computes the endpoint from that pose. |
| `ZephyrCosimHarness` · [cosim.rs](../src/atrium/zephyr/cosim.rs) | Implements the companion contract. `AdvanceCycle` steps the hardware and guest together. `StepLockstep` drives a requested number of cycles and returns a `CosimStepSummary`. |
| `ZephyrCrewDriver`, `CrewReceiveSlot`, `CrewDmaSlot` · [driver.rs](../src/atrium/zephyr/driver.rs) | `ReceiveSlot` creates a one-byte register read. After publication, `TakeByte` takes the value once. `DmaReceiveSlot` requests a fixed-length block and `TakeBlock` takes the published buffer. |
