# Rube: Digital Circuit Simulation & Waveform Processing

## Read a waveform from left to right

Imagine a two-input AND gate. Its output is 1 when both inputs are 1. Start with both inputs at 0, raise the first to 1, then raise the second. The output stays at 0 after the first change and becomes 1 after the second once the change has propagated. You have just described a small circuit and a sequence of events worth recording.

A waveform puts time on the horizontal axis and gives each signal a row. A VCD (Value Change Dump) file records when signals change so you can inspect that history later. Start with the circuit model to understand what is connected, then read the simulation and trace sections to follow what changes over time.

To try this with a real circuit, run `cargo run --release -- --ui` from the repository root after installing the Rust tools described in the README. Open Examples, choose Rube's **4x4 Dadda multiplier**, and run it. Select **Record waveform** when the run finishes. The workbench shows the circuit above its recorded timing traces.

Click a wire to add a probe. Its color follows it through crossings, its value appears beside the route, and a matching value tile and waveform row appear below. Select several wires to compare them. Drag a waveform or the time slider to inspect another timestamp. All tiles and route labels follow the active A or B marker. **Previous edge** and **Next edge** move to changes on the selected signal. The radix button switches how values are written, including binary, decimal, and hexadecimal.

Choose **Circuit + timing** for more schematic space or **Timing focus** for more waveform space. Click a tile or waveform name to highlight its wire in the current circuit level. The small close button removes a probe, and **Clear probes** removes the whole selection while keeping the time markers. Open a module to inspect its internal connections, then click a wire there to probe its recorded signal. Values come from the completed recording. Recording again replaces that history.

The linked viewer is checked by the [Dadda recording and probe tests](../../src/parvis/fascia/_tests.rs). Standalone `.vcd` files can also be opened from the file explorer to inspect their waveforms.

### Predict three rows of a waveform

Here is the AND example after each change has had time to propagate. You can read each column as the state at one observation.

| Observation | Input A | Input B | Output |
| --- | --- | --- | --- |
| Both inputs start low | 0 | 0 | 0 |
| Only A has risen | 1 | 0 | 0 |
| B has risen as well | 1 | 1 | 1 |

If a trace reader asks for the output at the second observation, it needs the most recent recorded output value. A VCD records changes, so the output can still be 0 even when that time has no new output entry. From the repository root, run `cargo run -- -t Rube::VcdDisplayModelTimeline` to see a passing example of a display model answering queries over a short trace. The fixture uses its own signals and times. [Timeline test](../../src/atrium/rube/_tests.rs)

**Path:** [`src/atrium/rube/`](../../src/atrium/rube/)\
**Crate Member:** `trellis::rube`  
**Status:** Digital Simulation & EDA Subsystem

---

## Follow a command across two slots

