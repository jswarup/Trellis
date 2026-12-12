# Swarm: Compute Abstraction & GPU Acceleration

## What does it mean to dispatch a calculation?

Imagine adding two lists element by element. With `[1, 2]` and `[10, 20]` as inputs, the desired output is `[11, 22]`. A kernel describes the work done at each position. A dispatch asks an execution backend to run that kernel over the requested positions. The backend is the part that knows how to carry out the request on a particular kind of processor.

Follow the input buffers, the selected operation, and the output buffer through the compute sections. The viewport sections use graphics hardware for a different job, drawing pixels in a window. For the details of writing separate output ranges on the host processor, see [Flock](flock.md).

### Follow a calculation from inputs to output

The `VectorAdd` example needs three buffers, or blocks of storage. The first two contain values to read. The third contains output slots to write. At index 0, the kernel reads one value from each input, adds them, and writes the sum to index 0 in the output. Index 1 follows the same rule with its own pair of values. The caller must also know when the backend has finished writing so it can read the result.

From the repository root, run `cargo run -- -t Swarm::CpuDeviceVectorAddOp`. Expect one passing case that compares output values with the sums of its input pairs. `SwarmEngine::Auto()` selects the CPU. An application or test can explicitly request a wgpu compute device when a compatible adapter is available. [Vector addition tests](../../src/salvus/swarm/_tests.rs) · [Backend selection](../../src/salvus/swarm/engine.rs)

### Inspect a VectorAdd run

Open **Examples > Swarm > SwarmVectorAddExample** and choose **Run example**. In **Compute review**, look for two active elements. One input contains four numbers and the other contains two, so only the first two positions have both operands. Each number occupies four bytes, so the review shows bytes `0..8` for each buffer, with byte 8 marking the end of the range. The first two buffers are read and the output buffer is written.

The output starts as `[-1, -1, -1, -1]`. After the CPU workers join, it reads `[11, 22, -1, -1]`. Open the result from **Output** to return to the same completed run. To compare the command-line result, run `cargo run --offline -- -t SwarmVectorAddExample` from the repository root with the pinned Rust toolchain and cached dependencies. The command prints the same ranges and output and reports one passing test. [Example fixture](../../src/salvus/swarm/_tests.rs) · [Retained workbench view](../../src/parvis/fascia/examples_workspace.rs)

**Path:** [`src/salvus/swarm/`](../../src/salvus/swarm/)\
**Crate Member:** `trellis::swarm`  
**Status:** Unified Compute & GPU Acceleration Subsystem

---

## 1. Module Overview & Mission

`IComputeBackend` gives shared names to operations such as creating a buffer, compiling a kernel, and dispatching it. The CPU option can run a kernel on the calling thread or use the scoped execution path for partitioned work. `WgpuComputeEngine` offers explicit GPU compute through wgpu. It needs an available adapter and a kernel and bindings that it supports. The viewport uses wgpu’s render pipeline to produce images of meshes and point clouds for Fascia.

### Design Principles
- **Backend Polymorphism (`IComputeBackend`)**: Unified kernel dispatch, buffer allocation, and memory transfers regardless of whether the hardware target is CPU, Vulkan, Metal, DX12, or WebGPU.
- GPU compute submits commands through a wgpu queue. To inspect a result on the CPU, the engine copies data to a staging buffer and waits for it to become readable.
- GPU tests check the operations and inputs in their fixtures and require hardware opt-in. [Swarm tests](../../src/salvus/swarm/_tests.rs)

---

## 2. Component Hierarchy & File Map

```mermaid
flowchart TD
    subgraph ComputeOrchestration
        Engine[engine.rs: SwarmEngine]
        Ops[ops.rs: StandardOp & StandardOpKernelSource]
        Labels[labels.rs: StandardOpLabel]
    end
    subgraph Backends
        Backend[backend.rs: IComputeBackend]
        CpuDevice[cpu.rs: ComputeDevice CPU Backend]
        WgpuEngine[wgpu_engine.rs: WgpuComputeEngine, WgpuReadback]
        CudaEngine[cuda_engine.rs: CudaOxideEngine]
        Traits[traits.rs: ComputeBuffer, ComputeKernel, WorkgroupDim]
    end
    subgraph GraphicsRenderer
        Viewport[viewport.rs: ViewportRenderer, ViewFrame]
        Transparency[transparency.rs & labels.rs]
    end

    Engine --> Backend
    CpuDevice -.->|implements| Backend
    WgpuEngine --> Ops
    WgpuEngine --> Traits
    Backend --> Traits
    Ops --> Traits
    Viewport --> Traits
```

