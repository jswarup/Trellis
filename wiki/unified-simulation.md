# Unified simulation in Trellis

Karst can fetch the letter `r` while Labyrinth’s decoder processes `t`. Rube gives each its own work slot and runs both on one simulated clock.

## Run the three-letter example

From the folder containing `Cargo.toml`, run this CPU example with the project toolchain and dependencies installed. [Setup guide](README.md#run-one-small-check)

```powershell
cargo run --offline -- -t Labyrinth::PipelineKarstDecoderOverlapAndBackpressure
```

Look for `serial=30, overlapped=24` and `[ PASS ]`. Both schedules read `t`, `r`, `e` and produce identical tokens and next-token scores. Starting each subsequent read early saves six simulated clock edges after memory setup. [Runnable fixture](../src/nexome/labyrinth/_tests.rs)

## Who owns what?

| Abstraction | Responsibility |
| --- | --- |
| Caller | Drives one edge with `Step` or several with `RunUntil`. It offers commands, controls completion visibility and signals when it can receive a result. |
| `CycleRunner` / `PipelineRunner` | Own one or two work slots respectively. Each slot has a Rube controller that tracks the active command by tag and decides admission and transfer. |
| `IStagedWork` | The slot has exclusive access to a **candidate**, a result it can still discard. `Poll` may advance bounded CPU work or query a device. Only `Publish` makes the candidate an accepted result. |
| `ICycleModel` | A companion, such as a circuit or guest machine, advances its own state once per edge. The Karst example advances the memory fabric inside the read slot’s `Poll` and uses an empty companion. |

To find the Rust definition for a step in this walkthrough, see the [file, type, and method reference](unified-simulation-reference.md).

## What happens on one edge?

1. **Sample and poll.** The runner checks its controller budget and samples the slots’ starting states. It polls pending work when completion is visible and reset is low. A draining slot gets polled even when visibility is low.
2. **Clock the controllers.** Each controller samples the offer, slot availability, tagged completion, receiver readiness and reset. A completion makes a result ready for a later transfer. Holding readiness low keeps the result in its slot. This wait is **backpressure**.
3. **Advance the companion.** The runner calls `AdvanceCycle` once, including in a two-slot pipeline. A companion error faults the runner before either slot acts on that edge’s decision.
4. **Apply the decisions.** Admission calls `Submit`. A successful transfer calls `Publish`, and a rejected result calls `Discard`. The pipeline applies the upstream decision, then the downstream decision. After an upstream publication it calls the caller’s handoff function with exclusive access to both slots. [Runner and slot contracts](../src/nexome/rube/cycle.rs) · [Controller](../src/nexome/rube/controller.rs)

For `t`, the handoff passes the token and position 1 to the empty decoder slot. Admission can happen on the **next edge**. The session still contains just the beginning-of-sequence token until the decoder publishes. Meanwhile the read slot can fetch `r` and hold it until the decoder is free. For training batches, `OrderedHandoffQueue` checks the sequence number, holds the active buffer, and makes a buffer available for reuse after publication or discard. [Token handoff](../src/nexome/labyrinth/decoder_cycle.rs) · [Batch handoff](../src/nexome/labyrinth/decoder.rs)

## Reset, retry, and failure

| Interruption | Control flow and visible state |
| --- | --- |
| Reset after handoff or completion | Discard the queued input or ready candidate. The caller rewinds Karst to the decoder’s last published position before retrying. |
| Reset while pending | Request cancellation, poll until the slot drains, then discard. The companion continues to advance. |
| Recoverable poll error | Mark the result failed. The upstream controller can reject it while downstream is busy. |
| Companion fault during GPU work | Stop the runner and retire the CUDA stream work or WGPU readback before reusing staging storage. A fresh runner can use the healthy session’s last published state. [Device cleanup](../src/nexome/labyrinth/gpu_decoder.rs) |

The same publication rule advances a Fleck hinge’s pose or consumes one byte from a Crew receive queue. [Hinge example](../src/nexome/fleck/_tests.rs) · [Guest receive example](../src/nexome/zephyr/_test/mod.rs) · [Acceptance tests](plans/remaining-implementation-roadmap.md#unified-simulation-acceptance)