Rube clocks both slot controllers and advances their shared companion once before applying either transfer decision. [Follow one pipeline edge](../unified-simulation.md#what-happens-on-one-edge)

## 1. Module Overview & Mission

`rube` is Trellis's digital logic circuit design, compilation, simulation, EDA artifact ingestion, and formal verification framework. It combines gate-level modeling, hierarchical netlists, topological layout synthesis, SIMT-style data-parallel execution engines (`FastWarp`), stateful multi-cycle coroutine modules (`CoroWarp`), an end-to-end Value Change Dump (VCD) export/parsing pipeline, and advanced EDA tools:
- **Structural Verilog Ingestion**: Ingests IEEE 1364 structural netlists via parser combinators.
- **Formal Verification (CEC)**: Ingests AIGER models, builds miter circuits, and verifies combinational equivalence using `AigSatAdapter` and `trellis::metron` SAT solving.
- **Static Timing Analysis (STA)**: SDC constraint-driven DAG timing analysis computing slack, Worst Negative Slack (WNS), and Total Negative Slack (TNS).
- **SDF Back-Annotation**: IEEE 1497 Standard Delay Format parser back-annotating interconnect and cell delays onto timing graphs.
- **Bounded Streaming VCD**: $O(1)$ memory streaming trace writer for long-running multi-million cycle simulations.

### Design Principles
- **Four-State Logic Simulation**: Full support for IEEE 1364 four-state logic (`0`, `1`, `X` unknown, `Z`/`I` high-impedance) across all gate and arithmetic evaluations.
- **Structure-of-Arrays (SoA) SIMT Warps**: Homogeneous combinational blocks are grouped into contiguous `FastWarp` execution chunks, evaluated without pointer indirection.
- **Zero-Allocation Parallel Drive**: Parallel evaluation chunks borrow warps via raw pointers across Heist workers, avoiding runtime buffer cloning.
- **Stateful Coroutine Logic**: Complex sequential components (multi-cycle FSMs, memory blocks) run as stackful coroutines (`CoroWarp`) that suspend and resume across clock ticks.
- **Round-Trip VCD Pipeline**: Capable of generating standard VCD traces during simulation (`VcdWriter`), bounded streaming trace output (`VcdStreamWriter`), high-speed grammar parsing of external VCD files (`vcdio.rs`), and hierarchical waveform display rendering (`VcdDisplayModel`).

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph CircuitModel
        Module[module.rs: Module & KernelKind]
        Port[port.rs: Port, PortId, PortDir]
        Netlist[netlist.rs: Netlist & Equivalence Sets]
        Layout[layout.rs: Topological Layout Synthesis]
    end
    subgraph Execution
        Engine[engine.rs: SimEngine & StepCycle]
        FastWarp[module.rs: FastWarp SoA SIMT]
        CoroWarp[coro_kernel.rs: CoroWarp Stateful Units]
        TriggerWad[trigger.rs: TriggerWad 4-State Memory]
    end
    subgraph SynchronousControl
        Cycle[cycle.rs: CycleRunner, PipelineRunner, OrderedHandoffQueue]
        Command[command.rs: RunDispatchedCommand & HeistCommandSlot]
        Controller[controller.rs: Private RTL CommandController]
    end
    subgraph EDA_Ecosystem
        Verilog[verilog_shard.rs: Structural Verilog Grammar]
        Aiger[aiger.rs: AIGER Ingestion, Miter & SAT CEC]
        STA[sta.rs: SDC Static Timing Analysis, WNS, TNS]
        SDF[sdf.rs: IEEE 1497 SDF Parser & Back-Annotation]
    end
    subgraph PrebuiltLibraries
        Gates[gates.rs: AND, OR, XOR, NAND, etc.]
        Latches[latches.rs: RS, CRS, D Latches]
        Adders[adder.rs: Half, Full, N-Bit Adders]
        Dadda[dadda.rs: DaddaMult4x4 Multiplier]
    end
    subgraph Waveforms
        VcdWriter[vcd.rs: VcdWriter Trace Generator]
        VcdStream[vcd_stream.rs: Bounded O_1 Streaming VCD]
        VcdIO[vcdio.rs: VCD Parser & Shard Grammar]
        VcdModel[vcd_model.rs: VcdModel & VcdDisplayModel]
    end
    subgraph ExplorerAdapters
        CircuitXplr[circuit_xplr.rs: RubeCircuit & RubeModuleXplr]
    end

    Module --> Layout
    Port --> Netlist
    Netlist --> Layout
    Layout --> Engine
    Gates --> Module
    Latches --> Module
    Adders --> Module
    Dadda --> Module
    Layout --> CircuitXplr
    Engine --> FastWarp
    Engine --> CoroWarp
    Engine --> TriggerWad
    Engine --> VcdWriter
    Engine --> VcdStream
    VcdIO --> VcdModel
    Verilog --> Layout
    Aiger --> Layout
    Aiger --> Engine
    Layout --> STA
    SDF --> STA
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `module.rs` | `Module`, `KernelKind`, `KernelOp`, `FastWarp`, `Eval4State` | Circuit module definitions, 4-state truth-table evaluator, and SoA SIMT warp structs. |
| `port.rs` | `PortId`, `PortDesc`, `PortDir`, `PortType` | Port connectivity descriptors, directionality (`In`, `Out`, `InOut`), and width bindings. |
| `netlist.rs` | `Netlist` | Net interconnectivity graph resolving connected ports using `silo::DisjointSet`. |
| `layout.rs` | `Layout` | Topological sorting, cycle detection, and compilation of modules into executable warps. |
| `engine.rs` | `SimEngine`, `SimEngineMode`, `StepCycle` | Simulation executor managing clock cycles, input stimulus, warp evaluation, signal propagation, and lockstep co-sim. |
| `cycle.rs` | `CycleRunner`, `PipelineRunner`, `IStagedWork`, `ICycleModel`, `OrderedHandoffQueue` | Synchronous cycle-driven co-simulation kernels, domain staging contracts, and ordered double-buffered ping-pong queues. |
| `command.rs` | `RunDispatchedCommand`, `CommandBudget`, `CommandDispatch`, `IsValidCommandTag` | Bounded Heist-worker and Rube controller one-shot command dispatch and tag validation. |
| `controller.rs` | Private `CommandController` FSM | Synthesizable RTL controller backing `CycleRunner`/`PipelineRunner` arbitration, reset/drain stalling, and VCD trace emission. |
| `trigger.rs` | `TriggerWad`, `TriggerId` | Compact bit-packed storage for past, current, and future 4-state signal levels. |
| `coro_kernel.rs` | `CoroWarp`, `CoroInstance`, `CoroKernelFactory` | Sequential module kernel engine managing coroutine state machines across cycles. |
| `verilog_shard.rs`| `VerilogGrammar`, `VerilogModule`, `VerilogPort`, `VerilogWire`, `VerilogInstance`, `VerilogNetlist`, `ParseVerilogNetlist` | IEEE 1364 structural Verilog netlist parser lowering modules, primitive gates, and wires into a frozen `Layout`. |
| `verilog.rs` | `VerilogExporter`, `ToVerilog`, `SanitizeIdentifier` | IEEE 1364 structural Verilog netlist exporter. |
| `aiger.rs` | `Aig`, `AigBuilder`, `AigGate`, `AigLatch`, `AigSatAdapter`, `CecResult`, `CreateMiter`, `EvaluateAig`, `CheckEquivalence`, `CheckEquivalenceWithLimits` | Ingests ASCII/binary AIGER models, builds miter circuits, and formally proves equivalence via simulation + Tseitin CNF + `metron::SatWorkspace`. |
| `sdc.rs`, `sdc_shard.rs` | `SdcConstraints`, `ClockConstraint`, `PortDelayConstraint`, `PathConstraint`, `SdcGrammar`, `ParseSdc` | Synopsys Design Constraints AST, serializer, parser, and layout validator. |
| `sta.rs` | `StaEngine`, `StaReport`, `StaTimingPath`, `StaPathNode`, `GateDelayModel`, `RunSta`, `RunStaWithSdf` | SDC-driven Static Timing Analysis: computes arrival/required times, slack, WNS, TNS, and critical paths. |
| `sdf.rs` | `SdfFile`, `SdfCell`, `SdfIoPath`, `SdfInterconnect`, `DelayCorner`, `DelayTriple`, `SdfGrammar`, `ParseSdf` | IEEE 1497 Standard Delay Format parser back-annotating cell and wire propagation delays onto `StaEngine`. |
| `vcd_stream.rs` | `VcdStreamingWriter` | Streaming VCD writer formatting headers and value changes directly into any `std::io::Write`. |
| `gates.rs` | `AndGate`, `OrGate`, `XorGate`, `NandGate`, etc. | Standard logic primitive definitions. |
| `latches.rs` | `RSLatch`, `CRSLatch`, `DLatch` | Bistable feedback and clocked flip-flop / latch components. |
| `adder.rs` | `HalfAdder`, `FullAdder`, `Adder` | Structural ripple-carry and parallel adder implementations. |
| `dadda.rs` | `DaddaMult4x4` | Structural 4x4 Dadda Multiplier with 16 AND partial-product gates, 2-stage reduction tree, and Carry Propagate Adder. |
| `circuit_xplr.rs` | `RubeCircuit`, `RubeModuleXplr` | Explorer and schematic adapters exposing Rube modules to `fenst::xplr::CircuitXplr`. |
| `vcd.rs` | `VcdWriter` | Streaming VCD trace generator recording value transitions across simulation timestamps. |
| `vcdio.rs` | `VcdModel`, `VcdScope`, `ParseVcd` | High-speed grammar-based VCD parser built on `shard`. |
| `vcd_model.rs` | `VcdDisplayModel`, `VcdSignal` | Display-ready queryable waveform data structure consumed by `fascia` UI. |

---

## 3. Core Data Structures & Types

### 3.1 Four-State Signal Storage (`TriggerWad`)
Signal values are stored in separate `Past`, `Current`, and `Future` `Buff<T>` arrays, while 4-state `X`/`I` bits across all three temporal stages are bit-packed into one byte per trigger (`Buff<u8>`) and shifted in 8-byte chunks via `AdvanceFlagsSwar`:
  ```rust
  pub const PAST_X: u8 = 0x01;
  pub const CURR_X: u8 = 0x04;
  pub const FUTR_X: u8 = 0x10;
  ```

### 3.2 `FastWarp` (SoA SIMT Execution Chunk)
Groups up to thousands of identical combinational gates into dense arrays (`pub(crate)` fields):
```rust
pub struct FastWarp {
    pub(crate) _Op:       KernelOp,
    pub(crate) _ModStart: u32,
    pub(crate) _Count:    u32,
    pub(crate) _Mask:     u64,
    pub(crate) _In1:      Buff<TriggerId>,
    pub(crate) _In2:      Buff<TriggerId>,
    pub(crate) _Out:      Buff<TriggerId>,
}
```

### 3.3 Static Timing Graph (`StaEngine` & `StaReport`)
Evaluates timing constraints against a `Layout`:
```rust
pub struct StaReport {
    // Private fields with getters: Wns(), Tns(), ClockPeriod(), Paths(),
    // IsMet(), ViolationsCount(), CriticalPath(), Summary()
}
```

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Four-State Logic Evaluation (`Eval4State`)
Handles non-binary truth tables per IEEE standards. For example, in an `AND` gate:
- If either input is `0`, the output is definitively `0` (even if the other input is `X` or `Z`).
- If inputs are `1` and `X`, the output is unknown (`X`).

### 4.2 Structural Verilog Ingestion (`verilog_shard.rs`)
Parses IEEE 1364 structural netlists using shard parser combinators:
1. Recognizes module declarations, port lists (`input`, `output`, `inout`), wire declarations, and vector bit widths.
2. Instantiates primitive logic gates (`and`, `or`, `xor`, `nand`, `nor`, `not`) and hierarchical submodule instances.
3. Automatically maps port connections into `rube::Netlist` equivalence sets without string hash lookups.

### 4.3 Combinational Equivalence Checking (`aiger.rs`)
Ingests AIGER binary/ASCII format models and formally proves functional equivalence:
1. Constructs a Boolean **miter circuit** connecting corresponding primary inputs of Golden and Revision designs, feeding corresponding primary outputs into an XOR gate.
2. OR-reduces all XOR outputs into a single global miter output.
3. Transcribes the miter DAG into Conjunctive Normal Form (CNF) clauses.
4. Invokes random/exhaustive simulation followed by `AigSatAdapter` Tseitin CNF lowering and `metron::SatWorkspace` formal search (`CheckEquivalence` / `CheckEquivalenceWithLimits`): if SAT, returns a counterexample input stimulus; if UNSAT, proves exact functional equivalence.

### 4.4 Static Timing Analysis & SDF Back-Annotation (`sta.rs`, `sdf.rs`)
1. **SDC Clock Constraints**: Parses `create_clock -period T` to establish target clock boundaries.
2. **Topological Levelization**: Sorts DAG nodes in topological order from primary inputs / flip-flop outputs to primary outputs / flip-flop inputs.
3. **Arrival Time Propagation**: Computes cumulative max arrival times along forward data paths.
4. **Required Time Propagation**: Propagates required times backward from clock edge deadlines.
5. **Slack & Violations**: Computes slack $\text{Slack}_i = \text{Required}_i - \text{Arrival}_i$. Reports Worst Negative Slack (WNS) and Total Negative Slack (TNS).
6. **SDF Back-Annotation**: Parses IEEE 1497 standard delay format (`IOPATH`, `INTERCONNECT` min:typ:max triplets) and updates edge weights in the timing DAG prior to timing analysis.

### 4.5 Bounded Streaming VCD (`vcd_stream.rs`)

To understand why a writer can emit changes as they happen, read a short trace from the parser test. It declares two signals, a one-bit wire called `sig1` and a four-bit group called `sig2`. The declarations assign the short identifiers `!` and `"` to those signals. This lets each subsequent change name its signal with a single character. The timescale is one nanosecond per tick.

| Time | Entries in the trace | What the viewer can show |
| --- | --- | --- |
| Initially | `0!` and `b1010 "` | `sig1` is 0 and the four bits of `sig2` read 1010. |
| `#1` | `1!` | `sig1` rises to 1. The last recorded value of `sig2` still applies. |
| `#2` | `0!` and `b1100 "` | `sig1` falls to 0 and `sig2` changes to 1100. |

If you placed a cursor between ticks 1 and 2, what would you read on the second wire? **1010**. There was no entry for that wire at tick 1 because its value held steady. This is how a file recording changes can describe a continuous stretch of simulated time. Run `cargo run -- -t Rube::VcdParserBasic` from the repository root to check what the parser produces for all three timestamps. [Trace and expected values](../../src/atrium/rube/_tests.rs)

Designed for streaming simulation traces directly to an `std::io::Write` sink (`VcdStreamingWriter<W>`) without holding the full timeline in memory:
- Emits header, timescale (`WithTimescale`), and scope definitions upfront (`WriteHeader`).
- Appends cycle changes and timestamps incrementally (`DumpCycle`, `DumpTimestamp`, `DumpValueChange`) and flushes cleanly via `Flush` / `IntoInner`.

### 4.6 Co-Simulation Stepping (`SimEngine::StepCycle`)
Exposes `StepCycle()` as an atomic execution step:
- Advances the clock by one period, propagates primary inputs through all combinational warps, and triggers sequential clock-edge updates.
- Enables lockstep synchronization with external or in-process virtual machine CPU models (`zephyr::ZephyrCosimHarness`).

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `silo` (`Buff`, `Stash`, `USeg`), `stalks` (`Coro`), `heist` (`Atelier`), `shard` (parsers for Verilog, VCD, SDF).
- **Downstream Consumers**:
  - `zephyr::cosim`: Uses `SimEngine::StepCycle` to drive lockstep hardware-software co-simulation.
  - `python::circuit`: Exposes `PyLayout` and `PySimEngine` for scripted circuit construction and verification.
  - `fascia::waveform`: Visualizes digital signal traces, bus expansions, and timing diagrams.
