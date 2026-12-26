# Chapter 3 — `skene`: Parallel Execution and Compute Backends

- **Estimated Runtime:** ~8 minutes
- **Audience:** Beginners interested in multi-threading and GPU compute without data races
- **Prerequisites:** Chapter 2 (`Arr`, `MutArr`, `USeg`)
- **Companion Files:** [src/skene/flock/kernel.rs](../../src/skene/flock/kernel.rs), [src/skene/heist/](../../src/skene/heist/), [src/skene/swarm/](../../src/skene/swarm/), [src/skene/symph/](../../src/skene/symph/)

## Learning Goals
- Picture **`CpuOutputPartition`**—Trellis's reference pattern for safe parallel writes.
- Understand how `heist` runs background work with cooperative cancellation.
- See how `swarm` shares one explicit binding contract across CPU, WebGPU, and CUDA.

---

## Script

### [00:00 – 01:00] The Parallelism Problem
**[VISUAL / ON-SCREEN]**
Animation of four painters all trying to paint the same square of a wall at once (messy overlap), then four painters each handed a taped, labeled, non-overlapping vertical strip (`[0..250]`, `[250..500]`, `[500..750]`, `[750..1000]`). Title: **Chapter 3: `skene` — Execution and Compute**.

**[NARRATION]**
Running work on multiple CPU cores or a GPU is easy to get wrong. If two workers write to the same output slot at the same time, you get a data race—silent garbage that changes from run to run.
Trellis solves this by making ownership of the output range unmistakable in code.

---

### [01:00 – 03:30] The Reference Pattern: `CpuOutputPartition`
**[VISUAL / ON-SCREEN]**
Show a horizontal array bar divided cleanly in half:
`Global base: 0 | [0..4)` split into:
- Left partition: `base = 0, range = [0..4)` (amber box)
- Right partition: `base = 4, range = [4..8)` (amber box)
Add a vertical green bar at the end labeled **Scoped Join**.

**[NARRATION]**
Meet **`CpuOutputPartition`** in `flock/kernel.rs`. It is the single most important pattern in the entire Trellis codebase.
A `CpuOutputPartition` owns **one disjoint mutable range** of an output buffer and remembers its **global index base**.
When you split it in two, Rust's borrow checker *proves* at compile time that the left half and right half do not overlap.
Each worker updates only its own slice using `ForEach( |global_idx, slot| ... )`. Notice it still receives the *global* index—so a formula that depends on position works identically whether it runs on one thread or eight.
And scoped workers must all finish and join before the function returns.

**[CALLOUT / TEXT OVERLAY]**
`CpuOutputPartition = exclusive range + global index base + scoped join`

---

### [03:30 – 05:15] `heist`: Work-Stealing and Cancellation
**[VISUAL / ON-SCREEN]**
Diagram of a `PriorityScheduler` feeding 4 worker lanes. One worker finishes early and "steals" a queued job from a busy lane. A red `CancellationToken` flag flips from `false` to `true`, and the job exits cleanly at its next checkpoint.

**[NARRATION]**
For asynchronous jobs—like extruding a sketch while you keep panning the camera, or loading a huge point cloud—Trellis uses **`heist`**.
`heist` runs a work-stealing thread pool without pulling in `tokio`. Jobs carry a priority and a **`CancellationToken`**. If you edit your sketch or close the tab, the token flips, the worker stops cleanly at its next checkpoint, and the workbench ignores any late result from the old revision.

**[CALLOUT / TEXT OVERLAY]**
`No tokio · Cooperative CancellationToken · PriorityScheduler`

---

### [05:15 – 07:15] `symph`, `drove`, and `swarm` (CPU / WGPU / CUDA)
**[VISUAL / ON-SCREEN]**
Three parallel lanes labeled **CPU**, **WGPU (Vulkan/DX12/Metal)**, and **CUDA**, all fed by the same `StandardOpDescriptor` box on the left and producing identical output vectors on the right.

**[NARRATION]**
At the top of `skene`, **`symph`** defines clean reference element-wise math (like vector add, double, Collatz, and camera projection), **`drove`** wraps host/device execution artifacts, and **`swarm`** runs those operations on your chosen backend: CPU, WebGPU (`wgpu`), or CUDA.

The key guarantee is **parity with explicit metadata**. `swarm` never guesses what a shader does from its filename. Every dispatch carries a validated descriptor, checks distinct input/output bindings, rejects overflowing dimensions, and can be verified directly against the serial `symph` CPU reference.

