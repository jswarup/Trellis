// cpu.rs --------------------------------------------------------------------------------------
// cpu.h ----------------------------------------------------------------------------------------------------------------------

use crate::heist::atelier::Atelier;
use crate::heist::ScopedExecutor;
use crate::silo::{Arr, Buff, USeg};
use crate::symph::{CameraProjection, CameraUniforms, Vec3};
use crate::flock::{ CpuOutputPartition, StandardOpCpuKernelFn };
use crate::swarm::ops::{StandardOp, StandardOpLabel};
use crate::swarm::traits::{
    BackendKind, BufferUsage, ComputeBuffer, ComputeKernel, KernelSource, KernelSourceKind,
    SwarmError, WorkgroupDim,
};
use crate::swarm::backend::IComputeBackend;
use crate::symph::{ Collatz, HashToFloat, WangHash };
use std::sync::Arc;

// CPU compute-device dispatch with borrowed inputs and disjoint scoped output partitions.

//-----------------------------------------------------------------------------------------------------------------------------

/// CPU compute device carrying its backend selection and worker count.
/// Executes SIMT kernels over host worker threads and reports unsupported hardware backend requests.
/// Modeled directly from Trellis swarm/cpu.h.
pub struct ComputeDevice {
    _Backend: BackendKind,
    _WorkerCount: u32,
}

//-----------------------------------------------------------------------------------------------------------------------------

