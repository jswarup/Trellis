// cuda_affine.rs ----------------------------------------------------------------------------------
use crate::silo::{ Arr, MutArr };
use crate::swarm::backend::IComputeBackend;
use crate::swarm::traits::{ BufferUsage, KernelSource, SwarmError };
use core::ffi::c_void;

use super::{ CheckCuda, CudaBuffer, CudaKernel, CudaOxideEngine, K_CUDA_SUCCESS };

// Prepared CUDA affine operations with reusable device storage and host staging.

//-------------------------------------------------------------------------------------------------

pub const K_AFFINE_RELU_PTX: &str = include_str!( "cuda_affine.ptx");
const K_LINEAR_PTX: &str = include_str!( "cuda_linear.ptx");
const K_WORKGROUP_WIDTH: u32 = 64;
const K_CUDA_NOT_READY: i32 = 600;
const K_STREAM_NONBLOCKING: u32 = 1;
const K_EVENT_DISABLE_TIMING: u32 = 2;
const K_MAX_THREADS_PER_BLOCK: i32 = 1;
const K_MAX_BLOCK_DIM_X: i32 = 2;
const K_MAX_GRID_DIM_X: i32 = 5;

#[derive( Clone, Copy, PartialEq, Eq)]
enum SubmissionState
{
    Idle,
    Pending,
    Ready,
    Retired,
}

/// Owns CUDA affine dispatch ordering and reusable execution resources.
struct AffineQueue< 'a>
{
    _Engine: &'a CudaOxideEngine,
    _Stream: usize,
    _Event:  usize,
}

impl AffineQueue< '_>
{
    // Construct AffineQueue
    fn  New( engine: &CudaOxideEngine) -> Result< AffineQueue< '_>, SwarmError>
    {
        let     context = engine.BindContext()?;
        let     api = context._Api;
        let     mut queue = AffineQueue { _Engine: engine, _Stream: 0, _Event: 0 };
        // A nonblocking stream has independent ordering. This event only signals completion.
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        CheckCuda( api, unsafe { ( api.cu_stream_create)( &mut queue._Stream, K_STREAM_NONBLOCKING) }, "cuStreamCreate")?;
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        CheckCuda( api, unsafe { ( api.cu_event_create)( &mut queue._Event, K_EVENT_DISABLE_TIMING) }, "cuEventCreate")?;
        return Ok( queue);
    }
}

impl Drop for AffineQueue< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( context) = self._Engine.BindContext()
        {
            let     api = context._Api;
            // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
            unsafe {
                if self._Stream != 0
                {
                    ( api.cu_stream_synchronize)( self._Stream);
                    ( api.cu_stream_destroy)( self._Stream);
                }
                if self._Event != 0
                {
                    ( api.cu_event_destroy)( self._Event);
                }
            }
        }
    }
}

/// Owns host-side transfer storage retained while CUDA affine work is pending.
struct HostStaging< 'a>
{
    _Engine: &'a CudaOxideEngine,
    _Ptr:    *mut f32,
}

impl HostStaging< '_>
{
    // Construct HostStaging
    fn  New( engine: &CudaOxideEngine, bytes: usize) -> Result< HostStaging< '_>, SwarmError>
    {
        let     context = engine.BindContext()?;
        let     api = context._Api;
        let     mut ptr = core::ptr::null_mut();
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        CheckCuda( api, unsafe { ( api.cu_mem_host_alloc)( &mut ptr, bytes, 0) }, "cuMemHostAlloc")?;
        return Ok( HostStaging { _Engine: engine, _Ptr: ptr.cast() });
    }
}

