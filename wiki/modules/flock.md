# Flock: CPU Kernel Implementations & Data Partitioning

## Give each worker somewhere to write

Suppose four output positions have global indexes 10, 11, 12, and 13. A `CpuOutputPartition` with base 10 and length four describes the whole writable region. Calling `SplitAt(2)` consumes that partition and gives back two. The left one covers 10 and 11. The right one starts at 12, even though 12 is the first item in its local view.

Now two workers can fill their respective positions without overwriting each other. `ExecuteScoped` waits for the workers before returning, so the caller knows when it can use the completed output. This small example explains why the code tracks both a writable view and a global base.

**Path:** [`src/salvus/flock/`](../../src/salvus/flock/)\
**Crate Member:** `trellis::flock`  
**Status:** Compute & Kernel Framework

---

## 1. Follow six values through a split

Start with six writable slots, all holding zero. Suppose they represent the part of a larger calculation that begins at global index 10. The caller owns the six values. It lends a writable view to `CpuOutputPartition::New` and supplies 10 as the global base. The partition now carries both the permission to write and the information needed to interpret the positions.

Call `SplitAt(2)`. The argument counts how many elements go to the left. The operation consumes the original partition, so the caller now has two smaller permissions to hand out. Here is what each holder can see.

| Partition | Local positions | Global positions | Count |
| --- | --- | --- | --- |
| Left | 0, 1 | 10, 11 | 2 |
| Right | 0, 1, 2, 3 | 12, 13, 14, 15 | 4 |

Ask each holder to call `ForEach` and store the supplied global index into the current slot. The first slot on the right receives **12**. Once both borrows end, the owner sees `[10, 11, 12, 13, 14, 15]` in the original array. No one needs to concatenate two temporary arrays. The split changed who could write which locations.

From the repository root, run `cargo run -- -t Flock::CpuOutputPartitionSplitsDisjointRanges`. The test checks both bases, both counts, and all six final values. It exercises the split in a single thread, which lets you understand the data layout before adding scheduling. [Partition implementation](../../src/salvus/flock/kernel.rs) · [Flock tests](../../src/salvus/flock/_tests.rs)

## 2. Hand the work to threads

A thread is an independently scheduled sequence of work. Two threads can safely use the partitions above because their writable slots do not overlap. The remaining question is when the caller can use the completed values. `ExecuteScoped` takes a Heist `ScopedExecutor`, lends partitions to its workers, and returns after the workers finish. The scope gives the output borrow an end the caller can identify.

Read the handoff as a timeline. Before the call, the caller owns the output storage and can create a mutable view. During the call, each worker can write the positions covered by its partition. The caller waits while the workers have those borrows. At return, the workers have joined, meaning they have finished and their temporary access has ended. The caller can now inspect the original storage and see every worker’s writes.

The scoped test uses 96 slots, a global base of 10, and three workers. Each worker writes the global index plus 1,000 times its worker number. Predict what happens at the boundary between the first two groups of 32. Slot 31 receives 41 from worker zero. Slot 32 has global index 42 and receives 1,042 from worker one. That difference lets the test check placement as well as completion. Run `cargo run -- -t Flock::CpuOutputPartitionExecutesInScopedHeistWorkers` to check the full array. [Scoped executor](../../src/salvus/heist/scoped.rs) · [Test inputs and expected values](../../src/salvus/flock/_tests.rs)

## 3. What work does a kernel do?

A kernel is the calculation to perform for a given position. For vector addition, imagine inputs `[2, 5]` and `[10, 20]`. At index zero the kernel adds 2 and 10 and writes 12. At index one it adds 5 and 20 and writes 25. The result is `[12, 25]`. Each calculation needs its input values and somewhere to put its answer.

`StandardOpCpuKernelFn` (returning `CpuKernelFn`) selects the CPU function for a standard operation, while `CpuOutputPartition` also exposes `GlobalBase`, `Count`, `ForEachScoped`, and `IntoOutput` alongside `SplitAt` and `ExecuteScoped`. `VectorAdd` reads two inputs. `Double` reads a floating-point value already in the output and doubles it in place. `Collatz` counts steps in a number sequence. `PointCloud` generates point data, and `CameraTransform` transforms points for a camera. To follow one operation into the code, start at its name and identify the reads, the bounds check, and the write. [Kernel functions](../../src/salvus/flock/kernel.rs)

For the component that requests a calculation and manages compute resources, continue to [Swarm](swarm.md). For the storage behind the writable view, see [Silo](silo.md). · [Project Reference](../project-reference.md#22-flock-srcsalvusflock)
