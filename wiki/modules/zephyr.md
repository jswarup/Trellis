# Zephyr: Guest Virtual Machine Lifecycle & Emulation Runtime

## Who runs the guest?

Imagine testing a small program that sends a message through a simulated device. You need a way to start a guest, let it make progress, observe the message, and stop it. A virtual machine (VM) gives the test a machine to control. A runtime supplies the mechanism that advances it.

Start with `ZephyrVm` and follow one run from creation to shutdown. The in-process library runtime lets you follow modeled behavior inside Trellis. The Renode path adds an external emulator that executes guest firmware, the program built for the simulated processor. The [runtime design](../zephyr-vm-design.md) explains which observations the two paths aim to share.

### Watch two modeled guests exchange a greeting

From the repository root, run `cargo run -- -t Zephyr::DualVmExchange`. Expect one passing case. The example sets up two VMs, gives each one a route to the other through Crew, and advances their heartbeat counters once. One VM sends a greeting and the other receives it and sends a reply. The test compares the received text and the counts of bytes sent and received.

The two main roles are visible in this example. Zephyr supplies the machines that send and receive. Crew holds the connections and routes the bytes to their destination. The library path exercises the exchange with Rust objects inside Trellis. If you later run the Renode path with a guest executable, the emulator is responsible for advancing firmware instructions. [Exchange test](../../src/atrium/zephyr/_test/mod.rs) · [Crew guide](crew.md) · [Firmware setup](../../tools/zephyr-firmware/README.md)

**Path:** [`src/atrium/zephyr/`](../../src/atrium/zephyr/)\
**Crate Member:** `trellis::zephyr`  
**Status:** Guest VM, Processor Emulation & Co-Simulation Subsystem

---

## 1. Module Overview & Mission

`zephyr` orchestrates the lifecycle, execution, and digital logic co-simulation of guest processor virtual machines inside Trellis. It abstracts machine startup, instruction stepping, memory inspection, and shutdown across multiple runtime backends (`IZephyrRuntime`), specifically providing:
1. **`LibRuntime`**: An in-process, pure Rust simulation driver (`ZephyrCrewDriver`) executing guest CPU firmware logic directly.
2. **`RenodeRuntime`**: A managed external process controller that boots an actual RISC-V platform emulator (Renode), controls execution over a TCP telnet monitor, and bridges MMIO traffic into `crew::CrewHub`.
3. **Lockstep Co-Simulation (`ZephyrCosimHarness`)**: Synchronizes guest VM instruction execution and `rube::SimEngine` digital hardware simulation cycle-by-cycle, mapping MMIO register accesses and interrupt (IRQ) assertions across the software/hardware boundary.
4. **Lock-Free Inter-VM IPC (`ShmRingBuffer`)**: High-performance shared-memory ring buffers with cacheline-padded atomic pointers for zero-copy message transfers.

### Design Principles
- **Runtime Polymorphism (`IZephyrRuntime`)**: Identical management interface regardless of whether the VM is an in-process mock, an external Renode emulator, or a hardware accelerator model.
- **Deterministic State Transitions**: Rigid state machine (`Uninitialized`, `Halted`, `Running`, `Stepping`, `Terminated`, `Error`).
- **Cycle-Accurate Co-Simulation**: Precise lockstep synchronization between CPU instruction retirement and digital logic clock cycles.
- **Clean Subprocess Management**: Automatically launches, monitors, and terminates external emulator instances, capturing stdout/stderr into diagnostic logs.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph VMManager
        ZephyrVm[app.rs: ZephyrVm]
        Config[config.rs: ZephyrConfig, MachineFlavor]
    end
    subgraph RuntimeBackends
        IRuntime[runtime.rs: IZephyrRuntime Trait]
        LibRuntime[runtime.rs: LibRuntime In-Process Driver]
        RenodeRuntime[runtime.rs: RenodeRuntime Process Bridge]
        Driver[driver.rs: ZephyrCrewDriver]
    end
    subgraph CoSimulation
        Harness[cosim.rs: ZephyrCosimHarness]
        PortMap[cosim.rs: CosimPortMap]
        Summary[cosim.rs: CosimStepSummary]
    end
    subgraph Transport
        Shm[shm.rs: ShmRingBuffer]
    end
    subgraph ExternalRenode
        RenodeProcess[External renode executable]
        TCPMonitor[TCP Telnet Monitor :1234]
        SocketBridge[TCP Socket Bridge :5555]
    end

    ZephyrVm --> Config
    ZephyrVm --> IRuntime
    LibRuntime -.->|implements| IRuntime
    RenodeRuntime -.->|implements| IRuntime
    LibRuntime --> Driver
    RenodeRuntime --> RenodeProcess
    RenodeRuntime --> TCPMonitor
    RenodeRuntime --> SocketBridge
    Harness --> IRuntime
    Harness --> PortMap
    Harness --> Summary
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `app.rs` | `ZephyrVm` | Primary user-facing VM facade exposing `node_id()`, `runtime() -> &mut dyn IZephyrRuntime`, and `Lib`-mode heartbeat/message helpers. |
| `config.rs` | `ZephyrVmConfig`, `ZephyrFlavor`, `ZephyrBoard`, `Zephyr*Config` | Machine configuration hierarchy: flavor (`Lib`, `Renode`, `Hypervisor`), board, memory, execution, observability, and `crew_base_addr = 0x50000000`. |
| `runtime.rs` | `IZephyrRuntime`, `LibRuntime`, `RenodeRuntime`, `ZephyrState`, `ZephyrError` | Backend runtime trait, state machine types (`Created`, `Running`, `Halted`, `Faulted`), and execution drivers. |
| `driver.rs` | `ZephyrCrewDriver`, `CrewReceiveSlot`, `CrewDmaSlot` | Host-side bus master driver and `IStagedWork` RX/DMA slots over `crew::CrewHub`. |
| `cosim.rs` | `ZephyrCosimHarness`, `CosimPortMap`, `CosimStepSummary` | Cycle-accurate lockstep hardware-software co-simulation harness (implementing `ICycleModel`) synchronizing VM instruction steps with `rube::SimEngine`. |
| `shm.rs` | `ShmIvcb`, `ShmPacket`, `ShmRingBuffer` | PCIe BAR2 shared-memory ring buffer with `Fletcher32` checksum validation and `compiler_fence` ordering. |

