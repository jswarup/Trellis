//-- wgpu_engine.rs ---------------------------------------------------------------------------------
//--------------------------------------------------------------------------------------------------

use crate::silo::arr::Arr;
use crate::silo::buff::Buff;
use crate::silo::stash::Stash;
use crate::swarm::backend::IComputeBackend;
use crate::swarm::ops::{ StandardOp, StandardOpDescriptor, StandardOpWgsl };
use crate::swarm::traits::{ BackendKind, BufferUsage, KernelSource, KernelSourceKind, SwarmError, WorkgroupDim };
use wgpu::util::DeviceExt;

fn block_on< F: std::future::Future>( future: F) -> F::Output
{
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{ Context, Poll, Wake, Waker };
    use std::thread;

    struct ThreadWaker( thread::Thread);
    impl Wake for ThreadWaker
    {
        fn wake( self: Arc< Self>) { self.0.unpark(); }
        fn wake_by_ref( self: &Arc< Self>) { self.0.unpark(); }
    }

    let     waker = Waker::from( Arc::new( ThreadWaker( thread::current())));
    let     mut cx = Context::from_waker( &waker);
    let     mut pinned = pin!( future);
    loop
    {
        match pinned.as_mut().poll( &mut cx)
        {
            Poll::Ready( val) => return val,
            Poll::Pending => thread::park(),
        }
    }
}

// WGPU compute allocation, pipeline preparation, dispatch, and readback ownership.

//--------------------------------------------------------------------------------------------------
/// Compiled compute kernel executing on WGPU.
#[derive( Clone)]
pub struct WgpuKernel
{
    pub(crate) _Pipeline: wgpu::ComputePipeline,
    pub(crate) _Op:       Option< StandardOp>,
    pub(crate) _Label:    String,
}

impl std::ops::Deref for WgpuKernel
{
    type Target = wgpu::ComputePipeline;
    fn  deref( &self) -> &Self::Target
    {
        &self._Pipeline
    }
}

impl WgpuKernel
{
    pub fn  Pipeline( &self) -> &wgpu::ComputePipeline
    {
        &self._Pipeline
    }
    pub fn  Label( &self) -> &str
    {
        &self._Label
    }
    pub fn  Op( &self) -> Option< StandardOp>
    {
        self._Op
    }
}

/// Non-blocking handle for an in-flight WGPU buffer readback mapped for host inspection.
pub struct WgpuReadback
{
    _Staging:  wgpu::Buffer,
    _Size:     u64,
    _Receiver: std::sync::mpsc::Receiver< Result< (), wgpu::BufferAsyncError>>,
    _Done:     bool,
}

impl WgpuReadback
{
    /// Polls the WGPU device non-blockingly and returns `Some(bytes)` once ready.
    pub fn  TryReadBytes( &mut self, engine: &WgpuComputeEngine) -> Result< Option< Buff< u8>>, SwarmError>
    {
        if self._Done
        {
            return Err( SwarmError::ExecutionError( "WgpuReadback already consumed"));
        }
        engine.Device().poll( wgpu::PollType::Poll)
            .map_err( |_| SwarmError::ExecutionError( "GPU device poll failed"))?;
        match self._Receiver.try_recv()
        {
            Ok( Ok( ())) => {
                self._Done = true;
                return Ok( Some( Self::CopyMapped( &self._Staging, self._Size)));
            }
            Ok( Err( _)) => {
                self._Done = true;
                return Err( SwarmError::ExecutionError( "GPU device lost during readback"));
            }
            Err( std::sync::mpsc::TryRecvError::Empty) => return Ok( None),
            Err( std::sync::mpsc::TryRecvError::Disconnected) => {
                self._Done = true;
                return Err( SwarmError::ExecutionError( "GPU readback channel disconnected"));
            }
        }
    }

    /// Blocks until the queued copy and mapping complete and returns the copied bytes.
    pub fn  WaitBytes( mut self, engine: &WgpuComputeEngine) -> Result< Buff< u8>, SwarmError>
    {
        self.WaitForMap( engine)?;
        return Ok( Self::CopyMapped( &self._Staging, self._Size));
    }

