# Chapter 8 — Systems & Distributed Simulation: `karst`, `zephyr`, `crew`, and `labyrinth`

- **Estimated Runtime:** ~7 minutes
- **Audience:** Curious engineers exploring fabrics, VMs, message routing, and local ML decoders
- **Prerequisites:** Chapter 7 (`rube`)
- **Companion Files:** [src/atrium/karst/](../../src/atrium/karst/), [src/atrium/zephyr/](../../src/atrium/zephyr/), [src/atrium/crew/](../../src/atrium/crew/), [src/atrium/labyrinth/](../../src/atrium/labyrinth/), [unified-simulation.md](../unified-simulation.md)

## Learning Goals
- Understand **backpressure** and why bounded queues prevent silent data loss.
- See how `karst`, `zephyr`, and `crew` cooperate in cosimulation.
- Learn what `labyrinth` contributes as a self-contained local decoder experiment.

---

## Script

### [00:00 – 01:15] What Happens When a Producer Is Too Fast?
**[VISUAL / ON-SCREEN]**
Animation of a fast faucet pouring water into a small bucket connected to a slow drain. When the bucket fills, a valve signals *wait* upstream instead of spilling onto the floor. Title: **Chapter 8: Systems and Distributed Simulation**.

**[NARRATION]**
In real hardware and distributed software, components don't all run at the same speed.
If a sender fires messages faster than a receiver can process them, an unbounded queue quietly eats all your memory.
The honest solution is **backpressure**: when a downstream queue is full, the sender is explicitly told to wait—never silently dropping data.

---

### [01:15 – 03:00] `karst`: Backpressured Communication Fabrics
**[VISUAL / ON-SCREEN]**
Show a cycle-accurate ring/mesh fabric with `KarstCycleTrace` records flowing between producer and consumer ports. Highlight a full buffer turning amber and stalling upstream acceptance until a slot opens.

**[NARRATION]**
**`karst`** models cycle-accurate communication fabrics between compute blocks, complete with bounded channels and trace records (`KarstCycleTrace`).
Every cycle makes acceptance, stall, and completion visible—so you can pinpoint exactly which link bottlenecked your system.

**[CALLOUT / TEXT OVERLAY]**
`Bounded channel full → explicit stall signal → zero silent drops`

---

### [03:00 – 04:45] `zephyr` and `crew`: VMs, MMIO, and Message Routing
**[VISUAL / ON-SCREEN]**
Diagram of two virtual machines (`zephyr`) exchanging data over memory-mapped I/O (MMIO) registers routed through a `crew` hub with DMA slots and bounded RX queues.

**[NARRATION]**
**`zephyr`** provides a lightweight virtual-machine hypervisor for hardware/software cosimulation—complete with snapshot support and deterministic stepping.
**`crew`** routes messages between nodes using explicit DMA slots (`CrewDmaSlot`), bounded receive queues (`CrewReceiveSlot`), and MMIO registers. It handles multicast, competing senders targeting one receiver, and full-queue backpressure—all tested in `atrium::crew::_tests`.

**[CALLOUT / TEXT OVERLAY]**
`zephyr (VM + MMIO) ↔ crew (hub, DMA slots, bounded RX queues)`

---

### [04:45 – 06:15] `labyrinth`: Local Byte-Token Decoder Experiments
**[VISUAL / ON-SCREEN]**
Show raw text `"hello"` → `encode_byte_tokens` → `[BOS, 104, 101, 108, 108, 111, EOS]` → `DecoderModel` (CPU / WGPU / CUDA slots) → `decode_byte_tokens` → `"hello"`.

**[NARRATION]**
**`labyrinth`** brings local, reproducible machine-learning experiments right inside Trellis.
It includes a byte-level corpus tokenizer (`ByteCorpus`), explicit training step reports (`DecoderStepReport`), and inference/generation reports—using the exact same `IStagedWork` and `swarm` execution discipline as every other subsystem.
And yes, it's also exposed straight to Python so you can inspect runs from scripts or notebooks.

