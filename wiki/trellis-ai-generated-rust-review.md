# Trellis framework review for AI-generated Rust

## Practice on four output positions

Imagine reviewing code that asks two workers to fill four output positions. You need to know which worker may write each position and when someone else can read all four. If one worker owns positions 0 and 1 and the other owns 2 and 3, their writes are disjoint. Waiting for both workers gives the caller a clear completion point.

You can see the partition and its handoff in the [Flock walkthrough](modules/flock.md). For the reasoning behind these review questions, see the [Trellis engineering directives](../agents/AGENTS.md#aim-and-humanai-collaboration).

### Compare the declared range with a result you can predict

Try the calculation from `SwarmVectorAddExample` by hand. The first input holds `[1, 2, 3, 4]`, the second holds `[10, 20]`, and the output starts as `[-1, -1, -1, -1]`. Only two positions have a pair of numbers to add. The expected result is `[11, 22, -1, -1]`. The two trailing values make an accidental write easy to spot.

Swarm records the planned reads and writes in an `OperationReviewRecord` before execution. Compare that plan with the output the test reads after the workers finish. The [Swarm walkthrough](modules/swarm.md#inspect-a-vectoradd-run) shows where to find both in the workbench.

## Where Trellis already supports spatial reasoning

**Storage and traversal.** `Arr` and `MutArr` name borrowed contiguous views, `Buff` owns a fixed-capacity heap allocation, and `Stash` builds a growing sequence. `USeg`, `Traverse`, `TraverseMut`, and `Span` give range, mutation, and early-exit patterns familiar forms. Keep these distinctions. A fixed-capacity buffer can still allocate when constructed, and a traversal closure can still allocate or write elsewhere. The names provide a starting point for review. `src/pedestel/silo/arr.rs` · `src/pedestel/silo/buff.rs:120` · `src/pedestel/silo/stash.rs:14` · `src/pedestel/silo/traits.rs:8`.

**Ownership and scheduling.** Flock's `CpuOutputPartition` pairs a mutable view with a global index base. The partition can be consumed and split into disjoint regions. Heist's scoped execution joins workers before returning. This gives a reviewer a concrete picture of who can write each range and when control returns to the caller. Swarm's `IComputeBackend` likewise keeps backend-specific buffer and kernel types explicit through associated types. `src/skene/flock/kernel.rs:10` · `src/skene/heist/scoped.rs:63` · `src/skene/swarm/backend.rs:14`.

**Topology and time.** Fenst already draws topology from connected components, and Karst has a bounded cycle trace for ingress and egress state. Those are two useful models for a future code review view. A static graph can show possible routes and access rights. A trace can show which route a specific run took. `src/parvis/fenst/circuit_layout.rs:272` · `src/atrium/karst/fabric.rs:57`.

## What to check in the implementation

**Compare the planned range with the actual write.** For `VectorAdd`, `StandardOpDescriptor` declares two read-only inputs and one writable output. Each holds 32-bit floating-point numbers (`f32`). The three buffers must be distinct. `ValidateAndPlan` calculates how many positions the request and all three buffers can support. The CPU implementation calculates this limit again and passes only the first part of the output to `CpuOutputPartition`. Check both calculations when reviewing a change. [Operation descriptor](../src/skene/swarm/ops.rs) · [CPU dispatch](../src/skene/swarm/cpu.rs)

**Storage shape and byte layout need different levels of precision.** Silo's pointer-backed types describe ownership and contiguity, while comments such as the exact size of `Arr` need a target-specific check before a reviewer can rely on them. Reserve fixed offsets and alignment assertions for boundaries that consume bytes directly. The viewport already uses an explicit representation and a `Pod` derive for its uniform record. Check the consumer's layout too when that record crosses a shader boundary. `src/pedestel/silo/arr.rs:10` · `src/skene/swarm/viewport.rs:27`. [Rust Reference on type layout](https://doc.rust-lang.org/reference/type-layout.html)

**Follow the borrow back to the owner.** A shared `Arr` lets code read the input. A `MutArr` gives the holder exclusive access to the output. Where a view starts from a raw pointer, check what keeps the storage alive, how many elements are initialized, and who else can access them. [Silo views](../src/pedestel/silo/arr.rs) · [Data abstraction review](data-abstraction-review.md)

## Review a VectorAdd run

With the [Trellis Rust toolchain](README.md#run-one-small-check) installed, run the example from the repository root. The `-t` flag enables the test assertions.

```powershell
cargo run -- -t SwarmVectorAddExample
```

Expect one passing test. The example requests 64 positions in one workgroup, a batch of calculations. The shorter input limits that batch to two active positions. Each number takes four bytes, so the plan reports `0..8` for each buffer. That means bytes 0 through 7.

```mermaid
flowchart LR
    A[Input A read f32] --> K[VectorAdd per index]
    B[Input B read f32] --> K
    K --> O[Output write active prefix]
    O --> J[Join workers on scoped path]
```

The test first supplies the same buffer for both inputs. It checks that the operation rejects the request and all four output values still equal `-1`. It then supplies distinct buffers and checks for `[11.0, 22.0, -1.0, -1.0]` after the workers join. [Swarm tests](../src/skene/swarm/_tests.rs) · [Compute review roadmap](plans/remaining-implementation-roadmap.md#expose-the-swarm-review-record)