impl Default for ComputeDevice {
    // Construct the default ComputeDevice
    fn default() -> Self {
        Self::New()
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

impl ComputeDevice {
    // Construct ComputeDevice
    pub fn New() -> Self {
        Self {
            _Backend: BackendKind::Cpu,
            _WorkerCount: Atelier::DefaultThreadCount(),
        }
    }

    // Construct with workers
    pub fn WithWorkers(workers: u32) -> Self {
        Self {
            _Backend: BackendKind::Cpu,
            _WorkerCount: workers.max(1),
        }
    }

    // Construct with backend
    pub fn WithBackend(backend: BackendKind, workers: u32) -> Self {
        Self {
            _Backend: backend,
            _WorkerCount: if workers > 0 {
                workers
            } else {
                Atelier::DefaultThreadCount()
            },
        }
    }
    pub fn Backend(&self) -> BackendKind {
        self._Backend
    }
    pub fn WorkerCount(&self) -> u32 {
        self._WorkerCount
    }

    // Double kernel
    pub fn DoubleKernel() -> ComputeKernel {
        ComputeKernel::Standard(
            StandardOpLabel(StandardOp::Double),
            StandardOp::Double,
            "main",
            BackendKind::Cpu,
            Some(StandardOpCpuKernelFn(StandardOp::Double)),
        )
    }

    // Vector add kernel
    pub fn VectorAddKernel() -> ComputeKernel {
        ComputeKernel::Standard(
            StandardOpLabel(StandardOp::VectorAdd),
            StandardOp::VectorAdd,
            "main",
            BackendKind::Cpu,
            Some(StandardOpCpuKernelFn(StandardOp::VectorAdd)),
        )
    }

    // Collatz kernel
    pub fn CollatzKernel() -> ComputeKernel {
        ComputeKernel::Standard(
            StandardOpLabel(StandardOp::Collatz),
            StandardOp::Collatz,
            "main",
            BackendKind::Cpu,
            Some(StandardOpCpuKernelFn(StandardOp::Collatz)),
        )
    }

    // Point cloud kernel
    pub fn PointCloudKernel() -> ComputeKernel {
        ComputeKernel::Standard(
            StandardOpLabel(StandardOp::PointCloud),
            StandardOp::PointCloud,
            "pts_pointcloud_cs",
            BackendKind::Cpu,
            Some(StandardOpCpuKernelFn(StandardOp::PointCloud)),
        )
    }

    // Camera transform kernel
    pub fn CameraTransformKernel() -> ComputeKernel {
        ComputeKernel::Standard(
            StandardOpLabel(StandardOp::CameraTransform),
            StandardOp::CameraTransform,
            "camera_transform_cs",
            BackendKind::Cpu,
            Some(StandardOpCpuKernelFn(StandardOp::CameraTransform)),
        )
    }

    // Create buffer
    pub fn CreateBuffer(&self, label: &str, size: usize, usage: BufferUsage) -> ComputeBuffer {
        ComputeBuffer::New(label, size, usage, self._Backend)
    }

    // Create buffer init
    pub fn CreateBufferInit(
        &self, label: &str, data: Arr<'_, u8>, usage: BufferUsage,
    ) -> ComputeBuffer {
        ComputeBuffer::WithData(label, data, usage, self._Backend)
    }

    // Compile kernel
    pub fn CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result<ComputeKernel, SwarmError> {
        if self._Backend != BackendKind::Cpu
        {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        if source.Kind() != KernelSourceKind::CpuClosure
        {
            return Err( SwarmError::InvalidKernelSource(
                "CPU execution requires a CPU closure or explicit standard operation"));
        }
        return Ok( match source.StandardOp() {
            Some( op) => ComputeKernel::Standard(
                label, op, entry_point, self._Backend, source.Closure().cloned()),
            None => ComputeKernel::New(
                label, entry_point, self._Backend, source.Closure().cloned()),
        });
    }

    // Dispatch standard double
    fn DispatchStandardDouble(
        &self, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim, executor: Option<&ScopedExecutor>,
    ) -> Result<(), SwarmError> {
        if buffers.Len() != 1 {
            return Err( SwarmError::ExecutionError( "Double requires exactly one read-write buffer"));
        }
        if dim.Y() != 1 || dim.Z() != 1 {
            return Err( SwarmError::ExecutionError( "Double requires linear CPU dispatch dimensions"));
        }
        let     invocations = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        let     buffer = buffers[0];
        if !buffer.Size().is_multiple_of( std::mem::size_of::< f32>()) {
            return Err( SwarmError::BufferError( "Double requires an f32-aligned buffer size"));
        }
        buffer.WithMut( |mut raw| {
            let     values = raw.CastMutArr::< f32>();
            let     count = invocations.min( values.Len());
            let     ( active, _remaining) = values.SplitAt( count);
            let     mut output = CpuOutputPartition::New( 0, active);
            let     executor = executor.copied().unwrap_or_else( || ScopedExecutor::New( 1));
            output.ForEachScoped( &executor, |_idx, value| *value *= 2.0);
        })?;
        Ok( ())
    }

    // Dispatch standard collatz
    fn DispatchStandardCollatz(
        &self, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim, executor: Option<&ScopedExecutor>,
    ) -> Result<(), SwarmError> {
        if buffers.Len() != 2 {
            return Err( SwarmError::ExecutionError( "Collatz requires one input and one output buffer"));
        }
        if dim.Y() != 1 || dim.Z() != 1 {
            return Err( SwarmError::ExecutionError( "Collatz requires linear CPU dispatch dimensions"));
        }
        let     invocations = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        buffers[0].WithInputOutput( buffers[1], |input_raw, mut output_raw| -> Result< (), SwarmError> {
            if !input_raw.Len().is_multiple_of( std::mem::size_of::< u32>() as u32)
                || !output_raw.Len().is_multiple_of( std::mem::size_of::< u32>() as u32)
            {
                return Err( SwarmError::BufferError( "Collatz requires u32-sized buffers"));
            }
            let     input = input_raw.CastArrFrom::< u32>();
            let     output = output_raw.CastMutArr::< u32>();
            let     count = invocations.min( input.Len()).min( output.Len());
            let     ( active, _remaining) = output.SplitAt( count);
            let     mut partition = CpuOutputPartition::New( 0, active);
            let     executor = executor.copied().unwrap_or_else( || ScopedExecutor::New( 1));
            partition.ForEachScoped( &executor, |index, value| *value = Collatz( input[index]));
            Ok( ())
        })??;
        Ok( ())
    }

    // Dispatch standard vector add
    fn DispatchStandardVectorAdd(
        &self, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim, executor: Option<&ScopedExecutor>,
    ) -> Result<(), SwarmError> {
        if buffers.Len() != 3 {
            return Err( SwarmError::ExecutionError( "VectorAdd requires two inputs and one output buffer"));
        }
        if dim.Y() != 1 || dim.Z() != 1 {
            return Err( SwarmError::ExecutionError( "VectorAdd requires linear CPU dispatch dimensions"));
        }
        let     invocations = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        buffers[0].WithInputsOutput(
            buffers[1], buffers[2],
            |a_raw, b_raw, mut output_raw| -> Result< (), SwarmError> {
                let     word_size = std::mem::size_of::< f32>() as u32;
                if !a_raw.Len().is_multiple_of( word_size)
                    || !b_raw.Len().is_multiple_of( word_size)
                    || !output_raw.Len().is_multiple_of( word_size)
                {
                    return Err( SwarmError::BufferError( "VectorAdd requires f32-sized buffers"));
                }
                let     a = a_raw.CastArrFrom::< f32>();
                let     b = b_raw.CastArrFrom::< f32>();
                let     output = output_raw.CastMutArr::< f32>();
                let     count = invocations.min( a.Len()).min( b.Len()).min( output.Len());
                let     ( active, _remaining) = output.SplitAt( count);
                let     mut partition = CpuOutputPartition::New( 0, active);
                let     executor = executor.copied().unwrap_or_else( || ScopedExecutor::New( 1));
                partition.ForEachScoped( &executor, |index, value| *value = a[index] + b[index]);
                Ok( ())
            },
        )??;
        Ok( ())
    }

    // Dispatch standard point cloud
    fn DispatchStandardPointCloud(
        &self, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError> {
        if buffers.Len() != 1 {
            return Err( SwarmError::ExecutionError( "PointCloud requires exactly one output buffer"));
        }
        if dim.Y() != 1 || dim.Z() != 1 {
            return Err( SwarmError::ExecutionError( "PointCloud requires linear CPU dispatch dimensions"));
        }
        let     invocations = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        buffers[0].WithMut( |mut raw| -> Result< (), SwarmError> {
            if !raw.Len().is_multiple_of( std::mem::size_of::< f32>() as u32) {
                return Err( SwarmError::BufferError( "PointCloud requires an f32-sized buffer"));
            }
            let     values = raw.CastMutArr::< f32>();
            let     point_count = invocations.min( values.Len() / 4);
            let     scalar_count = point_count.checked_mul( 4).ok_or_else( || {
                SwarmError::ExecutionError( "PointCloud output range overflows")
            })?;
            let     ( active, _remaining) = values.SplitAt( scalar_count);
            let     mut partition = CpuOutputPartition::New( 0, active);
            partition.ForEach( |scalar, value| {
                let     point = scalar / 4;
                *value = match scalar % 4 {
                    0 => HashToFloat( WangHash( point * 3)) * 40.0 - 20.0,
                    1 => HashToFloat( WangHash( point * 3 + 1)) * 40.0 - 20.0,
                    2 => HashToFloat( WangHash( point * 3 + 2)) * 40.0 - 20.0,
                    _ => 1.0,
                };
            });
            Ok( ())
        })??;
        Ok( ())
    }

    // Dispatch standard camera transform
    fn DispatchStandardCameraTransform(
        &self, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError> {
        if buffers.Len() != 3 {
            return Err( SwarmError::ExecutionError( "CameraTransform requires points, camera, and output buffers"));
        }
        if dim.Y() != 1 || dim.Z() != 1 {
            return Err( SwarmError::ExecutionError( "CameraTransform requires linear CPU dispatch dimensions"));
        }
        let     invocations = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        buffers[0].WithInputsOutput(
            buffers[1], buffers[2],
            |points_raw, camera_raw, mut output_raw| -> Result< (), SwarmError> {
                let     word_size = std::mem::size_of::< f32>() as u32;
                if !points_raw.Len().is_multiple_of( word_size)
                    || !camera_raw.Len().is_multiple_of( word_size)
                    || !output_raw.Len().is_multiple_of( word_size)
                {
                    return Err( SwarmError::BufferError( "CameraTransform requires f32-sized buffers"));
                }
                let     points = points_raw.CastArrFrom::< f32>();
                let     camera = camera_raw.CastArrFrom::< f32>();
                if camera.Len() < 13 {
                    return Err( SwarmError::BufferError( "CameraTransform requires 13 camera values"));
                }
                let     output = output_raw.CastMutArr::< f32>();
                let     point_count = invocations.min( points.Len() / 3).min( output.Len() / 6);
                let     scalar_count = point_count.checked_mul( 6).ok_or_else( || {
                    SwarmError::ExecutionError( "CameraTransform output range overflows")
                })?;
                let ( mut active, _)    = output.SplitAt( scalar_count);
                let camera              = CameraUniforms::FromValues( camera).unwrap();
                let projection          = CameraProjection::New( &camera);
                USeg::FromLen( point_count).Traverse( |point| {
                    let position    = Vec3 {
                        x: points[point * 3],
                        y: points[point * 3 + 1],
                        z: points[point * 3 + 2],
                    };
                    let projected   = projection.Project( &position);
                    USeg::FromLen( 6).Traverse( |component| {
                        active[point * 6 + component] = projected[component as usize];
                    });
                });
                Ok( ())
            },
        )??;
        Ok( ())
    }

    // Dispatch the prepared compute work
    pub fn Dispatch(
        &self, kernel: &ComputeKernel, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError> {
        if self._Backend != BackendKind::Cpu {
            return Err(SwarmError::UnsupportedBackend(self._Backend));
        }
        if kernel.Backend() != BackendKind::Cpu {
            return Err(SwarmError::UnsupportedBackend(kernel.Backend()));
        }
        if let Some(op) = kernel.StandardOp() {
            let desc = crate::swarm::ops::StandardOpDescriptor::ForOp(op);
            let _review = desc.ValidateAndPlan(buffers, dim, BackendKind::Cpu)?;
            match op {
                StandardOp::Double => return self.DispatchStandardDouble( buffers, dim, None),
                StandardOp::Collatz => return self.DispatchStandardCollatz( buffers, dim, None),
                StandardOp::VectorAdd => return self.DispatchStandardVectorAdd( buffers, dim, None),
                StandardOp::PointCloud => return self.DispatchStandardPointCloud( buffers, dim),
                StandardOp::CameraTransform => return self.DispatchStandardCameraTransform( buffers, dim),
            }
        }
        if buffers.IsEmpty() {
            return Ok(());
        }
        let threads_x = dim.X().checked_mul( 64).ok_or_else( || {
            SwarmError::ExecutionError( "CPU X workgroup count overflows invocation range")
        })?;
        let threads_y = dim.Y();
        let threads_z = dim.Z();
        let mut unsupported = None;
        buffers.USeg().Span(|index| {
            let backend = buffers[index].Backend();
            if backend != BackendKind::Cpu {
                unsupported = Some(backend);
                return false;
            }
            return true;
        });
        if let Some(backend) = unsupported {
            return Err(SwarmError::UnsupportedBackend(backend));
        }
        // Read all buffers into local Buff<u8>
        let mut raw_buffers = Buff::FromDispenser(buffers.Len(), |i| buffers[i].Read());
        let out_idx = raw_buffers.Len() - 1;
        let in_count = if raw_buffers.Len() == 1 {
            1
        } else {
            raw_buffers.Len() - 1
        };
        let input_bytes: Arc<Buff<Buff<u8>>> =
            Arc::new(Buff::FromDispenser(in_count, |i| raw_buffers[i].clone()));
        // Legacy closures receive whole-buffer views and therefore remain serial.
        let in_slices = Buff::FromDispenser(in_count, |i| {
            let b = &input_bytes[i];
            b.Arr()
        });
        let outPart = raw_buffers[out_idx].MutArr();
        for z in 0..threads_z {
            for y in 0..threads_y {
                for x in 0..threads_x {
                    // SAFETY: serial loop runs one `(x, y, z)` invocation at a time over exclusive `raw_buffers[out_idx]`.
                    let mut out_slices = [unsafe { outPart.Alias() }];
                    kernel.Execute(in_slices.Arr(), (&mut out_slices).into(), x, y, z);
                }
            }
        }
        // Write modified output buffer back
        let out = buffers.Last().unwrap();
        out.Write(raw_buffers[out_idx].Arr())?;
        Ok(())
    }
    /// Opt-in scoped CPU dispatch for sealed operations with partitioned output.
    /// Ordinary `Dispatch` remains serial to avoid worker startup cost.
    pub fn DispatchScoped(
        &self, kernel: &ComputeKernel, buffers: Arr<'_, &ComputeBuffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError> {
        if self._Backend != BackendKind::Cpu {
            return Err(SwarmError::UnsupportedBackend(self._Backend));
        }
        if kernel.Backend() != BackendKind::Cpu {
            return Err(SwarmError::UnsupportedBackend(kernel.Backend()));
        }
        if let Some(op) = kernel.StandardOp() {
            let desc = crate::swarm::ops::StandardOpDescriptor::ForOp(op);
            desc.ValidateAndPlan(buffers, dim, BackendKind::Cpu)?;
        }
        let executor = ScopedExecutor::New(self._WorkerCount);
        match kernel.StandardOp() {
            Some(StandardOp::Double) => self.DispatchStandardDouble(buffers, dim, Some(&executor)),
            Some(StandardOp::Collatz) => self.DispatchStandardCollatz(buffers, dim, Some(&executor)),
            Some(StandardOp::VectorAdd) => self.DispatchStandardVectorAdd(buffers, dim, Some(&executor)),
            _ => Err(SwarmError::ExecutionError(
                "scoped CPU dispatch requires a sealed partition-capable operation",
            )),
        }
    }

    // Wait for submitted device work to complete
    pub fn Synchronize(&self) -> Result<(), SwarmError> {
        if self._Backend != BackendKind::Cpu {
            return Err(SwarmError::UnsupportedBackend(self._Backend));
        }
        Ok(())
    }
}
pub type CpuDevice = ComputeDevice;
pub type IComputeDevice = ComputeDevice;

impl IComputeBackend for ComputeDevice
{
    type Buffer = ComputeBuffer;
    type Kernel = ComputeKernel;

    fn Backend(&self) -> BackendKind
    {
        self.Backend()
    }

    // Create buffer
    fn CreateBuffer(
        &self, label: &str, size: usize, usage: BufferUsage,
    ) -> Result<Self::Buffer, SwarmError>
    {
        Ok( ComputeDevice::CreateBuffer( self, label, size, usage))
    }

    // Create buffer init
    fn CreateBufferInit(
        &self, label: &str, data: Arr<'_, u8>, usage: BufferUsage,
    ) -> Result<Self::Buffer, SwarmError>
    {
        Ok( ComputeDevice::CreateBufferInit( self, label, data, usage))
    }

    // Compile kernel
    fn CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result<Self::Kernel, SwarmError>
    {
        ComputeDevice::CompileKernel( self, label, entry_point, source)
    }

    // Dispatch the prepared compute work
    fn Dispatch(
        &self, kernel: &Self::Kernel, buffers: Arr<'_, &Self::Buffer>, dim: WorkgroupDim,
    ) -> Result<(), SwarmError>
    {
        ComputeDevice::Dispatch( self, kernel, buffers, dim)
    }

    // Wait for submitted device work to complete
    fn Synchronize(&self) -> Result<(), SwarmError>
    {
        ComputeDevice::Synchronize( self)
    }
}

//-----------------------------------------------------------------------------------------------------------------------------