impl Drop for HostStaging< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( context) = self._Engine.BindContext()
        {
            // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
            unsafe { ( context._Api.cu_mem_free_host)( self._Ptr.cast()) };
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns the prepared affine kernel and one exclusive in-flight input/output slot.
pub struct CudaPreparedAffine< 'a>
{
    // Field drop order drains the stream before any bound resources are released.
    _Queue:     AffineQueue< 'a>,
    _Staging:   HostStaging< 'a>,
    _Kernel:    CudaKernel,
    _Inputs:    CudaBuffer,
    _Weights:   CudaBuffer,
    _Bias:      CudaBuffer,
    _Output:    CudaBuffer,
    _Dims:      [u32; 3],
    _InputLen:  u32,
    _OutputLen: u32,
    _State:     SubmissionState,
}

impl< 'a> CudaPreparedAffine< 'a>
{
    // Prepare resources for the next rendering pass
    pub fn  Prepare(
        engine: &'a CudaOxideEngine, dims: [u32; 3], weights: Arr< '_, f32>, bias: Arr< '_, f32>,
    ) -> Result< Self, SwarmError>
    {
        return Self::PrepareKernel( engine, dims, weights, bias, "affine_relu_kernel", K_AFFINE_RELU_PTX);
    }

    /// Prepare the same affine binding contract with a signed, unactivated output.
    pub fn  PrepareLinear(
        engine: &'a CudaOxideEngine, dims: [u32; 3], weights: Arr< '_, f32>, bias: Arr< '_, f32>,
    ) -> Result< Self, SwarmError>
    {
        return Self::PrepareKernel( engine, dims, weights, bias, "linear_kernel", K_LINEAR_PTX);
    }

    // Prepare kernel
    fn  PrepareKernel(
        engine: &'a CudaOxideEngine, dims: [u32; 3], weights: Arr< '_, f32>, bias: Arr< '_, f32>,
        entryPoint: &str, ptx: &'static str,
    ) -> Result< Self, SwarmError>
    {
        let     [batch, inputWidth, outputWidth] = dims;
        let     layout = |rows: u32, cols: u32| {
            rows.checked_mul( cols).filter( |&len| len != 0 && len.checked_mul( 4).is_some())
                .ok_or_else( || SwarmError::BufferError( "Invalid CUDA affine tensor extent"))
        };
        let     inputLen = layout( batch, inputWidth)?;
        let     outputLen = layout( batch, outputWidth)?;
        if weights.Len() != layout( outputWidth, inputWidth)? || bias.Len() != outputWidth
        {
            return Err( SwarmError::BufferError( "CUDA affine parameter shapes do not match their bindings"));
        }
        if engine.DriverVersion()? < 13030 || engine.ComputeCapability() < ( 7, 5)
        {
            return Err( SwarmError::DeviceUnavailable( "CUDA affine needs a CUDA 13.3 driver and compute capability 7.5 or newer"));
        }
        let     api = super::Driver()?;
        let     limit = |attribute| -> Result< u32, SwarmError> {
            let     mut value = 0;
            // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
            CheckCuda( api, unsafe { ( api.cu_device_get_attribute)( &mut value, attribute, engine._Device) },
                       "cuDeviceGetAttribute")?;
            return u32::try_from( value).map_err( |_| SwarmError::ExecutionError( "Invalid CUDA device limit"));
        };
        if K_WORKGROUP_WIDTH > limit( K_MAX_THREADS_PER_BLOCK)?.min( limit( K_MAX_BLOCK_DIM_X)?)
            || outputLen.div_ceil( K_WORKGROUP_WIDTH) > limit( K_MAX_GRID_DIM_X)?
        {
            return Err( SwarmError::ExecutionError( "CUDA affine launch exceeds device limits"));
        }
        let     cpuBytes = (inputLen as usize).checked_add( outputLen as usize)
            .and_then( |len| len.checked_mul( size_of::< f32>()))
            .ok_or_else( || SwarmError::BufferError( "CUDA affine host staging size overflow"))?;
        let     kernel = engine.CompileKernel( entryPoint, entryPoint, &KernelSource::Ptx( ptx))?;
        let     storage = BufferUsage::Storage();
        let     weightBuffer = engine.CreateBufferInit( "affine weights", weights.CastArr(), storage)?;
        let     biasBuffer = engine.CreateBufferInit( "affine bias", bias.CastArr(), storage)?;
        engine.Synchronize()?;
        return Ok( Self {
            _Queue:     AffineQueue::New( engine)?,
            _Staging:   HostStaging::New( engine, cpuBytes)?,
            _Kernel:    kernel,
            _Inputs:    engine.CreateBuffer( "affine input", inputLen as usize * 4, storage)?,
            _Weights:   weightBuffer,
            _Bias:      biasBuffer,
            _Output:    engine.CreateBuffer( "affine output", outputLen as usize * 4, storage)?,
            _Dims:      dims,
            _InputLen:  inputLen,
            _OutputLen: outputLen,
            _State:     SubmissionState::Idle,
        });
    }

    pub fn  AdapterName( &self) -> &str
    {
        return self._Queue._Engine.DeviceName();
    }

    pub fn  InitialBytesUploaded( &self) -> u64
    {
        return self._Weights.Size() as u64 + self._Bias.Size() as u64;
    }

    // Submit the prepared work
    pub fn  Submit( &mut self, input: Arr< '_, f32>) -> Result< (), SwarmError>
    {
        if self._State != SubmissionState::Idle
        {
            return Err( SwarmError::ExecutionError( "CUDA affine workspace is unavailable"));
        }
        if input.Len() != self._InputLen
        {
            return Err( SwarmError::BufferError( "CUDA affine input size does not match its binding"));
        }
        let     engine = self._Queue._Engine;
        let     context = engine.BindContext()?;
        let     api = context._Api;
        let     stream = self._Queue._Stream;
        let     inputHost: &[f32] = input.into();
        let     staging = self._Staging._Ptr;
        let     [mut batch, mut inputWidth, mut outputWidth] = self._Dims;
        let     mut pointers = [self._Inputs._Ptr, self._Weights._Ptr, self._Bias._Ptr, self._Output._Ptr];
        let     [x, w, b, y] = &mut pointers;
        let     mut params: [*mut c_void; 7] = [
            (x as *mut u64).cast(), (w as *mut u64).cast(), (b as *mut u64).cast(), (y as *mut u64).cast(),
            (&mut batch as *mut u32).cast(), (&mut inputWidth as *mut u32).cast(), (&mut outputWidth as *mut u32).cast(),
        ];
        self._State = SubmissionState::Retired;
        // The validated bindings are independent allocations. Pinned staging remains exclusively
        // owned until the event following both copies and the kernel has completed.
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        unsafe {
            core::ptr::copy_nonoverlapping( inputHost.as_ptr(), staging, inputHost.len());
            CheckCuda( api, ( api.cu_memcpy_htod_async)( self._Inputs._Ptr, staging.cast(), self._Inputs.Size(), stream),
                       "cuMemcpyHtoDAsync")?;
            engine.LaunchOnStream(
                api, &self._Kernel, ( self._OutputLen.div_ceil( K_WORKGROUP_WIDTH), 1, 1),
                ( K_WORKGROUP_WIDTH, 1, 1), stream, MutArr::from( &mut params),
            )?;
            let     output = staging.add( self._InputLen as usize).cast();
            CheckCuda( api, ( api.cu_memcpy_dtoh_async)( output, self._Output._Ptr, self._Output.Size(), stream),
                       "cuMemcpyDtoHAsync")?;
            CheckCuda( api, ( api.cu_event_record)( self._Queue._Event, stream), "cuEventRecord")?;
        }
        self._State = SubmissionState::Pending;
        return Ok(());
    }

    /// Observes the completion event while retaining the submission on a pending result.
    pub fn  Poll( &mut self) -> Result< bool, SwarmError>
    {
        if self._State == SubmissionState::Ready
        {
            return Ok( true);
        }
        if self._State != SubmissionState::Pending
        {
            return Err( SwarmError::ExecutionError( "No CUDA affine submission is pending"));
        }
        let     context = self._Queue._Engine.BindContext()?;
        let     api = context._Api;
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        let     code = unsafe { ( api.cu_event_query)( self._Queue._Event) };
        if code == K_CUDA_NOT_READY
        {
            return Ok( false);
        }
        self.AcceptCompletion( api, code, "cuEventQuery")?;
        return Ok( true);
    }

    // Wait for submitted work to finish
    pub fn  Wait( &mut self) -> Result< (), SwarmError>
    {
        if self.Poll()?
        {
            return Ok(());
        }
        let     context = self._Queue._Engine.BindContext()?;
        let     api = context._Api;
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        let     code = unsafe { ( api.cu_event_synchronize)( self._Queue._Event) };
        return self.AcceptCompletion( api, code, "cuEventSynchronize");
    }

    // Accept completion
    fn  AcceptCompletion( &mut self, api: &super::CudaDriverApi, code: i32, operation: &str) -> Result< (), SwarmError>
    {
        self._State = if code == K_CUDA_SUCCESS { SubmissionState::Ready } else { SubmissionState::Retired };
        return CheckCuda( api, code, operation);
    }

    /// Borrows the completed output. The slot can be resubmitted once the borrow ends.
    pub fn  TakeOutput( &mut self) -> Result< Arr< '_, f32>, SwarmError>
    {
        if self._State != SubmissionState::Ready
        {
            return Err( SwarmError::ExecutionError( "CUDA affine output is unavailable"));
        }
        self._State = SubmissionState::Idle;
        // The event follows the device-to-host copy. The returned view borrows staging exclusively
        // against further submissions, so the backing storage cannot change while it is read.
        // SAFETY: CUDA driver API calls use validated pinned/device handles owned by `CudaOxideEngine` and `CudaStream`.
        let     slice = unsafe {
            core::slice::from_raw_parts( self._Staging._Ptr.add( self._InputLen as usize), self._OutputLen as usize)
        };
        return Ok( Arr::from( slice));
    }
}

//-------------------------------------------------------------------------------------------------
