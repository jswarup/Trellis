# Stalks: Synchronization, Work Primitives, Coroutines & CPU Affinity

## What happens when two workers need the same queue?

Picture two threads, each ready to take the next job. A thread is a sequence of instructions the operating system can schedule independently. If both threads read and update the front of a shared queue at once, they could take the same job. A lock gives one thread exclusive access while it updates the queue. Once it releases the lock, the other can see the updated state.

This is the scale at which Stalks works. In the sections on synchronization, look for the shared value and the exact part of the operation that needs exclusive access. To see how Trellis decides which job to run, continue to [Heist](heist.md).

### Walk through two workers taking jobs

Imagine a queue with jobs A and B. Worker one acquires the lock and removes A. While it updates the queue, worker two waits at the lock. When worker one releases it, worker two acquires it and sees B at the front. The short region under the lock is a **critical section** because the shared queue must stay consistent through the whole change.

After that, each worker can carry out its own job. That is why the location of the lock matters. Keeping it for the entire job would also make the next worker wait through the calculation. A spinlock retries while it waits, which trades CPU time for a potentially quick handoff on a short operation. Compare that shared-queue case with Flock, where workers receive separate output ranges and can write those ranges independently. [Synchronization source](../../src/pedestel/stalks/) · [Disjoint output ranges](flock.md)

**Path:** [`src/pedestel/stalks/`](../../src/pedestel/stalks/)\
**Crate Member:** `trellis::stalks`  
**Status:** Core Foundation Module

---

## 1. Module Overview & Mission

`stalks` provides the synchronization primitives, abstract work interfaces, hardware thread affinity bindings, stackful coroutine runtimes, and reusable binary tree algorithms that underpin Trellis's concurrent schedulers (`heist`), simulation engines (`rube`, `karst`), and parsers (`shard`).

### Design Principles
- **Low-Latency Spinlocks**: CAS-based mutual exclusion with hardware CPU pauses (`std::hint::spin_loop()`) avoiding OS kernel context switches.
- **Hardware Thread & Core Affinity**: Explicit CPU core masking (`CpuCoreMask`) and OS thread binding (via Win32 `SetThreadAffinityMask`) for NUMA-aware multi-die execution.
- **Unified Work Handles**: `WorkPtr` abstracts arbitrary callable closures into single-pointer task representations for thread pools.
- **Stackful Coroutines**: Integration with `corosensei` to provide true cooperative, multi-yield execution without color-coding the codebase with async/await.
- **Intrusive/Binary Node Primitives**: Generic binary node structures for expressions, grammar trees, and layout graphs.

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph Concurrency
        Spinlock[work.rs: Spinlock]
        SpinMutex[work.rs: SpinMutex&lt;T&gt;]
        IWorker[work.rs: IWorker Trait]
        WorkPtr[work.rs: WorkPtr]
    end
    subgraph Affinity
        CoreMask[affinity.rs: CpuCoreMask]
        ApplyAffinity[affinity.rs: ApplyThreadAffinity]
        BindWorker[affinity.rs: BindWorkerToCore]
    end
    subgraph Coroutines
        Coro[coro.rs: Coro&lt;In, Yield, Out&gt;]
        Yielder[coro.rs: CoroYielder&lt;In, Yield&gt;]
        CoroRes[coro.rs: CoroRes&lt;Yield, Out&gt;]
    end
    subgraph Trees
        Node[node.rs: BinNode, UniNode, BinOp]
        TreeOps[node.rs: NodeTree! Macro]
    end

    Spinlock --> SpinMutex
    IWorker --> WorkPtr
    CoreMask --> ApplyAffinity
    ApplyAffinity --> BindWorker
    Yielder --> Coro
    Coro --> CoroRes
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `work.rs` | `Spinlock`, `SpinMutex<T>`, `IWorker`, `WorkPtr` | CAS-based spinlocks, worker thread interfaces, and zero-sized/type-erased executable work handles. |
| `affinity.rs` | `CpuCoreMask`, `ApplyThreadAffinity`, `BindWorkerToCore` | Hardware thread affinity management: 64-bit CPU masks (`New`, `All`, `Single`, `Range`), OS thread pinning (Win32 `SetThreadAffinityMask`, stubbed `true` elsewhere), and core binding. |
| `coro.rs` | `Coro<In, Yield, Out>`, `CoroYielder<In, Yield>`, `CoroRes<Y, R>`, `ICoro`, `Coro!` | Stackful coroutine wrapper around `corosensei`, supporting input/yield/return transfers during suspension. |
| `node.rs` | `BinOp`, `BinNode`, `UniNode`, `NodeTree!` | Generic combinator/AST node types and operator-parsing macro used by `ShardTree!` and `TermTree!`. |