---

## 3. Core Data Structures & Types

### 3.1 `ZephyrState` State Machine
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZephyrState {
    Created,
    Running,
    Halted,
    Faulted,
}
```

### 3.2 `IZephyrRuntime` Trait
```rust
pub trait IZephyrRuntime: Any + Send + Sync {
    fn start(&mut self) -> Result<(), ZephyrError>;
    fn step(&mut self, budget: StepBudget) -> Result<StepResult, ZephyrError>;
    fn reset(&mut self) -> Result<(), ZephyrError>;
    fn stop(&mut self) -> Result<(), ZephyrError>;
    fn state(&self) -> ZephyrState;
    fn diagnostics(&self) -> ZephyrDiagnostics;
    fn as_any(&self) -> &dyn Any;
}
```

### 3.3 `ZephyrCosimHarness` & `CosimPortMap`
Bridges virtual CPU MMIO addresses to digital circuit pins:
```rust
pub struct ZephyrCosimHarness<'a> {
    // Holds &'a mut SimEngine, Box<dyn IZephyrRuntime>, &'a CrewHub, NodeId, PortMap, and counters
}

pub struct CosimStepSummary {
    // Private fields with getters: TotalCycles(), VmInstructions(), MmioTransactions(), IrqEvents()
}
```

---

## 4. Feature-by-Feature Deep Dive

### 4.1 In-Process Rust Driver (`LibRuntime`)
Provides ultra-fast, zero-overhead testing for co-simulation protocol logic without needing an external emulator installed. `ZephyrCrewDriver` acts as the virtual CPU, directly manipulating `crew::CrewHub` MMIO registers.

### 4.2 Managed Renode Integration (`RenodeRuntime`)
For real RISC-V firmware execution:
1. Spawns `renode --plain --port 1234 ...` as a child process.
2. Connects to Renode's telnet CLI monitor over TCP.
3. Issues `start`, `pause`, and `step` commands.
4. Bridges external socket packets into `crew::CrewHub` at virtual address `0x50000000`.

### 4.3 Hardware/Software Lockstep Co-Simulation (`cosim.rs`)
The co-simulation harness advances software firmware and digital hardware in strict lockstep:
1. **Clock Edge Synchronization**: In each co-simulation step, the harness steps the CPU runtime by $K$ instructions, then steps the `SimEngine` by 1 clock cycle (`SimEngine::StepCycle`).
2. **MMIO Bus Mapping**: When the guest CPU performs a memory load or store to mapped peripheral addresses (configured via `CosimPortMap`), values are written to input trigger wires of the simulated hardware peripheral.
3. **Interrupt Feedback (IRQ)**: When the simulated digital peripheral asserts an interrupt output pin, the harness flags the guest CPU's IRQ line, triggering CPU interrupt service routines (ISRs) on the next cycle.
4. **Diagnostic Tracing**: Emits structured `CosimStepSummary` records reporting cycle number, instruction count, register state, and pin values.

### 4.4 Shared-Memory Ring Buffer (`shm.rs`)
`ShmRingBuffer` models a 4 KiB BAR2 layout (`ShmIvcb` header + `ShmPacket` entries validated by `Fletcher32`):
- Uses `&mut self` synchronization and `std::sync::atomic::compiler_fence` around packet/offset reads and writes.
- Validates offsets and payload lengths before consuming packets (`PushPacket`, `PopPacket`, `SkipPacket`).

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `rube` (`SimEngine`), `crew` (`CrewHub`), `silo` (`Buff`).
- **Downstream Consumers**:
  - Full-system hardware/firmware verification suites in `tests/`.
  - Future IDE peripheral debugging views in `fascia`.
