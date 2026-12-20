// mod.rs ---------------------------------------------------------------------------------------------------------
#[cfg( feature = "tests")]
pub mod _tests;
pub mod backend;
pub mod cpu;
pub mod cuda_engine;
pub mod engine;
#[cfg( feature = "gpu-wgpu")]
pub mod viewport;
pub mod ops;
pub mod traits;
#[cfg( feature = "gpu-wgpu")]
pub mod wgpu_engine;
pub use backend::IComputeBackend;
pub use cpu::{ ComputeDevice, CpuDevice, IComputeDevice };
pub use cuda_engine::{ CudaArg, CudaBuffer, CudaFunction, CudaKernel, CudaOxideEngine, CudaProgram, CudaStream };
pub use engine::SwarmEngine;
pub use ops::{ BindingRangeRecord, ISwarmBufferRef, OperationReviewRecord, StandardOp, StandardOpCpuKernelFn, StandardOpDescriptor, StandardOpEntryPoint, StandardOpKernelSource, StandardOpLabel, StandardOpPtx, StandardOpWgsl };
pub use traits::{ BackendKind, BufferUsage, ComputeBuffer, ComputeKernel, CpuBuffer, CpuKernel, CpuKernelFn, IComputeBuffer, IComputeKernel, KernelSource, KernelSourceKind, SwarmError, SwarmErrorKind, WorkgroupDim };
#[cfg( feature = "gpu-wgpu")]
pub use wgpu_engine::{ WgpuComputeEngine, WgpuKernel, WgpuReadback };

// Compute backend contracts, standard operations, and engine exports.

//-------------------------------------------------------------------------------------------------
