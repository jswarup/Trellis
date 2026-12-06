# Unified simulation architecture plan (RTL, Neural Networks, and Mechanical Assembly)

**Proposed on 2026-12-06.** Trellis simulates three domains that look different on the surface—digital hardware (**RTL** in `rube`, `karst`, and `zephyr`), **neural network** training and generation (`labyrinth`), and **mechanical assemblies** and constraint solvers (`fleck`)—yet every reliable run shares the same lifecycle: prepare and validate inputs, execute bounded work across CPU or GPU workers without corrupting live state, resolve completion and backpressure on explicit simulation boundaries, and either **publish** a valid candidate or **discard/drain** it safely on cancellation or reset.

This document reviews the initial shared simulation kernel landed in `src/nexome/simulation.rs` (commit `5fe04a3`) and sets the target architecture and milestones for controlling **all** Trellis simulations through a common **Rube (control) + Heist (concurrency) + Swarm GPU/CPU (compute)** execution model. [Simulation kernel](../../src/nexome/simulation.rs) · [Rube controller](../../src/nexome/rube/controller.rs) · [Integrated evolution roadmap](remaining-implementation-roadmap.md)

---

## 1. One generic cycle across all domains

Imagine driving three simulations side-by-side: a dual-die NoC fabric (`Karst`), a transformer training/inference run (`Labyrinth`), and a mechanical linkage under joint/geometric constraints (`Fleck`). Each domain owns different arrays and math, but every simulation cycle answers the exact same four ownership questions:

1. **Can we admit work?** Check slot availability, backpressure, and cancellation (`CancellationToken`). Reserve a disjoint writable candidate buffer (`CpuOutputPartition` on CPU or a prepared Swarm buffer on GPU). Live state remains readable and untouched.
2. **Who computes the candidate?** Hand the immutable inputs and the reserved writable candidate region to **CPU serial**, **Heist scoped parallel CPU workers**, **Swarm WGPU**, or **Swarm CudaOxide** via a shared Heist `Atelier` (for asynchronous work) or scoped dispatch (for synchronous step-locked work).
3. **When does the simulation boundary observe completion?** Poll without blocking at the **Rube** control edge (`CommandController`), passing explicit success/failure status (`done_ok`) and attempt identity so stale or cancelled completions are ignored cleanly.
4. **When does state advance?** Only when the controller transfers the accepted result (`Publish`), or when a step-locked `ICycleModel` advances its next discrete tick (`AdvanceCycle`) without breaking causality. On `reset`, timeout, or cancellation, the candidate is discarded, any in-flight GPU stream/worker drains cleanly before storage reuse, and live state stays at the last accepted step/pose/cycle.

```mermaid
flowchart LR
    Host["Caller / Workbench / Test"] -->|Drive + Budget + Cancel| Runner["CycleRunner (nexome::simulation)"]
    Runner -->|Ready/Valid + Tag + Reset| Rube["Rube CommandController (SimEngine + optional VCD)"]
    Runner -->|Async Submit / Scoped Partition| Heist["Heist Atelier / ScopedExecutor + CancellationToken"]
    Heist -->|CPU Workers| Cpu["CPU Serial or CpuOutputPartition"]
    Heist -->|Device Queue| Swarm["Swarm WgpuCompute or CudaOxide"]
    Runner -->|Step Model Edge| Domain["Domain State Owner (RTL / NN / Mechanical Assembly)"]
    Cpu -->|Candidate Complete| Runner
    Swarm -->|Event Complete + Readback| Runner
    Runner -->|Publish or Drain/Discard| Domain
```

### Shared domain mapping