    /// Retire a discarded readback without allocating a host copy of its contents.
    pub(crate) fn  WaitAndUnmap( mut self, engine: &WgpuComputeEngine) -> Result< (), SwarmError>
    {
        self.WaitForMap( engine)?;
        self._Staging.unmap();
        return Ok(());
    }

    // Wait for map
    fn  WaitForMap( &mut self, engine: &WgpuComputeEngine) -> Result< (), SwarmError>
    {
        if self._Done
        {
            return Err( SwarmError::ExecutionError( "GPU readback already consumed"));
        }
        engine.Device().poll( wgpu::PollType::Wait {
            submission_index: None,
            timeout:          Some( std::time::Duration::from_secs( 15)),
        }).map_err( |_| SwarmError::ExecutionError( "GPU poll timeout"))?;
        self._Receiver.recv_timeout( std::time::Duration::from_secs( 15))
            .map_err( |_| SwarmError::ExecutionError( "GPU readback timeout"))?
            .map_err( |_| SwarmError::ExecutionError( "GPU device lost during readback"))?;
        self._Done = true;
        return Ok(());
    }

    // Copy mapped
    fn  CopyMapped( staging: &wgpu::Buffer, size: u64) -> Buff< u8>
    {
        let     mapped = staging.slice( ..size).get_mapped_range();
        let     mut stash = Stash::WithCapacity( size as u32);
        let     mut i = 0usize;
        while i < mapped.len()
        {
            stash.Push( mapped[i]);
            i += 1;
        }
        drop( mapped);
        staging.unmap();
        return stash.IntoBuff();
    }
}

//--------------------------------------------------------------------------------------------------
/// A pipeline and validated bindings tied to the engine that submits them.
pub(crate) struct WgpuPreparedDispatch< 'a>
{
    _Engine:    &'a WgpuComputeEngine,
    _Pipeline:  wgpu::ComputePipeline,
    _BindGroup: wgpu::BindGroup,
    _Dim:       WorkgroupDim,
}

impl WgpuPreparedDispatch< '_>
{
    pub(crate) fn  Engine( &self) -> &WgpuComputeEngine
    {
        return self._Engine;
    }

    // Submit the prepared work
    pub(crate) fn  Submit( &self)
    {
        self._Engine.DispatchCompute(
            &self._Pipeline, &self._BindGroup, ( self._Dim.X(), self._Dim.Y(), self._Dim.Z()),
        );
    }
}

//--------------------------------------------------------------------------------------------------
/// GPU compute engine executing compute shaders via native WebGPU (wgpu).
pub struct WgpuComputeEngine
{
    _Device:      wgpu::Device,
    _Queue:       wgpu::Queue,
    _AdapterName: String,
}