| File | Primary Types & Functions | Description |
|---|---|---|
| `engine.rs` | `SwarmEngine` | Compute orchestration through `ExecuteOp`, `DispatchWith`, and `ExecuteWith`. |
| `backend.rs` | `IComputeBackend` | Trait defining backend capabilities: device creation, buffer allocation, kernel compilation, and dispatch. |
| `cpu.rs` | `ComputeDevice` | Default CPU compute backend executing kernels across host cores via `heist` or serial fast paths. |
| `wgpu_engine.rs` | `WgpuComputeEngine`, `WgpuKernel`, `WgpuReadback` | Native WGPU compute pipeline engine compiling WGSL/SPIR-V shaders, dispatching GPU passes, and reading back staging buffers. |
| `cuda_engine.rs` | `CudaOxideEngine`, `CudaBuffer`, `CudaKernel`, `CudaProgram`, `CudaStream` | Dynamic Windows CUDA Driver + NVRTC compute backend (`IComputeBackend` + `ISwarmBufferRef`). |
| `cuda_affine.rs` | `CudaPreparedAffine`, `K_AFFINE_RELU_PTX` | Pinned-host non-blocking CUDA affine+ReLU and linear runner using bundled PTX. |
| `traits.rs` | `ComputeBuffer`, `ComputeKernel`, `WorkgroupDim`, `BackendKind`, `KernelSource`, `BufferUsage`, `SwarmError` | Abstract compute types representing linear memory allocations, compiled kernels, and grid dimensions. |
| `ops.rs` | `ISwarmBufferRef`, `StandardOp`, `StandardOpDescriptor`, `StandardOpKernelSource` | Authoritative binding contracts, dispatch validation (`ValidateAndPlan`), and WGSL/PTX/CPU sources. |
| `viewport.rs` | `ViewportRenderer`, `ViewFrame`, `RenderMode` | WGPU 3D graphics renderer handling camera uniforms, vertex buffers, offscreen textures, and composite passes. |
| `transparency.rs`, `labels.rs` | `Transparency`, `TransparencyTargets`, `LabelRenderer`, `GpuLabels` | Private viewport submodules for WBOIT compositing and world-space label rendering using `symph/*.wgsl`. |

---

## 3. Core Data Structures & Types

### 3.1 `WgpuComputeEngine` (Direct GPU Compute)
`TryNew()` returns an engine when wgpu provides a compatible adapter and device. `New()` presents failure as a `SwarmError`, and `WithDevice` accepts an existing device and queue. The engine implements the backend operations for creating storage, compiling a supported compute pipeline, dispatching work, and reading results into CPU-visible memory. [Wgpu compute engine](../../src/salvus/swarm/wgpu_engine.rs)

### 3.2 `WorkgroupDim`
Specifies 3D dispatch dimensions through constructors and read accessors:
```rust
let dim = WorkgroupDim::New( 4, 2, 1);
assert_eq!( dim.X(), 4);
assert_eq!( dim.Y(), 2);
assert_eq!( dim.Z(), 1);
```

### 3.3 `ComputeBuffer` & `ComputeKernel`
- **`ComputeBuffer`**: Owns memory allocations behind type-safe handles with bounds checking.
- **`ComputeKernel`**: Encapsulates a compiled shader or host function pointer, retaining metadata such as `StandardOp`.

---

## 4. Feature-by-Feature Deep Dive

### 4.1 Native WGPU Compute Engine (`wgpu_engine.rs`)
Directly drives GPU compute hardware:
1. **Device initialization.** Requests an adapter and device through wgpu.
2. **Shader Compilation**: Converts WGSL shaders (or SPIR-V compiled from `drove`) into native GPU shader modules.
3. **Bind Group Layouts**: Automatically creates bind group entries for input storage buffers (`read_only_storage`) and output storage buffers (`storage`).
4. **Compute Pass Execution**: Encodes compute passes, binds buffers, sets workgroup counts, and submits command buffers to `wgpu::Queue`.
5. **Readback.** Copies results into a buffer the CPU can map and read.

### 4.2 Built-In CPU Compute Device (`cpu.rs`)
CPU compilation accepts `KernelSource::Cpu` closures or explicit standard operation sources. Provides two execution modes:
- **Serial `Dispatch`**: Runs on the calling thread for low-latency small-batch tasks.
- **Parallel `DispatchScoped`.** Uses Heist scoped workers and gives each one a disjoint output region through `flock::CpuOutputPartition`.

### 4.3 Interactive 3D Viewport (`viewport.rs`)
The viewport translates user camera manipulations from `fascia` into GPU rendering passes:
- Compiles mesh and point cloud pipelines from `symph/viewport.wgsl`.
- Dynamically updates camera view-projection uniforms each frame.
- Renders to offscreen textures for smooth integration with the Iced UI shell.

---

## 5. Integration Boundaries

- **Upstream Dependencies**: `wgpu`, `silo` (`Buff`), `symph` (camera projections), `drove` (SPIR-V generation).
- **Downstream Consumers**:
  - `karst::vpu`: Executes vector compute operations on memory channels.
  - `fascia::geometry_view`: Displays 3D meshes and point clouds in the viewport canvas.