| Domain | Modules | Live accepted state | Staged candidate per cycle | Companion cycle state (`ICycleModel`) | Compute backends |
| --- | --- | --- | --- | --- | --- |
| **RTL & System Co-Sim** | `rube`, `karst`, `zephyr`, `crew` | Committed `TriggerWad` signals, Karst host/NoC queues, VM memory & IRQ state | Next-cycle future triggers, VPU dispatch outputs, MMIO/IRQ responses | `SimEngine` edges, `KarstFabric::step_cycle`, `ZephyrCosimHarness` | CPU serial, Heist/Rube parallel fast-warp workers, Karst VPUs |
| **Neural Networks** | `labyrinth`, `fresco` | Accepted weights (`_Params`), optimizer step/revision, KV cache & token prefix | Forward/backward activations & candidate SGD weights, next-token logits | Companion fabrics/clocks or multi-layer pipeline stages | CPU serial, Heist scoped CPU (`CpuOutputPartition`), `WgpuComputeEngine`, `CudaOxideEngine` |
| **Mechanical Assembly** | `fleck`, `fenst` | Accepted rigid-body poses, joint angles, `SketchDocument` control points, watertight meshes | Constraint solver relaxed positions (`SolverResult`), collision impulses, tessellation/CSG buffers | Time-stepped articulation, kinematic drive curves, assembly contact clock | CPU serial, Heist scoped CPU (`ScopedExecutor`), future `Swarm` WGPU / CUDA rigid-body & field kernels |

---

## 2. Code review of the current implementation (2026-12-06)

Inspection of the current tree (`5fe04a3`) confirms strong foundations alongside specific gaps that must be resolved before scaling multi-domain simulations:

### What works well today
- **Separated Rube handshake cell** ([`src/nexome/rube/controller.rs`](../../src/nexome/rube/controller.rs)): `CommandController` isolates the 8-input / 6-output `Coro` state machine (`Idle`, `Busy(tag)`, `Result(tag, ok)`) with named port constants (`K_IN_CMD_VALID` through `K_IN_RESET`), optional `VcdWriter` waveforms, and 4-state validity checks on outputs.
- **Zero-wait staged ownership in `CycleRunner<W, M>`** ([`src/nexome/simulation.rs`](../../src/nexome/simulation.rs)): `IStagedWork` separates `CanSubmit`, `Submit`, non-blocking `Poll`, `Publish`, and `Discard`, while `CycleRunner` latches `SlotState::Faulted` before calling user hooks so partial errors cannot leave a half-updated slot usable.
- **Concrete cross-domain proofs** ([`src/nexome/labyrinth/_tests.rs`](../../src/nexome/labyrinth/_tests.rs)): `SharedCycleDecoderAndKarstReplay` steps `DecoderTokenSlot` (CPU or `HeistCuda`) alongside `KarstFabric` on every logical edge and replays the exact completion edge deterministically; `SharedCycleTrainingCommit` verifies transactional SGD parameter/cursor/RNG staging and reset discard through `DecoderBatchSlot`.

