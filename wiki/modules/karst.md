# Karst: Interconnect & Memory Fabric Simulator

## Follow one memory request

Suppose a processor asks for a value stored in memory. In the model the request has to travel across connections to the component that can serve it. A link can carry only so much at once, and a receiver can have limited space. If the receiver is full, the sender has to wait. That pressure on the sender is called backpressure.

Karst advances the model in steps called cycles. For each step, ask where the request is waiting, whether the next component can accept it, and when the reply can travel back. This gives the later diagrams of links, queues, and memory channels a common story.

**Path:** [`src/atrium/karst/`](../../src/atrium/karst/)\
**Crate Member:** `trellis::karst`  
**Status:** Multi-Die Interconnect & Memory Subsystem

---

## 1. Trace a write from the host to memory

A **host** in this model can issue a request to read or write memory. A **memory channel** serves a portion of the address space. Between them sits a network that routes requests to the right destination. A single Karst fabric has eight hosts and two memory-side dies. A die is a modeled chip in the system. Each of those two dies has four memory channels, for eight channels in total. [Topology constants](../../src/atrium/karst/config.rs)

You can trace a concrete write in `Karst::FlitAndLinkWireFormat`. Near the end of the test, `PostHostWrite(0, 0, 0x1234_5678)` asks host zero to write a four-byte value starting at byte address zero. The test then calls `Advance(30)` to give the simulation time to carry the request to memory. Thirty is the number of cycles this test allows. To measure when a particular request arrives, you would have to observe it cycle by cycle.

Before reading the assertion, predict the four bytes at addresses 0 through 3. The prefix `0x` means the number is written in hexadecimal, where two digits represent one byte. The channel stores the least significant byte at the lowest address. That ordering is called **little-endian**.

| Byte address | 0 | 1 | 2 | 3 |
| --- | --- | --- | --- | --- |
| Expected contents in hexadecimal | 78 | 56 | 34 | 12 |

From the repository root, run `cargo run -- -t Karst::FlitAndLinkWireFormat`. The final check reads four bytes directly from channel zero and compares them with this row. That closes the loop from the host’s request to the data that actually reached memory. [Test setup and assertions](../../src/atrium/karst/_tests.rs)

## 2. What travels on a link?

The small unit of traffic that fits in one transfer is called a **flit**. A Karst request packs four pieces of information into 64 bits. It needs the target byte address (24 bits), the source ID (7 bits), a data word (32 bits), and a flag (1 bit). That last bit means “write” on a request. On the response path, the same bit marks a fault and the data word carries the fault code. The receiver therefore needs to know the direction of travel to interpret the word. Successful writes have no response flit. [Flit packing](../../src/atrium/karst/link.rs)

The first part of the test above creates a write flit, turns it into eight bytes with `ToLeBytes`, and rebuilds it with `FromLeBytes`. This is a **round trip**. The assertion checks that the address, data, source, and write flag survive. That answers a different question from the four-byte memory check. One checks the representation that travels over the link. The other checks the data stored at the destination.

## 3. What if the receiver is busy?

A link exposes two signals. **Valid** means the sender is offering data. **Ready** means the receiver can accept it. A transfer takes place when both are true. A freshly created channel is ready, so it could accept a flit, but it has nothing to transfer until a sender offers one. This is the first assertion about the link in the wire-format test.

For a longer trace, choose one port and read its valid and ready signals for the same cycle. Valid with ready clear tells you there is offered traffic waiting at that boundary. Seeing that condition for several cycles explains how a request can take longer even when its destination address stays the same. `KarstCycleTrace` records incoming and outgoing signals by die and port. The fabric also keeps accumulated counts of accepted and stalled transfers. [Trace and counter definitions](../../src/atrium/karst/fabric.rs)

For a hand-worked example, watch a port over three cycles. On cycle 1 the sender offers a flit and the receiver is full, so `valid = 1` and `ready = 0` leave the flit waiting. On cycle 2 the receiver makes room. With both signals set, the transfer takes place. On cycle 3 the sender has no further flits, so `valid = 0` leaves the link idle even if the receiver is ready. Those observations tell you about one boundary. To find out when a write takes effect in memory, follow the same request to the destination channel.

## 4. Which things run in parallel?

There are two levels to keep straight. Within one simulated fabric, a host, a router, and a memory channel represent different pieces of hardware. Separately, the computer running Trellis can advance several independent fabric instances on its CPU threads. `AdvanceIndependentWithAffinity` gives each scoped thread a writable view of one fabric and asks it to advance that fabric by the requested tick count. An affinity mask tells the system which CPU cores the thread may use. The scope finishes before the caller regains access to the batch. [Independent fabric execution](../../src/atrium/karst/fabric.rs)

For code that explicitly passes flits between workers, `KarstDmaRingBuffer` provides a fixed-capacity queue. A push puts a flit at the back, and a pop takes one from the front. A spin mutex protects the queue while each operation updates it. Check the result of a push to see whether the queue accepted the value. [Worker queue](../../src/atrium/karst/worker.rs)

## 5. Follow a different part of the same request

| If you want to know… | Read |
| --- | --- |
| How the host records a request or a reply | [Host node](../../src/atrium/karst/host_node.rs) |
| Which channel owns an address and how a fault is described | [Address decoding](../../src/atrium/karst/address.rs) |
| Where traffic waits while it travels | [Network-on-chip router](../../src/atrium/karst/noc.rs) and [pipeline](../../src/atrium/karst/pipe.rs) |
| Where the bytes live when the request finishes | [Memory channel](../../src/atrium/karst/memchan.rs) |
| How a vector processing unit runs calculations near that memory | [VPU](../../src/atrium/karst/vpu.rs) and [Swarm compute guide](swarm.md) |
| How the die wrapper connects one NoC, four pipes, four channels, and four VPUs | [Fabric node](../../src/atrium/karst/fabric_node.rs) |
| How the workbench exposes the fabric as a circuit and 2D/3D scene | [Circuit explorer adapter](../../src/atrium/karst/circuit_xplr.rs), [scene](../../src/atrium/karst/scene.rs), and [Fascia](fascia.md) |
| Complete module file, struct, trait, and method tables | [Karst reference](../project-reference.md#32-karst-srcatriumkarst) |
