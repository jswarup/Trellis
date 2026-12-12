# Crew: Guest-Host Co-Simulation Protocol & MMIO Hub

## How can a guest send a message?

A guest is the program or machine running inside a simulation. The host is the environment running that simulation. A guest can communicate with a simulated device by reading and writing designated addresses. This arrangement is called memory-mapped input/output (MMIO). An address can represent a device register, a named value with a defined meaning.

Read the register map from the guest’s point of view. Which values describe a message? Which action submits it? Then follow the host side into `CrewHub`, which routes messages between nodes. [Zephyr](zephyr.md) covers the separate question of how the guest starts and runs.

### Send one byte from node 0 to node 1

Think of a node as one participant in the exchange. The routing test brings two nodes online, then has node 0 write the byte for the letter `Z` to its transmit register, `TX_DATA`. The hub reports a successful write and puts the byte in node 1’s receive queue. Node 1 then reads `RX_DATA` and gets `Z` back.

There are two observations to look for. The write response says the device accepted the request. A separate check of the receive queue and the read result shows where the byte arrived. From the repository root, run `cargo run -- -t Crew::MmioInterVmRouting`. Expect one passing case. The test makes device requests directly in Rust, so it can run without starting Renode. [Routing test](../../src/atrium/crew/_tests.rs)

**Path:** [`src/atrium/crew/`](../../src/atrium/crew/)\
**Crate Member:** `trellis::crew`  
**Status:** Co-Simulation & Hardware Emulation Interface

---

## 1. Module Overview & Mission

`crew` provides the hardware-in-the-loop co-simulation interface bridging external guest virtual machines (such as Renode emulating RISC-V processors) with the Trellis simulation environment. It implements memory-mapped I/O (MMIO) register windows, a multi-node message delivery hub (`CrewHub`), packet framing, and bidirectional synchronization across host threads and socket bridges.

### Design Principles
- **Standardized MMIO Window**: Exposes a clean 32-bit register map starting at base address `0x5000_0000`.
- **Decoupled Architecture (`CrewHub`)**: Nodes communicate via logical node IDs. The hub routes packets according to configurable link topologies (`CrewLinkConfig`).
- **Thread-Safe Cross-Process Bridging**: Accommodates external emulator bridges (TCP sockets via Python peripheral scripts) alongside in-process Rust runtime drivers.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph RoutingHub
        Hub[hub.rs: CrewHub]
        Config[config.rs: CrewLinkConfig]
    end
    subgraph NodeEndpoints
        Node[node.rs: CrewNode & NodeStats]
        Protocol[protocol.rs: MMIO Registers & Framing]
    end
    subgraph VirtualMachineAdapters
        Adaptor[vm_adaptor.rs: VMAdaptor]
        Runner[vm_runner.rs: VMRunner & VmBus]
    end

    Hub --> Config
    Hub --> Node
    Node --> Protocol
    Adaptor --> VMRunner[vm_runner.rs: VMRunner & VmBus]
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `hub.rs` | `CrewHub`, `MessageCallback` | Central message routing broker managing registered nodes, routing tables, and reset propagation. |
| `node.rs` | `CrewNode`, `NodeStats`, `RxPushOutcome` | Per-endpoint device state tracking ingress/egress queues, transfer counters, and drop statistics. |
| `protocol.rs` | `CoSimAction`, `ProtocolMessage`, MMIO Register Constants | Register address offsets (`REG_NODE_ID = 0x000`, `REG_STATUS = 0x004`, `REG_TX_DATA = 0x008`, etc.), status bits (`STATUS_TX_READY`), and 24-byte packet framing. |
| `config.rs` | `CrewLinkConfig` | Network topology description defining permitted point-to-point and broadcast communication links. |
| `vm_adaptor.rs` | `VMAdaptor` | Rube `CoroModule` adapter connecting a `VMRunner` MMIO bus to bidirectional valid/ready inter-VM link ports. |
| `vm_runner.rs` | `VMRunner`, `VmBus` | Rube `CoroModule` wrapper for a virtualized guest MMIO initiator. |

---

## 3. Core Data Structures & Types

### 3.1 MMIO Register Map (`protocol.rs`)
Base address: `0x5000_0000`:
| Offset | Name | R/W | Description |
|---|---|---|---|
| `0x00` | `REG_NODE_ID` | R | Local Node ID assigned to this endpoint. |
| `0x04` | `REG_STATUS` | R | Bit 0: `STATUS_TX_READY`, Bit 1: `STATUS_RX_READY`, Bit 2: `STATUS_PEER_UP`. |
| `0x08` | `REG_TX_DATA` | W | Writing via `WriteBusByte` routes one byte (`Value() & 0xFF`) to peer RX FIFOs. |
| `0x0C` | `REG_RX_DATA` | R | Reading pops the next byte from the ingress `Fifo<u8, 256>` queue. |
| `0x10` | `REG_RX_COUNT` | R | Number of bytes currently pending in the ingress queue. |

### 3.2 `CrewHub` & `CrewNodeHandle`
Protected by internal synchronization with zero reference counting (`Arc`):
```rust
pub struct CrewHub {
    _Nodes:     SpinMutex<Stash<Box<CrewNode>>>,
    _MessageCb: SpinMutex<Option<MessageCallback>>,
    _Routes:    SpinMutex<Stash<(u32, Buff<u32>)>>,
}
```

- **`CrewNodeHandle`**: A lightweight, `Copy`, lifetime-free handle (`_node: *const CrewNode, _id: u32`) pointing to a heap-pinned `CrewNode` inside `CrewHub`. Avoids `Arc<CrewNode>` and borrow-lifetime restrictions across thread boundaries.
- **`MessageCallback`**: Uses unique ownership `Box<dyn Fn(u32, u32, u8) + Send + Sync>` without `Arc`.
- **`AsNodeId`**: Trait implemented for `u32`, `CrewNodeHandle`, and `CrewNode` allowing uniform handle-based protocol dispatch without pointer cloning.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Hub Byte Forwarding (`HandleRequest`)
When a node writes to `REG_TX_DATA` via `CoSimAction::WriteBusByte`:
1. `CrewHub::HandleRequest` looks up peer destination node IDs via `GetPeerNodes` (defaulting to `0 <-> 1` when no routes are registered).
2. The low byte (`req.Value() & 0xFF`) is pushed to each peer node's `Fifo<u8, 256>` receive queue via `PushRx`.
3. Triggers any registered `MessageCallback` listener (e.g. for logging or tracing).

### 4.2 External Socket Bridging (`crew_pydev.py`)
For external Renode processes:
- Renode executes a Python peripheral script (`tools/renode/scripts/crew_pydev.py`).
- The script intercepts guest bus access at `0x5000_0000` and forwards transactions over a local TCP socket to Trellis's `RenodeRuntime`, which dispatches them into `CrewHub`.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Fifo`), `stalks` (`SpinMutex`).
- **Downstream Consumers**:
  - `zephyr`: Drives guest VM execution and connects virtual cores to the simulation hub.
