// backend.rs ------------------------------------------------------------------------------------------------------
//! Backend-neutral compute contract used by Swarm.
//!
//! The associated buffer and kernel types are intentional. Rust-GPU uses
//! wgpu-backed resources, while cuda-oxide owns CUDA buffers and streams. A
//! single CPU-shaped buffer type would force either backend to copy through
//! host memory or expose unsafe handles to the rest of the application.

use crate::silo::Arr;
use crate::swarm::ops::{ StandardOp, StandardOpEntryPoint, StandardOpKernelSource };
use crate::swarm::traits::{ BufferUsage, KernelSource, SwarmError, WorkgroupDim };

// Backend-associated buffer/kernel contracts for allocation, dispatch, and synchronization.

/// Backend contract for allocating buffers, compiling kernels, and dispatching work.
/// Associated resource types preserve the backend's ownership model.
/// Synchronize waits for submitted work to complete.
pub trait IComputeBackend
{
    type Buffer;
    type Kernel;

    fn Backend(&self) -> super::BackendKind;
    fn EntryPoint(&self, op: StandardOp) -> &'static str
    {
        StandardOpEntryPoint( op, self.Backend())
    }

    // Resolve the standard operation's kernel source for this backend
    fn Source(&self, op: StandardOp) -> Result<KernelSource, SwarmError>
    {
        StandardOpKernelSource( op, self.Backend())
    }

    // Create buffer
    fn CreateBuffer(
        &self, label: &str, size: usize, usage: BufferUsage,
    ) -> Result<Self::Buffer, SwarmError>;

    // Create buffer init
    fn CreateBufferInit(
        &self, label: &str, data: Arr<'_, u8>, usage: BufferUsage,
    ) -> Result<Self::Buffer, SwarmError>;

    // Compile kernel
    fn CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result<Self::Kernel, SwarmError>;

    // Dispatch the prepared compute work
    fn Dispatch(
        &self, kernel: &Self::Kernel, buffers: Arr<'_, &Self::Buffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError>;

    // Wait for submitted device work to complete
    fn Synchronize(&self) -> Result<(), SwarmError>;
}

//-------------------------------------------------------------------------------------------------