**[CALLOUT / TEXT OVERLAY]**
`Same StandardOpDescriptor → CPU, WGPU, or CUDA → checked against symph reference`

---

### [07:15 – 08:00] Recap & Next Chapter
**[VISUAL / ON-SCREEN]**
Show the `ViewportGpu` command on screen, then highlight **`atrium / xeom`** on the four-layer map.

**[NARRATION]**
If you have a graphics adapter, you can even run Swarm's hardware tests yourself with `$env:TRELLIS_GPU_TEST='1'`.
Now that we have safe data and safe execution, **Chapter 4** enters **`atrium`** with exact double-precision 3D geometry in **`xeom`**.

---

## Chapter Recap & Exercise
- **Check your understanding:** What are the four guarantees of `CpuOutputPartition`? (*Disjoint ownership, non-overlapping split, preserved global index base, joined scoped workers before return.*)
- **Try it:** Run `cargo test -p trellis --lib -- CpuDeviceScoped` to see partitioned CPU execution verified across Collatz, Double, and VectorAdd.

---

## Exhaustive Module, File & Data-Structure Reference

### Complete File Inventory (`src/skene/`)

| Module | File | Responsibility |
| --- | --- | --- |
| `flock` | `mod.rs`, `kernel.rs`, `_tests.rs` | `CpuOutputPartition` owning a disjoint mutable output range, preserving global index base, splitting without overlap, and joining scoped workers. |
| `heist` | `atelier.rs`, `atelierinfo.rs` | `Atelier` worker pool container and runtime diagnostics. |
| `heist` | `maestro.rs`, `worker.rs`, `placement.rs`, `scoped.rs` | `Maestro` task dispatcher, work-stealing `Worker` loop, core placement, and scoped joins (`std::thread::scope`). |
| `heist` | `choretree.rs`, `corochore.rs` | Hierarchical task trees and coroutine chores. |
| `heist` | `scheduler.rs`, `token.rs` | `PriorityScheduler`, `PriorityJob`, `JobPriority`, and cooperative `CancellationToken`. |
| `heist` | `mod.rs`, `_tests.rs` | Re-exports, work-stealing wrap checks, and worker panic poisoning tests. |
| `symph` | `mod.rs`, `compute.rs`, `compshade.rs`, `vertshade.rs`, `_tests.rs` | Serial CPU reference kernels (`Collatz`, `VectorAdd`, `Double`, `VertexTransformPos`, `PreparedCameraProjection`, `WangHash`). |
| `drove` | `mod.rs`, `compute.rs`, `composite.rs`, `geometry.rs`, `src/lib.rs`, `src/compute.rs`, `src/composite.rs`, `src/geometry.rs` | Execution artifact wrappers combining compute, composite, and geometry payloads. |
| `swarm` | `mod.rs`, `traits.rs`, `backend.rs`, `ops.rs`, `engine.rs`, `labels.rs` | `StandardOpDescriptor`, explicit backend contracts, buffer-lock permutation safety, and `SwarmEngine`. |
| `swarm` | `cpu.rs`, `wgpu_engine.rs`, `cuda_engine.rs`, `cuda_affine.rs` | Concrete CPU, WebGPU (`wgpu`), and CUDA (`nvrtc`/oxide) compute backends with parity against `symph`. |
| `swarm` | `viewport.rs`, `transparency.rs`, `_tests.rs` | GPU viewport primitive resolution (`Solid`, `Solid+edges`, `Wire`, `Points`), transparency pass gating, and `ViewportGpu` readback tests. |

### Data Flow Diagram

```mermaid
flowchart LR
    Desc["StandardOpDescriptor (ops.rs)"] --> Engine["SwarmEngine (engine.rs)"]
    Engine --> CPU["cpu.rs + CpuOutputPartition (flock/kernel.rs)"]
    Engine --> WGPU["wgpu_engine.rs (Vulkan/DX12/Metal)"]
    Engine --> CUDA["cuda_engine.rs / cuda_affine.rs"]
    CPU --> Check["Parity check vs symph (compute.rs)"]
    WGPU --> Check
    CUDA --> Check
    Token["CancellationToken (token.rs)"] --> Sched["PriorityScheduler (scheduler.rs)"]
    Sched --> Workers["Atelier / Maestro / Worker"]
```