**[CALLOUT / TEXT OVERLAY]**
`labyrinth reuses the same Trellis contracts: bounded steps, explicit reports, CPU/GPU parity`

---

### [06:15 – 07:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Show a 20 m road approaching a toll gate, a 1,200 mm retail shelf, and a rotating crank-rod-piston.

**[NARRATION]**
So far we've seen foundations, compute, geometry, logic, and systems.
In **Chapter 9**, we bring all of those habits to everyday **applied domain simulations**: traffic queues, retail shelves, engine mechanisms, molecular trajectories, and aggregate time series.

---

## Chapter Recap & Exercise
- **Check your understanding:** Why does `crew` reject delivery when an RX queue is full instead of growing forever? (*To make backpressure visible and keep memory bounded.*)
- **Try it:** Run `cargo test -p trellis --lib -- crew` to watch competing senders, multicast, and full-queue backpressure tests pass.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`karst`, `zephyr`, `crew`, `labyrinth`)

| Module | File | Responsibility |
| --- | --- | --- |
| `karst` | `mod.rs`, `config.rs`, `address.rs`, `noc.rs`, `fabric.rs`, `fabric_node.rs`, `host_node.rs`, `vpu.rs` | Network-on-Chip topology, addressing, fabric nodes, host endpoints, and VPU nodes. |
| `karst` | `link.rs`, `memchan.rs`, `pipe.rs`, `worker.rs` | Bounded backpressured links, memory channels, pipelines, and worker stepping. |
| `karst` | `scene.rs`, `circuit_xplr.rs`, `_tests.rs` | Explorer/visualization adapters and `HostAndMemChanBoundaryValidation` tests. |
| `zephyr` | `mod.rs`, `config.rs`, `runtime.rs`, `app.rs`, `driver.rs`, `shm.rs`, `cosim.rs`, `_test/mod.rs` | Lightweight VM runtime, shared memory, driver bindings, and `ZephyrCosimHarness` snapshots. |
| `crew` | `mod.rs`, `config.rs`, `protocol.rs`, `hub.rs`, `node.rs`, `vm_adaptor.rs`, `vm_runner.rs`, `_tests.rs` | `CrewNode`, hub topology, DMA/MMIO routing, multicast, and bounded RX queue backpressure. |
| `labyrinth` | `mod.rs`, `error.rs`, `tensor.rs`, `affine.rs`, `corpus.rs`, `checkpoint.rs`, `generation.rs`, `cosim.rs` | `ByteCorpus` tokenizer, affine checks, checkpoints, and generation reports. |
| `labyrinth` | `decoder/mod.rs`, `model.rs`, `kernels.rs`, `slots.rs`, `decoder_command.rs`, `decoder_cycle.rs` | `DecoderModel`, staged CPU decoder slots, and cycle/command adapters. |
| `labyrinth` | `gpu.rs`, `gpu_decoder/mod.rs`, `common.rs`, `cuda_session.rs`, `cuda_slots.rs`, `wgpu_session.rs`, `wgpu_slots.rs`, `_tests.rs` | WebGPU and CUDA decoder execution sessions and parity slots. |

### Data Flow Diagram

```mermaid
flowchart LR
    VM["zephyr VM (runtime.rs / shm.rs)"] --> Adapt["crew::vm_adaptor.rs"]
    Adapt --> Hub["crew::hub.rs (bounded RX queues)"]
    Hub -- "full queue → stall" --> Adapt
    Host["karst::host_node.rs"] --> NoC["karst::noc.rs / link.rs / memchan.rs"]
    NoC --> VPU["karst::vpu.rs"]
    Bytes["Raw text"] --> Corpus["labyrinth::ByteCorpus (corpus.rs)"]
    Corpus --> Dec["DecoderModel (CPU / WGPU / CUDA slots)"]
    Dec --> Rep["DecoderStepReport / GenerationReport"]
```