---

## 3. Core Data Structures & Types

### 3.1 `CpuCoreMask` & Hardware Affinity
Represents CPU core sets for worker pin allocation:
```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CpuCoreMask {
    _Bits: u64,
}

impl CpuCoreMask {
    pub fn New(bits: u64) -> Self { ... }
    pub fn All() -> Self { ... }
    pub fn Single(coreId: u32) -> Self { ... }
    pub fn Range(startCore: u32, count: u32) -> Self { ... }
    pub fn Bits(&self) -> u64 { self._Bits }
}
```
- `ApplyThreadAffinity(mask: &CpuCoreMask) -> bool`: Invokes the OS thread affinity API (`SetThreadAffinityMask` on Windows; returns `true` on non-Windows).
- `BindWorkerToCore(coreId: u32) -> bool`: Pins the calling thread to `CpuCoreMask::Single(coreId)`.

### 3.2 `Spinlock` & `SpinMutex<T>`
Modeled after low-overhead hardware spinlocks:
- `Spinlock`: Contains an `AtomicBool`. `Acquire()` executes a tight loop with `spin_loop()` until swapping `true` succeeds via `Ordering::Acquire`.
- `SpinMutex<T>`: Wraps an `UnsafeCell<T>` protected by `Spinlock`. Returns RAII guards (`SpinMutexGuard<T>`) implementing `Deref` and `DerefMut`.

### 3.3 `IWorker` & `WorkPtr`
- **`IWorker`**: Trait representing an active thread or execution context capable of receiving sub-jobs:
  ```rust
  pub trait IWorker {
      fn PostJob(&mut self, job: WorkPtr);
      fn WorkerIndex(&self) -> u32;
      fn EnqueueJobId(&mut self, job_id: u16);
      fn PostJobWithPlacement(&mut self, job: WorkPtr, placement_packed: u16, succ_id: u16);
      fn PublishSuccessor(&mut self, succ_id: u16);
      fn CurSuccId(&self) -> u16;
      fn SetCurSuccId(&mut self, val: u16);
  }
  ```
- **`WorkPtr`**: An encapsulated executable task. Implemented as an `Option<Box<dyn FnOnce(&mut dyn IWorker) + Send>>`. Contains convenience constructors `FromFn(fn)` and `FromClosure(closure)`.

### 3.4 Stackful Coroutines (`Coro<In, Yield, Out>`)
Provides true stack-switching coroutines (constructed via `Coro::New` or `Coro!`):
- **`In`**: Input payload passed on resumption (`Resume(input)`).
- **`Yield`**: Output payload yielded during suspension (`Suspend(output)`).
- **`Out`**: Return payload yielded upon completion.
- **`CoroRes<Y, R>`**:
  ```rust
  pub enum CoroRes<Y, R> {
      Yield(Y),
      Done(R),
  }
  ```

---

## 4. Feature-by-Feature Deep Dive

### 4.1 NUMA & Thread Pinning (`affinity.rs`)
In multi-fabric simulations (such as `karst`), threads simulating separate hardware dies require thread pinning to prevent OS scheduler migrations across NUMA nodes:
1. `KarstWorker` queries the host core count.
2. Calls `BindWorkerToCore(core_id)` upon worker thread spawn.
3. Locks the worker thread to a dedicated physical CPU core, maximizing L1/L2 cache hit rates and eliminating cache-line bouncing.

### 4.2 Cooperative Execution via Coroutines (`coro.rs`)
Unlike state-machine generator transforms (`async`/`await`), `stalks::coro` switches native CPU stacks:
1. When `Coro::New(closure)` is called, a separate execution stack is allocated by `corosensei`.
2. Inside the closure, the task receives a `CoroYielder`.
3. Calling `yielder.Suspend(output)` suspends the thread context, captures current registers, and restores the caller's stack frame, returning `CoroRes::Yield(output)`.
4. Subsequent calls to `coro.Resume(input)` resume exactly where execution stopped.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: Core standard library (`std::sync::atomic`, `corosensei`).
- **Downstream Consumers**:
  - `heist`: Uses `Spinlock`, `SpinMutex`, and `WorkPtr` for task execution.
  - `karst`: Uses `CpuCoreMask` and `ApplyThreadAffinity` for multi-die scaling.
  - `rube`: Uses `Coro` for sequential multi-cycle hardware coroutines.