impl WgpuComputeEngine
{
    /// Attempts to initialize the WGPU compute engine with default adapter.
    pub fn  TryNew() -> Option< Self>
    {
        let     backends = wgpu::Backends::from_env().unwrap_or( wgpu::Backends::PRIMARY);
        let     instance = wgpu::Instance::new( &wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let     adapter = block_on(
            instance.request_adapter( &wgpu::RequestAdapterOptions::default()),
        ).ok()?;
        let     adapterInfo = adapter.get_info();
        let     name = adapterInfo.name.clone();
        let     ( device, queue) = block_on(
            adapter.request_device( &wgpu::DeviceDescriptor::default()),
        ).ok()?;
        Some( Self {
            _Device:      device,
            _Queue:       queue,
            _AdapterName: name,
        })
    }

    // Construct WgpuComputeEngine
    pub fn  New() -> Result< Self, SwarmError>
    {
        Self::TryNew().ok_or_else( || SwarmError::DeviceUnavailable( "No compatible WGPU adapter"))
    }

    // Construct with device
    pub fn  WithDevice( device: wgpu::Device, queue: wgpu::Queue, name: String) -> Self
    {
        Self {
            _Device:      device,
            _Queue:       queue,
            _AdapterName: name,
        }
    }

    #[inline]
    pub fn  Device( &self) -> &wgpu::Device
    {
        &self._Device
    }

    #[inline]
    pub fn  Queue( &self) -> &wgpu::Queue
    {
        &self._Queue
    }

    #[inline]
    pub fn  AdapterName( &self) -> &str
    {
        &self._AdapterName
    }

    /// Creates an uninitialized GPU storage buffer.
    pub fn  CreateBuffer( &self, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer
    {
        self._Device.create_buffer( &wgpu::BufferDescriptor {
            label:              Some( label),
            size,
            usage,
            mapped_at_creation: false,
        })
    }

    /// Creates an initialized GPU buffer from raw byte slice.
    pub fn  CreateBufferInit(
        &self, label: &str, data: &[u8], usage: wgpu::BufferUsages,
    ) -> wgpu::Buffer
    {
        self._Device.create_buffer_init( &wgpu::util::BufferInitDescriptor {
            label:    Some( label),
            contents: data,
            usage,
        })
    }

    /// Creates a reusable WGSL shader module that can back multiple compute entry points.
    pub fn  CreateShaderModule( &self, label: &str, wgslSource: &str) -> wgpu::ShaderModule
    {
        return self._Device.create_shader_module( wgpu::ShaderModuleDescriptor {
            label:  Some( label),
            source: wgpu::ShaderSource::Wgsl( wgslSource.into()),
        });
    }

    /// Creates a compute pipeline from an existing WGSL shader module.
    pub fn  CreatePipelineFromModule(
        &self, module: &wgpu::ShaderModule, label: &str, entryPoint: &str,
    ) -> wgpu::ComputePipeline
    {
        return self._Device.create_compute_pipeline( &wgpu::ComputePipelineDescriptor {
            label:               Some( label),
            layout:              None,
            module,
            entry_point:         Some( entryPoint),
            compilation_options: Default::default(),
            cache:               None,
        });
    }

    /// Builds a group-0 bind group binding `buffers` at consecutive slot indices `0..N`.
    pub fn  CreateBindGroup(
        &self, label: &str, pipeline: &wgpu::ComputePipeline, buffers: Arr< '_, &wgpu::Buffer>,
    ) -> wgpu::BindGroup
    {
        let     entries = Buff::FromDispenser( buffers.Len(), |idx| wgpu::BindGroupEntry {
            binding:  idx,
            resource: buffers[idx].as_entire_binding(),
        });
        return self._Device.create_bind_group( &wgpu::BindGroupDescriptor {
            label:   Some( label),
            layout:  &pipeline.get_bind_group_layout( 0),
            entries: entries.Arr().into(),
        });
    }

    /// Begins async map on a `MAP_READ | COPY_DST` staging buffer after its encoder was submitted.
    pub fn  BeginMappedReadback( &self, staging: wgpu::Buffer, size: u64) -> WgpuReadback
    {
        let     ( sender, receiver) = std::sync::mpsc::channel();
        staging.slice( ..size).map_async( wgpu::MapMode::Read, move |res| {
            let     _ = sender.send( res);
        });
        return WgpuReadback {
            _Staging:  staging,
            _Size:     size,
            _Receiver: receiver,
            _Done:     false,
        };
    }

    /// Compiles a WGSL compute shader and creates its compute pipeline.
    pub fn  CompileComputePipeline(
        &self, label: &str, wgslSource: &str, entryPoint: &str,
    ) -> Result< wgpu::ComputePipeline, SwarmError>
    {
        let     shader = self.CreateShaderModule( label, wgslSource);
        let     pipeline = self.CreatePipelineFromModule( &shader, label, entryPoint);
        Ok( pipeline)
    }

    /// Compiles the compute pipeline corresponding to a StandardOp.
    pub fn  CompileStandardOp( &self, op: StandardOp) -> Result< WgpuKernel, SwarmError>
    {
        let     desc = StandardOpDescriptor::ForOp( op);
        let     wgsl = StandardOpWgsl( op);
        let     pipeline = self.CompileComputePipeline( desc.label, wgsl, desc.wgsl_entry_point)?;
        Ok( WgpuKernel {
            _Pipeline: pipeline,
            _Op:       Some( op),
            _Label:    desc.label.to_string(),
        })
    }

    /// Prepare whole-buffer bindings. Custom kernels validate their shape-specific bindings first.
    pub(crate) fn  PrepareDispatch(
        &self, kernel: &WgpuKernel, buffers: Arr< '_, &wgpu::Buffer>, dim: WorkgroupDim,
    ) -> Result< WgpuPreparedDispatch< '_>, SwarmError>
    {
        let     maxGroups = self._Device.limits().max_compute_workgroups_per_dimension;
        if dim.X().max( dim.Y()).max( dim.Z()) > maxGroups
        {
            return Err( SwarmError::ExecutionError( "Dispatch exceeds device workgroup limits"));
        }
        if let Some( op) = kernel.Op()
        {
            StandardOpDescriptor::ForOp( op).ValidateAndPlan( buffers, dim, BackendKind::RustGpu)?;
        }
        let     entries = Buff::FromDispenser( buffers.Len(), |idx| wgpu::BindGroupEntry {
            binding:  idx,
            resource: buffers[idx].as_entire_binding(),
        });
        let     bindGroup = self._Device.create_bind_group( &wgpu::BindGroupDescriptor {
            label:   Some( kernel.Label()),
            layout:  &kernel.Pipeline().get_bind_group_layout( 0),
            entries: entries.Arr().into(),
        });
        return Ok( WgpuPreparedDispatch {
            _Engine:    self,
            _Pipeline:  kernel.Pipeline().clone(),
            _BindGroup: bindGroup,
            _Dim:       dim,
        });
    }

    /// Dispatches a compute pass with the given pipeline, bind group, and workgroups.
    pub fn  DispatchCompute(
        &self, pipeline: &wgpu::ComputePipeline, bindGroup: &wgpu::BindGroup,
        workgroups: ( u32, u32, u32),
    )
    {
        let     mut encoder = self._Device.create_command_encoder( &Default::default());
        {
            let     mut pass = encoder.begin_compute_pass( &wgpu::ComputePassDescriptor::default());
            pass.set_pipeline( pipeline);
            pass.set_bind_group( 0, bindGroup, &[]);
            pass.dispatch_workgroups( workgroups.0, workgroups.1, workgroups.2);
        }
        self._Queue.submit( [encoder.finish()]);
    }

    /// Synchronously reads back buffer bytes via an intermediate staging buffer.
    pub fn  ReadbackBuffer(
        &self, source: &wgpu::Buffer, size: u64,
    ) -> Result< Buff< u8>, SwarmError>
    {
        let     staging = self.CreateBuffer(
            "Readback staging",
            size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        );
        let     mut encoder = self._Device.create_command_encoder( &Default::default());
        encoder.copy_buffer_to_buffer( source, 0, &staging, 0, size);
        self._Queue.submit( [encoder.finish()]);

        let     ( sender, receiver) = std::sync::mpsc::channel();
        staging.slice( ..).map_async( wgpu::MapMode::Read, move |res| {
            let     _ = sender.send( res);
        });
        self._Device.poll( wgpu::PollType::Wait {
            submission_index: None,
            timeout:          Some( std::time::Duration::from_secs( 15)),
        }).map_err( |_| SwarmError::ExecutionError( "GPU poll timeout"))?;

        receiver.recv_timeout( std::time::Duration::from_secs( 15))
            .map_err( |_| SwarmError::ExecutionError( "GPU readback timeout"))?
            .map_err( |_| SwarmError::ExecutionError( "GPU device lost during readback"))?;

        let     mapped = staging.slice( ..).get_mapped_range();
        let     mut stash = Stash::WithCapacity( size as u32);
        let     mut i = 0usize;
        while i < mapped.len()
        {
            stash.Push( mapped[i]);
            i += 1;
        }
        drop( mapped);
        staging.unmap();
        Ok( stash.IntoBuff())
    }

    /// Reads back typed u32 data from a GPU buffer.
    pub fn  ReadbackU32(
        &self, source: &wgpu::Buffer, count: usize,
    ) -> Result< Buff< u32>, SwarmError>
    {
        let     byteSize = ( count * 4) as u64;
        let     bytes = self.ReadbackBuffer( source, byteSize)?;
        let     mut stash = Stash::WithCapacity( count as u32);
        let     mut idx = 0u32;
        let     countU32 = count as u32;
        while idx < countU32
        {
            let     offset = idx * 4;
            let     val = u32::from_ne_bytes( [
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]);
            stash.Push( val);
            idx += 1;
        }
        Ok( stash.IntoBuff())
    }

    /// Reads back typed f32 data from a GPU buffer.
    pub fn  ReadbackF32(
        &self, source: &wgpu::Buffer, count: usize,
    ) -> Result< Buff< f32>, SwarmError>
    {
        let     byteSize = ( count * 4) as u64;
        let     bytes = self.ReadbackBuffer( source, byteSize)?;
        let     mut stash = Stash::WithCapacity( count as u32);
        let     mut idx = 0u32;
        let     countU32 = count as u32;
        while idx < countU32
        {
            let     offset = idx * 4;
            let     val = f32::from_ne_bytes( [
                bytes[offset],
                bytes[offset + 1],
                bytes[offset + 2],
                bytes[offset + 3],
            ]);
            stash.Push( val);
            idx += 1;
        }
        Ok( stash.IntoBuff())
    }
}

impl IComputeBackend for WgpuComputeEngine
{
    type Buffer = wgpu::Buffer;
    type Kernel = WgpuKernel;

    fn  Backend( &self) -> BackendKind
    {
        BackendKind::RustGpu
    }

    fn  EntryPoint( &self, op: StandardOp) -> &'static str
    {
        if crate::drove::ComputeSpirV( op).is_some() {
            crate::swarm::ops::StandardOpEntryPoint( op, BackendKind::RustGpu)
        } else {
            StandardOpDescriptor::ForOp( op).wgsl_entry_point
        }
    }

    // Select the compiled SPIR-V kernel or fall back to the standard WGSL source
    fn  Source( &self, op: StandardOp) -> Result< KernelSource, SwarmError>
    {
        if let Some( spirv) = crate::drove::ComputeSpirV( op) {
            Ok( KernelSource::SpirV( spirv))
        } else {
            Ok( KernelSource::Wgsl( StandardOpWgsl( op)))
        }
    }

    // Create buffer
    fn  CreateBuffer(
        &self, label: &str, size: usize, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let     mut wgpu_usage = wgpu::BufferUsages::empty();
        if usage.Contains( BufferUsage::STORAGE) {
            wgpu_usage |= wgpu::BufferUsages::STORAGE;
        }
        if usage.Contains( BufferUsage::UNIFORM) {
            wgpu_usage |= wgpu::BufferUsages::UNIFORM;
        }
        if usage.Contains( BufferUsage::COPY_SRC) {
            wgpu_usage |= wgpu::BufferUsages::COPY_SRC;
        }
        if usage.Contains( BufferUsage::COPY_DST) {
            wgpu_usage |= wgpu::BufferUsages::COPY_DST;
        }
        if wgpu_usage.contains( wgpu::BufferUsages::STORAGE) {
            wgpu_usage |= wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        }
        Ok( self.CreateBuffer( label, size as u64, wgpu_usage))
    }

    // Create buffer init
    fn  CreateBufferInit(
        &self, label: &str, data: Arr< '_, u8>, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let     mut wgpu_usage = wgpu::BufferUsages::empty();
        if usage.Contains( BufferUsage::STORAGE) {
            wgpu_usage |= wgpu::BufferUsages::STORAGE;
        }
        if usage.Contains( BufferUsage::UNIFORM) {
            wgpu_usage |= wgpu::BufferUsages::UNIFORM;
        }
        if usage.Contains( BufferUsage::COPY_SRC) {
            wgpu_usage |= wgpu::BufferUsages::COPY_SRC;
        }
        if usage.Contains( BufferUsage::COPY_DST) {
            wgpu_usage |= wgpu::BufferUsages::COPY_DST;
        }
        if wgpu_usage.contains( wgpu::BufferUsages::STORAGE) {
            wgpu_usage |= wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST;
        }
        let     slice: &[u8] = data.into();
        Ok( self.CreateBufferInit( label, slice, wgpu_usage))
    }

    // Compile kernel
    fn  CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result< Self::Kernel, SwarmError>
    {
        let     op = match label {
            "Double" | "double_kernel" | "double_cs" => Some( StandardOp::Double),
            "VectorAdd" | "vecadd_kernel" | "vecadd_cs" => Some( StandardOp::VectorAdd),
            "Collatz" | "collatz_kernel" | "collatz_cs" => Some( StandardOp::Collatz),
            "PointCloud" | "pointcloud_kernel" | "pts_pointcloud_cs" => Some( StandardOp::PointCloud),
            "CameraTransform" | "camera_transform_kernel" | "camera_transform_cs" => {
                Some( StandardOp::CameraTransform)
            }
            _ => match entry_point {
                "double_cs" | "compute::double_cs" => Some( StandardOp::Double),
                "vecadd_cs" | "compute::vecadd_cs" => Some( StandardOp::VectorAdd),
                "collatz_cs" | "compute::collatz_cs" => Some( StandardOp::Collatz),
                "pts_pointcloud_cs" | "compute::pts_pointcloud_cs" => Some( StandardOp::PointCloud),
                "camera_transform_cs" | "compute::camera_transform_cs" => {
                    Some( StandardOp::CameraTransform)
                }
                _ => None,
            },
        };
        match source.Kind() {
            KernelSourceKind::Wgsl => {
                let     pipeline = self.CompileComputePipeline( label, source.Code(), entry_point)?;
                Ok( WgpuKernel {
                    _Pipeline: pipeline,
                    _Op:       op,
                    _Label:    label.to_string(),
                })
            }
            KernelSourceKind::SpirV => {
                let     words = source.ByteCode();
                let     slice: &[u8] = words.into();
                let     shader = self._Device.create_shader_module( wgpu::ShaderModuleDescriptor {
                    label:  Some( label),
                    source: wgpu::util::make_spirv( slice),
                });
                let     pipeline = self._Device.create_compute_pipeline(
                    &wgpu::ComputePipelineDescriptor {
                        label:               Some( label),
                        layout:              None,
                        module:              &shader,
                        entry_point:         Some( entry_point),
                        compilation_options: Default::default(),
                        cache:               None,
                    },
                );
                Ok( WgpuKernel {
                    _Pipeline: pipeline,
                    _Op:       op,
                    _Label:    label.to_string(),
                })
            }
            _ => Err( SwarmError::CompilationError(
                "Unsupported kernel source kind for WGPU compute backend",
            )),
        }
    }

    // Dispatch the prepared compute work
    fn  Dispatch(
        &self, kernel: &Self::Kernel, buffers: Arr< '_, &Self::Buffer>, dim: WorkgroupDim,
    ) -> Result< (), SwarmError>
    {
        self.PrepareDispatch( kernel, buffers, dim)?.Submit();
        Ok( ())
    }

    // Wait for submitted device work to complete
    fn  Synchronize( &self) -> Result< (), SwarmError>
    {
        self._Device.poll( wgpu::PollType::Wait {
            submission_index: None,
            timeout:          Some( std::time::Duration::from_secs( 15)),
        }).map_err( |_| SwarmError::ExecutionError( "WGPU synchronization timeout"))?;
        Ok( ())
    }
}

//-------------------------------------------------------------------------------------------------