### Review findings & gaps to fix
1. **Failed work cannot travel through `CommandController` (`completion_ok` hardcoded to `true`)**
   - In [`src/nexome/simulation.rs`](../../src/nexome/simulation.rs#L97-L110), `CycleRunner::Step` propagates any `Poll()` error immediately via `?` into `CycleError::Work(E)` and leaves `self._State = SlotState::Faulted`, while hardcoding `completion_ok: true` and `command: if input.offer { 0 } else { K_NO_TAG }`.
   - Meanwhile `CommandController` already supports `completion_ok: false` and distinct attempt tags (`ControllerState::Result(tag, ok)`), and [`src/nexome/labyrinth/cosim.rs`](../../src/nexome/labyrinth/cosim.rs) relies on them to record recoverable failed commands (`CommandOutcome::Failed`) and distinct retry tags. **Fix**: return structured completion status (`Pending | Succeeded | Failed(E)`) from `Poll`, drive `done_ok` into Rube, and distinguish recoverable attempt failures (which return the slot to `Idle` after reset/transfer) from unrecoverable controller/transport faults.
2. **Duplicate co-simulation harnesses (`cosim.rs` vs `simulation.rs`)**
   - [`src/nexome/labyrinth/cosim.rs`](../../src/nexome/labyrinth/cosim.rs) (`RunCommand` / `RunHeist` / `RunController`) still implements a separate synchronous controller driver (`DriveController`) and spins up a fresh `Atelier::New(2)` per command, while `CycleRunner` implements a parallel state machine using `CommandController::Untraced()`.
   - **Fix**: unify `cosim.rs` onto the shared `CycleRunner` (with optional VCD tracing enabled cleanly when requested and an injected or shared `Atelier` reference), removing duplicate handshake driving code.
3. **Ad-hoc OS thread spawning and teardown/discard hazards in `DecoderTokenSlot` / `ProjectionWorker`**
   - In [`src/nexome/labyrinth/decoder_cycle.rs`](../../src/nexome/labyrinth/decoder_cycle.rs#L136-L186), `ProjectionWorker::New` spawns a standalone OS thread via `std::thread::Builder` just to own a 1-worker `Atelier::New(1)`. Every active slot pays thread creation cost instead of submitting onto a caller-owned or shared Heist `Atelier`.
   - `DecoderTokenSlot::Discard` guards cleanup with `if self._Ready`, so calling `Discard()` directly while a submission is still `Pending` (`_Ready == false`) leaves `_Token` non-sentinel; `DecoderTokenSlot` also lacks a `Drop` impl (unlike `DecoderBatchSlot`).
   - `ProjectionWorker::drop` drops `_Request` and immediately calls `thread.join()` while `_Reply` (`sync_channel(1)`) has not been drained or dropped yet; draining pending replies before joining eliminates any risk of a blocked sender on teardown.
4. **Unconditional companion advancement & single-slot ceiling**
   - `CycleRunner::Step` calls `self._Model.AdvanceCycle()` unconditionally on every tick, cannot receive errors or backpressure (`Ready/Valid`) from the companion `ICycleModel`, and cannot express data dependencies between `W` and `M` (for example, a decoder step waiting for a `KarstFabric` DMA read to complete, or a mechanical solver advancing only after contact collision forces arrive).
   - `CycleRunner<W, M>` supports only one work slot, preventing overlapped Heist CPU staging (`Slot A`) with Swarm GPU execution (`Slot B`).
5. **Controller configuration limits inside `CycleRunner`**
   - `CycleRunner::New` always creates `CommandController::Untraced()` (`remaining = 0`, `trace = false`) and hardcodes tag `0`. Callers cannot capture VCD waveforms from `CycleRunner` runs or inspect attempt tags across resets/retries.
6. **Direct mutability & cancellation gaps in `DecoderBatchSlot`**
   - In [`src/nexome/labyrinth/decoder.rs`](../../src/nexome/labyrinth/decoder.rs#L24-L88), `DecoderBatchSlot::Submit` performs full CPU forward+backward+SGD synchronously inside `Step` without a `CancellationToken`, and `Discard()` directly writes `self._Run._HasStaged = false` across private field boundaries instead of calling a transactional `DecoderRun::DiscardStaged()` method.
7. **Other domains are still outside the shared simulation loop**
   - **Zephyr / Crew RTL** ([`src/nexome/zephyr/cosim.rs`](../../src/nexome/zephyr/cosim.rs)): `ZephyrCosimHarness` holds `Arc<CrewHub>` (explicitly discouraged by `agents/AGENTS.md` for domain models) and implements its own `StepLockstep` loop over `SimEngine` + `IZephyrRuntime` instead of participating as an `ICycleModel` / `IStagedWork`.
   - **Karst** ([`src/nexome/karst/fabric.rs`](../../src/nexome/karst/fabric.rs#L291-L488)): `KarstFabric` implements `ICycleModel`, yet `dispatch_vpu_batch` and `collect_die_inputs` still use native Rust `for` loops instead of `USeg::Traverse`, and `KarstFabric::with_workers` manages a private `ComputeDevice` rather than borrowing/sharing a Heist/Swarm execution context.
   - **Mechanical Assembly (`Fleck`)** ([`src/nexome/fleck/sketch_constraint.rs`](../../src/nexome/fleck/sketch_constraint.rs)): `GeometricConstraintSolver::Solve` executes all relaxation iterations in one monolithic call; there is no step-wise `ICycleModel` / `IStagedWork` contract, no Swarm GPU kernel path for large constraint/assembly/contact systems, and no Fascia interactive stepping/stop/rollback view.

---

## 3. Target common simulation architecture

All three domains should share a minimal three-layer architecture in `src/nexome/simulation.rs` (control), `src/salvus/heist/` (scheduling & cancellation), and `src/salvus/swarm/` + `src/salvus/flock/` (compute):

```mermaid
flowchart TD
    subgraph Control["Control Plane (nexome::simulation + rube::controller)"]
        Step["ICycleModel::AdvanceCycle / Reset"]
        Slot["IStagedWork (PollStatus, AttemptTag, Cancel, Drain)"]
        Trace["CycleObserver / Bounded Vcd + Domain Trace"]
        Runner["CycleRunner / PipelineScheduler (N slots + M coupled models)"]
    end
    subgraph Exec["Execution & Concurrency (heist + flock + swarm)"]
        ExecMode["ExecutionTarget (CpuSerial | CpuScoped | Wgpu | CudaOxide)"]
        Atelier["Shared Heist Atelier + PriorityScheduler"]
        Partition["CpuOutputPartition + ScopedExecutor"]
        Device["Swarm Prepared Dispatch / Device Arena"]
    end
    subgraph Domains["Domain Simulation Adapters"]
        RTL["RTL: Rube SimEngine, KarstFabric, ZephyrCosimHarness"]
        NN["NN: Labyrinth Training & Cached/Device Inference"]
        Mech["Mechanical: Fleck Constraint, Kinematics & Contact Solvers"]
    end
    Runner --> Control
    Slot --> ExecMode
    ExecMode --> Atelier
    ExecMode --> Partition
    ExecMode --> Device
    RTL --> Step
    RTL --> Slot
    NN --> Step
    NN --> Slot
    Mech --> Step
    Mech --> Slot
```

### Shared traits and contracts (`src/nexome/simulation.rs`)

Keep the shared abstractions small, zero-overhead (`static` dispatch generics where hot, bounded structs where inspected), and faithful to `agents/AGENTS.md`:

1. **`ExecutionTarget` & `SimulationExecutor`**
   - Parameterizes *where* compute runs independently of the domain algorithm:
     - `CpuSerial` (deterministic single-thread reference, no thread wake variance),
     - `CpuScoped(workers: u32)` (disjoint `CpuOutputPartition` slices dispatched via `heist::ScopedExecutor`),
     - `WgpuCompute` (Swarm `WgpuComputeEngine` prepared dispatches),
     - `CudaOxide` (Swarm `CudaOxideEngine` PTX / NVRTC prepared streams + pinned host staging).
   - Asynchronous commands share one caller- or host-managed `heist::Atelier` (`ChorePlacement::Require(worker)` for pinned CUDA/WGPU context affinity, `ChorePlacement::Any` for stealable CPU prep) rather than creating per-command threads or `Atelier` instances.
2. **`PollStatus<E>` and typed attempt identity on `IStagedWork`**
   - Replace `Poll() -> Result<bool, E>` with `Poll() -> PollStatus<E>` (`Pending`, `CompletedOk`, `CompletedErr(E)`) and associate an explicit monotonic attempt tag (`u32`, never `K_NO_TAG = u32::MAX`) so `CommandController` drives `done_ok` accurately and records reset/retry edges cleanly in VCD.
   - Require `Drain(&mut self, cancel: &CancellationToken)` on teardown/reset so both `Pending` device streams and worker channels finish before releasing or reusing candidate buffers (`Drop` calls `Discard` + `Drain`).
   - Pass `&CancellationToken` through `Submit` / `Publish` boundaries so long synchronous CPU steps (`DecoderBatchSlot`, mechanical FEA/constraint iterations) also abort promptly before publication.
3. **`ModelStepStatus` and fallible `Reset` on `ICycleModel`**
   - Let `AdvanceCycle(&mut self, ctx: &CycleEdgeContext) -> Result<ModelStepStatus, Self::Error>` report `Active`, `Stalled`, or `Converged`, plus `Reset(&mut self)` so coupled RTL, NN, and Mechanical models can cleanly propagate backpressure, stop on convergence (e.g., mechanical residual `< eps`, RTL testbench pass, NN epoch/budget complete), and reset synchronously with Rube.
4. **Optional tracing & multi-slot composition**
   - Allow `CycleRunner` to accept a tracing flag (`WithTrace(maxTicks)`) exposing `CommandController::IntoWaveform()`, and add a bounded multi-slot / dependency-coupled runner (so `Slot A` can execute Karst/CPU staging while `Slot B` runs Swarm CUDA kernels, or so NN progress gates on a Karst memory completion).

### How each domain plugs into the common controller

#### A. RTL & System Co-Simulation (`Rube`, `Karst`, `Zephyr`)
- **Rube** (`SimEngine`): Acts both as the control state machine (`CommandController` + `VcdWriter`) and as a domain `ICycleModel` for arbitrary digital circuits (AIGER netlists, Dadda multiplier, `FastWarp` / `CoroWarp` blocks), supporting `SimEngineMode::Serial` and `SimEngineMode::Parallel(workers)` over Heist.
- **Karst** (`KarstFabric`): Already implements `ICycleModel`; migrate internal `for` loops in `fabric.rs` to `USeg::Traverse`, route VPU batches (`Vpu`) through shared Swarm `ExecutionTarget` descriptors (`CpuScoped` or GPU kernels), and expose a `KarstFabricTransferSlot` (`IStagedWork`) so Labyrinth/Zephyr runs can block explicitly on fabric read/write completions instead of stepping open-loop.
- **Zephyr / Crew** (`ZephyrCosimHarness`): Replace `Arc<CrewHub>` with a borrowed/indexed hub owner, implement `ICycleModel` for `(SimEngine, IZephyrRuntime)` lockstep edges, and wrap MMIO/DMA transactions in `IStagedWork` so firmware co-simulation shares cancellation, budgets, VCD tracing, and replay with Labyrinth and Karst.

#### B. Neural Networks (`Labyrinth`)
- **Training (`DecoderBatchSlot`)**: Move gradient accumulation & SGD stepping onto the unified `ExecutionTarget` (CPU serial -> `CpuOutputPartition` scoped workers -> Swarm `WgpuCompute` / `CudaOxide`), always checking `CancellationToken` before writeback and exposing `DecoderRun::DiscardStaged()` instead of mutating private flags. Overlap double-buffered `IStagedWork` slots (Heist loads/validates batch `N+1` while Swarm executes batch `N`).
- **Inference (`DecoderTokenSlot`)**: Eliminate the raw `std::thread::Builder` OS thread in `ProjectionWorker`; host persistent prepared GPU sessions (`CudaPreparedAffine`, and later full KV-cache decoder blocks) as owned actors on a shared `heist::Atelier` worker, using `CycleRunner` for per-token prefill/decode arbitration and exact deterministic replay.

#### C. Mechanical Assembly & CAD Solvers (`Fleck`)
Mechanical systems fit naturally into the exact same staged-candidate + cycle-clocked pattern because **numerical relaxation, rigid-body integration, and contact resolution cannot overwrite live assembly geometry mid-iteration**:
- **Constraint & Assembly State Owner**: Holds committed body poses (`Pt3f`, orientation quaternions/matrices), joint limits, `SketchDocument` constraint graphs (`GeometricConstraintKind`), and validated manifold meshes (`GeometryAsset`).
- **Staged Work (`AssemblyStepSlot: IStagedWork`)**:
  - `Submit`: Reserves candidate pose/velocity/displacement buffers (`Buff<f32>`/`Buff<f64>` or Swarm device buffers), checks `CancellationToken`, and computes either:
    - CPU scoped partition Jacobian / Gauss-Seidel / PBD relaxation (`CpuOutputPartition` via `heist::ScopedExecutor`), or
    - Swarm GPU (`WgpuCompute` / `CudaOxide`) batched constraint/collision/contact or mesh-deformation kernels.
  - `Poll`: Returns `Pending`, `CompletedOk` (with `SolverResult { _Converged, _Iterations, _MaxResidual }`), or `CompletedErr` (if divergence/`NaN`/degenerate geometry occurs).
  - `Publish`: Atomically swaps candidate poses/meshes into the live assembly state, updates kinetic/residual telemetry, and emits bounded frame snapshots to Fenst/Fascia's 3D viewer.
  - `Discard` / `Reset`: Drops uncommitted candidate poses and drains GPU/Heist workers, keeping the last valid assembly pose inspectable in Fascia.
- **Cycle Model (`MechanicalAssemblyModel: ICycleModel`)**: Drives fixed-dt kinematics, articulated cam/gear/actuator schedules, and contact boundary inputs per simulation edge—allowing tight closed-loop **Mechatronics / Cyber-Physical co-simulation** where a **Rube** RTL controller or **Labyrinth** NN policy controls a **Fleck** mechanical assembly on every clock edge!

---

## 4. Implementation milestones & acceptance criteria

| Phase | Scope | Concrete verification in Cove (`jeeves_test!`) |
| --- | --- | --- |
| **M-Sim 0: Harden core kernel** | Add `PollStatus<E>`, attempt tag tracking, `done_ok` plumbing, `Drop`/drain fixes in `DecoderTokenSlot`/`ProjectionWorker`, `DiscardStaged()` on `DecoderRun`, optional `VcdWriter` in `CycleRunner`, and unify `labyrinth/cosim.rs` onto `CycleRunner`. Remove `for` loops in `karst/fabric.rs`. | Existing `Labyrinth` + `Karst` tests pass; add tests for `CompletedErr` driving `done_ok = false`, reset+retry tag increments, VCD capture on `CycleRunner`, and `Pending` drop/drain safety under cancellation. |
| **M-Sim 1: Shared Atelier & Coupled Dependencies** | Retire standalone OS thread spawn in `decoder_cycle.rs` in favor of shared `heist::Atelier` worker handles; add `ModelStepStatus` (`Active`/`Stalled`/`Converged`) and multi-slot `PipelineRunner`. | Coupled `Labyrinth` + `Karst` fixture where decoder token admission explicitly waits for a Karst cross-die fabric read response; overlapped 2-slot batch prep + compute parity test against serial CPU. |
| **M-Sim 2: Full Device-Resident NN Step** | Implement Swarm `WgpuCompute` and `CudaOxide` kernels for full decoder block forward, KV-cache, backward, and candidate optimizer updates (`Labyrinth` Milestone 4) behind `ExecutionTarget`. | CPU vs WGPU vs CUDA per-op and full-step numerical parity (`abs <= 1e-6`, `rel <= 1e-5` on forward; matched update & loss reduction), cancellation drain test, and throughput/memory benchmark report. |
| **M-Sim 3: Mechanical Assembly Adapter (`Fleck`)** | Refactor `GeometricConstraintSolver` into steppable `ICycleModel` + `AssemblyStepSlot` (`IStagedWork`), add articulated rigid-body / linkage stepping (`CpuScoped` + optional Swarm WGSL/CUDA parity), and verify non-convergent / `NaN` rollback. | Cove tests for step-by-step constraint convergence parity vs monolithic solve, `NaN`/over-constrained rejection preserving last valid pose, `Stop`/cancellation mid-solve, and a closed-loop **Rube controller + Fleck linkage** co-simulation fixture. |
| **M-Sim 4: Unified RTL (`Zephyr`) & Fascia Inspector** | Move `ZephyrCosimHarness` onto `ICycleModel`/`IStagedWork` (removing `Arc<CrewHub>`), and surface unified `SimulationReport` (cycle count, elapsed time, backend, bounded Rube VCD + domain trace) in Fascia Examples workspace. | `Zephyr` lockstep parity tests pass with identical MMIO/IRQ counts and cycles; Fascia Examples run shows unified cycle report, stop/rollback, and inspectable waveform/trace for RTL, NN, and Mechanical examples. |

---

## 5. Mandatory review & verification checklist

Every simulation change must pass the standard verification gate from `agents/AGENTS.md` and record:
1. **Owner & writable range proof**: Identify which struct owns live state, which candidate buffer receives writes during `Submit`, and verify zero overlap across `CpuOutputPartition` / Swarm device buffers.
2. **Thread & lifetime hygiene**: Zero `Rc`, `Cell`, `RefCell`, or new `Arc` in simulation loops; any background worker channel drains before join.
3. **Commands**:
   - `cargo clippy --all-targets --offline -- -D warnings`
   - `cargo test --offline` (plus `$env:TRELLIS_GPU_TEST='1'`, `$env:TRELLIS_CUDA_TEST='1'`, `$env:TRELLIS_NVRTC_TEST='1'` on GPU hardware)
   - `cargo run --offline -- -t Labyrinth` / `-t Karst` / `-t Rube` / `-t Fleck` / `-t Zephyr`
   - `git diff --check`
