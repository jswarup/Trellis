// cuda_engine.rs ---------------------------------------------------------------------------------
//! Dynamic CUDA Driver (`nvcuda.dll`) and NVRTC (`nvrtc64_*.dll`) compute backend for Swarm.

use crate::silo::{ Arr, Buff, Stash, USeg };
use crate::swarm::backend::IComputeBackend;
use crate::swarm::ops::{
    ISwarmBufferRef, StandardOp, StandardOpDescriptor, StandardOpPtx,
};
use crate::swarm::traits::{
    BackendKind, BufferUsage, KernelSource, KernelSourceKind, SwarmError, WorkgroupDim,
};
use core::ffi::{ c_char, c_int, c_uint, c_void, CStr };
use std::ffi::CString;
use std::sync::OnceLock;

#[path = "cuda_affine.rs"]
mod affine;
pub use affine::{ CudaPreparedAffine, K_AFFINE_RELU_PTX };

// Dynamic CUDA/NVRTC loading, owned device resources, compilation, and stream execution.

//-------------------------------------------------------------------------------------------------

const K_CUDA_SUCCESS: c_int = 0;
const K_CUDA_NOT_READY: c_int = 600;
const K_CU_STREAM_NON_BLOCKING: c_uint = 1;
const K_CU_EVENT_DISABLE_TIMING: c_uint = 2;
const K_CU_DEVICE_ATTR_COMPUTE_MAJOR: c_int = 75;
const K_CU_DEVICE_ATTR_COMPUTE_MINOR: c_int = 76;
const K_CU_JIT_ERROR_LOG_BUFFER: c_int = 5;
const K_CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES: c_int = 6;
#[cfg( windows)]
const K_LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0100;
#[cfg( windows)]
const K_LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0800;

//-------------------------------------------------------------------------------------------------

#[cfg( windows)]
#[link( name = "kernel32")]
unsafe extern "system"
{
    // Load library ex w
    fn  LoadLibraryExW( name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;

    // Get proc address
    fn  GetProcAddress( hModule: *mut c_void, lpProcName: *const c_char) -> *const c_void;
}

//-------------------------------------------------------------------------------------------------

type CuInitFn = unsafe extern "system" fn( c_uint) -> c_int;
type CuGetErrorStringFn = unsafe extern "system" fn( c_int, *mut *const c_char) -> c_int;
type CuDeviceGetCountFn = unsafe extern "system" fn( *mut c_int) -> c_int;
type CuDeviceGetFn = unsafe extern "system" fn( *mut c_int, c_int) -> c_int;
type CuDeviceGetNameFn = unsafe extern "system" fn( *mut c_char, c_int, c_int) -> c_int;
type CuDeviceGetAttributeFn = unsafe extern "system" fn( *mut c_int, c_int, c_int) -> c_int;
type CuDevicePrimaryCtxRetainFn = unsafe extern "system" fn( *mut usize, c_int) -> c_int;
type CuDevicePrimaryCtxReleaseFn = unsafe extern "system" fn( c_int) -> c_int;
type CuCtxPushCurrentFn = unsafe extern "system" fn( usize) -> c_int;
type CuHandleOutFn = unsafe extern "system" fn( *mut usize) -> c_int;
type CuHandleFlagsFn = unsafe extern "system" fn( *mut usize, c_uint) -> c_int;
type CuHandleFn = unsafe extern "system" fn( usize) -> c_int;
type CuEventRecordFn = unsafe extern "system" fn( usize, usize) -> c_int;
type CuMemHostAllocFn = unsafe extern "system" fn( *mut *mut c_void, usize, c_uint) -> c_int;
type CuMemFreeHostFn = unsafe extern "system" fn( *mut c_void) -> c_int;
type CuMemcpyHtoDAsyncFn = unsafe extern "system" fn( u64, *const c_void, usize, usize) -> c_int;
type CuMemcpyDtoHAsyncFn = unsafe extern "system" fn( *mut c_void, u64, usize, usize) -> c_int;
type CuDriverGetVersionFn = unsafe extern "system" fn( *mut c_int) -> c_int;
type CuCtxSynchronizeFn = unsafe extern "system" fn() -> c_int;
type CuMemAllocFn = unsafe extern "system" fn( *mut u64, usize) -> c_int;
type CuMemFreeFn = unsafe extern "system" fn( u64) -> c_int;
type CuMemcpyHtoDFn = unsafe extern "system" fn( u64, *const c_void, usize) -> c_int;
type CuMemcpyDtoHFn = unsafe extern "system" fn( *mut c_void, u64, usize) -> c_int;
type CuModuleLoadDataExFn = unsafe extern "system" fn(
    *mut usize, *const c_void, c_uint, *mut c_int, *mut *mut c_void,
) -> c_int;
type CuModuleUnloadFn = unsafe extern "system" fn( usize) -> c_int;
type CuModuleGetFunctionFn = unsafe extern "system" fn( *mut usize, usize, *const c_char) -> c_int;
type CuLaunchKernelFn = unsafe extern "system" fn(
    usize,
    c_uint, c_uint, c_uint,
    c_uint, c_uint, c_uint,
    c_uint,
    usize,
    *mut *mut c_void,
    *mut *mut c_void,
) -> c_int;

/// CUDA driver function table loaded once for device and resource operations.
#[derive( Clone, Copy)]
struct CudaDriverApi
{
    cu_init:                       CuInitFn,
    cu_get_error_string:           CuGetErrorStringFn,
    cu_device_get_count:           CuDeviceGetCountFn,
    cu_device_get:                 CuDeviceGetFn,
    cu_device_get_name:            CuDeviceGetNameFn,
    cu_device_get_attribute:       CuDeviceGetAttributeFn,
    cu_device_primary_ctx_retain:  CuDevicePrimaryCtxRetainFn,
    cu_device_primary_ctx_release: CuDevicePrimaryCtxReleaseFn,
    cu_ctx_push_current:           CuCtxPushCurrentFn,
    cu_ctx_pop_current:            CuHandleOutFn,
    cu_ctx_synchronize:            CuCtxSynchronizeFn,
    cu_driver_get_version:        CuDriverGetVersionFn,
    cu_stream_create:              CuHandleFlagsFn,
    cu_stream_destroy:             CuHandleFn,
    cu_stream_synchronize:         CuHandleFn,
    cu_event_create:               CuHandleFlagsFn,
    cu_event_destroy:              CuHandleFn,
    cu_event_record:               CuEventRecordFn,
    cu_event_query:                CuHandleFn,
    cu_event_synchronize:          CuHandleFn,
    cu_mem_host_alloc:             CuMemHostAllocFn,
    cu_mem_free_host:              CuMemFreeHostFn,
    cu_memcpy_htod_async:          CuMemcpyHtoDAsyncFn,
    cu_memcpy_dtoh_async:          CuMemcpyDtoHAsyncFn,
    cu_mem_alloc:                  CuMemAllocFn,
    cu_mem_free:                   CuMemFreeFn,
    cu_memcpy_htod:                CuMemcpyHtoDFn,
    cu_memcpy_dtoh:                CuMemcpyDtoHFn,
    cu_module_load_data_ex:        CuModuleLoadDataExFn,
    cu_module_unload:              CuModuleUnloadFn,
    cu_module_get_function:        CuModuleGetFunctionFn,
    cu_launch_kernel:              CuLaunchKernelFn,
}

unsafe impl Send for CudaDriverApi {}
unsafe impl Sync for CudaDriverApi {}

static CUDA_DRIVER: OnceLock< Result< CudaDriverApi, SwarmError>> = OnceLock::new();

//-------------------------------------------------------------------------------------------------

type NvrtcCreateProgramFn = unsafe extern "system" fn(
    *mut usize,
    *const c_char,
    *const c_char,
    c_int,
    *const *const c_char,
    *const *const c_char,
) -> c_int;
type NvrtcDestroyProgramFn = unsafe extern "system" fn( *mut usize) -> c_int;
type NvrtcCompileProgramFn = unsafe extern "system" fn( usize, c_int, *const *const c_char) -> c_int;
type NvrtcGetPtxSizeFn = unsafe extern "system" fn( usize, *mut usize) -> c_int;
type NvrtcGetPtxFn = unsafe extern "system" fn( usize, *mut c_char) -> c_int;
type NvrtcGetProgramLogSizeFn = unsafe extern "system" fn( usize, *mut usize) -> c_int;
type NvrtcGetProgramLogFn = unsafe extern "system" fn( usize, *mut c_char) -> c_int;

/// Runtime-compiler function table loaded for CUDA source compilation.
#[derive( Clone, Copy)]
struct NvrtcApi
{
    create_program:       NvrtcCreateProgramFn,
    destroy_program:      NvrtcDestroyProgramFn,
    compile_program:      NvrtcCompileProgramFn,
    get_ptx_size:         NvrtcGetPtxSizeFn,
    get_ptx:              NvrtcGetPtxFn,
    get_program_log_size: NvrtcGetProgramLogSizeFn,
    get_program_log:      NvrtcGetProgramLogFn,
}

unsafe impl Send for NvrtcApi {}
unsafe impl Sync for NvrtcApi {}

static NVRTC_API: OnceLock< Result< NvrtcApi, SwarmError>> = OnceLock::new();

//-------------------------------------------------------------------------------------------------

// Load proc
#[cfg( windows)]
unsafe fn   LoadProc< T: Copy>( module: *mut c_void, name: &CStr) -> Result< T, SwarmError>
{
    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    let     sym = unsafe { GetProcAddress( module, name.as_ptr()) };
    if sym.is_null()
    {
        return Err( SwarmError::DeviceUnavailable( format!(
            "Missing CUDA symbol '{}'",
            name.to_string_lossy()
        )));
    }
    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    return Ok( unsafe { std::mem::transmute_copy( &sym) });
}

// Load dll
#[cfg( windows)]
fn  LoadDll( path: &std::ffi::OsStr, flags: u32) -> *mut c_void
{
    use std::os::windows::ffi::OsStrExt;
    let     wide: Vec< u16> = path.encode_wide().chain( core::iter::once( 0)).collect();
    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    return unsafe { LoadLibraryExW( wide.as_ptr(), std::ptr::null_mut(), flags) };
}

// Load CUDA driver
#[cfg( windows)]
fn  LoadCudaDriver() -> Result< CudaDriverApi, SwarmError>
{
    let     module = LoadDll( "nvcuda.dll".as_ref(), K_LOAD_LIBRARY_SEARCH_SYSTEM32);
    if module.is_null()
    {
        return Err( SwarmError::DeviceUnavailable( "NVIDIA CUDA driver (nvcuda.dll) not found"));
    }

    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    let     api = unsafe {
        let     releaseSym = GetProcAddress( module, c"cuDevicePrimaryCtxRelease_v2".as_ptr());
        let     cu_device_primary_ctx_release: CuDevicePrimaryCtxReleaseFn = if !releaseSym.is_null()
        {
            std::mem::transmute_copy( &releaseSym)
        }
        else
        {
            LoadProc( module, c"cuDevicePrimaryCtxRelease")?
        };
        CudaDriverApi {
            cu_init:                       LoadProc( module, c"cuInit")?,
            cu_get_error_string:           LoadProc( module, c"cuGetErrorString")?,
            cu_device_get_count:           LoadProc( module, c"cuDeviceGetCount")?,
            cu_device_get:                 LoadProc( module, c"cuDeviceGet")?,
            cu_device_get_name:            LoadProc( module, c"cuDeviceGetName")?,
            cu_device_get_attribute:       LoadProc( module, c"cuDeviceGetAttribute")?,
            cu_device_primary_ctx_retain:  LoadProc( module, c"cuDevicePrimaryCtxRetain")?,
            cu_device_primary_ctx_release,
            cu_ctx_push_current:           LoadProc( module, c"cuCtxPushCurrent_v2")?,
            cu_ctx_pop_current:            LoadProc( module, c"cuCtxPopCurrent_v2")?,
            cu_ctx_synchronize:            LoadProc( module, c"cuCtxSynchronize")?,
            cu_driver_get_version:        LoadProc( module, c"cuDriverGetVersion")?,
            cu_stream_create:              LoadProc( module, c"cuStreamCreate")?,
            cu_stream_destroy:             LoadProc( module, c"cuStreamDestroy_v2")?,
            cu_stream_synchronize:         LoadProc( module, c"cuStreamSynchronize")?,
            cu_event_create:               LoadProc( module, c"cuEventCreate")?,
            cu_event_destroy:              LoadProc( module, c"cuEventDestroy_v2")?,
            cu_event_record:               LoadProc( module, c"cuEventRecord")?,
            cu_event_query:                LoadProc( module, c"cuEventQuery")?,
            cu_event_synchronize:          LoadProc( module, c"cuEventSynchronize")?,
            cu_mem_host_alloc:             LoadProc( module, c"cuMemHostAlloc")?,
            cu_mem_free_host:              LoadProc( module, c"cuMemFreeHost")?,
            cu_memcpy_htod_async:          LoadProc( module, c"cuMemcpyHtoDAsync_v2")?,
            cu_memcpy_dtoh_async:          LoadProc( module, c"cuMemcpyDtoHAsync_v2")?,
            cu_mem_alloc:                  LoadProc( module, c"cuMemAlloc_v2")?,
            cu_mem_free:                   LoadProc( module, c"cuMemFree_v2")?,
            cu_memcpy_htod:                LoadProc( module, c"cuMemcpyHtoD_v2")?,
            cu_memcpy_dtoh:                LoadProc( module, c"cuMemcpyDtoH_v2")?,
            cu_module_load_data_ex:        LoadProc( module, c"cuModuleLoadDataEx")?,
            cu_module_unload:              LoadProc( module, c"cuModuleUnload")?,
            cu_module_get_function:        LoadProc( module, c"cuModuleGetFunction")?,
            cu_launch_kernel:              LoadProc( module, c"cuLaunchKernel")?,
        }
    };

    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    let     initRes = unsafe { ( api.cu_init)( 0) };
    if initRes != K_CUDA_SUCCESS
    {
        return Err( SwarmError::DeviceUnavailable( format!(
            "cuInit failed ({})",
            DriverErrorText( &api, initRes)
        )));
    }
    return Ok( api);
}

// Load CUDA driver
#[cfg( not( windows))]
fn  LoadCudaDriver() -> Result< CudaDriverApi, SwarmError>
{
    return Err( SwarmError::DeviceUnavailable(
        "CudaOxide driver loader is currently implemented for Windows",
    ));
}

// Load nvrtc
#[cfg( windows)]
fn  LoadNvrtc() -> Result< NvrtcApi, SwarmError>
{
    let     candidates = [
        "nvrtc64_130_0.dll",
        "nvrtc64_120_0.dll",
    ];
    let     mut module: *mut c_void = std::ptr::null_mut();
    let     configured = std::env::var_os( "CUDA_PATH").map( std::path::PathBuf::from)
        .filter( |path| path.is_absolute());
    let     installed = std::path::Path::new( r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v13.3");
    let     flags = K_LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | K_LOAD_LIBRARY_SEARCH_SYSTEM32;
    let     loadToolkit = |root: &std::path::Path, dll: &str| {
        let     bin = root.join( "bin");
        let     module = LoadDll( bin.join( "x64").join( dll).as_os_str(), flags);
        if module.is_null()
        {
            return LoadDll( bin.join( dll).as_os_str(), flags);
        }
        return module;
    };
    USeg::FromLen( candidates.len() as u32).Span( |idx| {
        let     dll = candidates[idx as usize];
        if let Some( path) = configured.as_deref()
        {
            module = loadToolkit( path, dll);
        }
        if module.is_null()
        {
            module = loadToolkit( installed, dll);
        }
        return module.is_null();
    });

    if module.is_null()
    {
        return Err( SwarmError::CompilationError(
            "NVRTC runtime compiler DLL (nvrtc64_130_0.dll / nvrtc64_120_0.dll) not found",
        ));
    }

    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    return unsafe {
        Ok( NvrtcApi {
            create_program:       LoadProc( module, c"nvrtcCreateProgram")?,
            destroy_program:      LoadProc( module, c"nvrtcDestroyProgram")?,
            compile_program:      LoadProc( module, c"nvrtcCompileProgram")?,
            get_ptx_size:         LoadProc( module, c"nvrtcGetPTXSize")?,
            get_ptx:              LoadProc( module, c"nvrtcGetPTX")?,
            get_program_log_size: LoadProc( module, c"nvrtcGetProgramLogSize")?,
            get_program_log:      LoadProc( module, c"nvrtcGetProgramLog")?,
        })
    };
}

// Load nvrtc
#[cfg( not( windows))]
fn  LoadNvrtc() -> Result< NvrtcApi, SwarmError>
{
    return Err( SwarmError::CompilationError(
        "NVRTC loader is currently implemented for Windows",
    ));
}

// Load the CUDA driver function table
fn  Driver() -> Result< &'static CudaDriverApi, SwarmError>
{
    return CUDA_DRIVER.get_or_init( LoadCudaDriver).as_ref().map_err( Clone::clone);
}

// Load the CUDA runtime-compiler function table
fn  Nvrtc() -> Result< &'static NvrtcApi, SwarmError>
{
    return NVRTC_API.get_or_init( LoadNvrtc).as_ref().map_err( Clone::clone);
}

// Driver error text
fn  DriverErrorText( api: &CudaDriverApi, code: c_int) -> String
{
    let     mut ptr: *const c_char = std::ptr::null();
    // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
    let     res = unsafe { ( api.cu_get_error_string)( code, &mut ptr) };
    if res == K_CUDA_SUCCESS && !ptr.is_null()
    {
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        return unsafe { CStr::from_ptr( ptr) }.to_string_lossy().into_owned();
    }
    return format!( "CUDA error {}", code);
}

// Check CUDA
fn  CheckCuda( api: &CudaDriverApi, code: c_int, context: &str) -> Result< (), SwarmError>
{
    if code == K_CUDA_SUCCESS
    {
        return Ok( ());
    }
    return Err( SwarmError::ExecutionError( format!(
        "{}: {}",
        context,
        DriverErrorText( api, code)
    )));
}

/// Scoped CUDA context activation that restores the previous context on drop.
struct CudaContextGuard
{
    _Api: &'static CudaDriverApi,
}

impl CudaContextGuard
{
    // Append an item to the container
    fn  Push( context: usize) -> Result< Self, SwarmError>
    {
        let     api = Driver()?;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        CheckCuda( api, unsafe { ( api.cu_ctx_push_current)( context) }, "cuCtxPushCurrent")?;
        return Ok( Self { _Api: api });
    }
}

impl Drop for CudaContextGuard
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        let     mut previous = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        unsafe { ( self._Api.cu_ctx_pop_current)( &mut previous) };
    }
}

//-------------------------------------------------------------------------------------------------

/// Owned CUDA device buffer managed via `cuMemAlloc_v2` / `cuMemFree_v2`.
pub struct CudaBuffer
{
    _Ptr:    u64,
    _Size:   usize,
    _Usage:  BufferUsage,
    _Device: i32,
    _Ctx:    usize,
}

unsafe impl Send for CudaBuffer {}
unsafe impl Sync for CudaBuffer {}

impl CudaBuffer
{
    #[inline]
    pub fn  DevicePtr( &self) -> u64
    {
        return self._Ptr;
    }

    #[inline]
    pub fn  Size( &self) -> usize
    {
        return self._Size;
    }

    #[inline]
    pub fn  Usage( &self) -> BufferUsage
    {
        return self._Usage;
    }
}

impl Drop for CudaBuffer
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            if let Ok( _context) = CudaContextGuard::Push( self._Ctx)
            {
                // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
                unsafe { ( api.cu_mem_free)( self._Ptr) };
            }
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_device_primary_ctx_release)( self._Device) };
        }
    }
}

impl ISwarmBufferRef for CudaBuffer
{
    fn  BufferId( &self) -> usize
    {
        return self._Ptr as usize;
    }

    fn  ByteSize( &self) -> usize
    {
        return self._Size;
    }
}

//-------------------------------------------------------------------------------------------------

/// Loaded CUDA module and entry-point function handle.
pub struct CudaKernel
{
    _Module:     usize,
    _Function:   usize,
    _Op:         Option< StandardOp>,
    _Label:      String,
    _EntryPoint: String,
    _Device:     i32,
    _Ctx:        usize,
}

unsafe impl Send for CudaKernel {}
unsafe impl Sync for CudaKernel {}

impl CudaKernel
{
    #[inline]
    pub fn  Label( &self) -> &str
    {
        return &self._Label;
    }

    #[inline]
    pub fn  EntryPoint( &self) -> &str
    {
        return &self._EntryPoint;
    }

    #[inline]
    pub fn  Op( &self) -> Option< StandardOp>
    {
        return self._Op;
    }
}

impl Drop for CudaKernel
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            if let Ok( _context) = CudaContextGuard::Push( self._Ctx)
            {
                // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
                unsafe { ( api.cu_module_unload)( self._Module) };
            }
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_device_primary_ctx_release)( self._Device) };
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Loaded multi-kernel CUDA module compiled from PTX or NVRTC C++ source.
pub struct CudaProgram
{
    _Module: usize,
    _Label:  String,
    _Device: i32,
    _Ctx:    usize,
}

unsafe impl Send for CudaProgram {}
unsafe impl Sync for CudaProgram {}

impl CudaProgram
{
    #[inline]
    pub fn  Label( &self) -> &str
    {
        return &self._Label;
    }

    /// Looks up a kernel entry point inside this loaded CUDA module.
    pub fn  Function< 'a>( &'a self, entryPoint: &str) -> Result< CudaFunction< 'a>, SwarmError>
    {
        let     entryC = CString::new( entryPoint)
            .map_err( |_| SwarmError::CompilationError( "Entry point contains interior NUL byte"))?;
        let     _context = CudaContextGuard::Push( self._Ctx)?;
        let     api = Driver()?;
        let     mut func: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     funcRes = unsafe {
            ( api.cu_module_get_function)( &mut func, self._Module, entryC.as_ptr())
        };
        if funcRes != K_CUDA_SUCCESS
        {
            return Err( SwarmError::CompilationError( format!(
                "cuModuleGetFunction '{}' failed ({})",
                entryPoint,
                DriverErrorText( api, funcRes)
            )));
        }
        return Ok( CudaFunction {
            _Program:    self,
            _Function:   func,
            _EntryPoint: entryPoint.to_string(),
        });
    }
}

impl Drop for CudaProgram
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            if let Ok( _context) = CudaContextGuard::Push( self._Ctx)
            {
                // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
                unsafe { ( api.cu_module_unload)( self._Module) };
            }
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_device_primary_ctx_release)( self._Device) };
        }
    }
}

/// Borrowed entry-point handle inside a loaded `CudaProgram`.
pub struct CudaFunction< 'a>
{
    _Program:    &'a CudaProgram,
    _Function:   usize,
    _EntryPoint: String,
}

impl CudaFunction< '_>
{
    #[inline]
    pub fn  EntryPoint( &self) -> &str
    {
        return &self._EntryPoint;
    }
}

/// Typed kernel launch argument for `CudaStream::Launch`.
pub enum CudaArg< 'a>
{
    Buffer( &'a CudaBuffer),
    U32( u32),
    F32( f32),
}

/// Nonblocking CUDA stream paired with a completion event for async kernel batches.
pub struct CudaStream< 'a>
{
    _Engine: &'a CudaOxideEngine,
    _Stream: usize,
    _Event:  usize,
}

unsafe impl Send for CudaStream< '_> {}

impl< 'a> CudaStream< 'a>
{
    // Construct CudaStream
    pub fn  New( engine: &'a CudaOxideEngine) -> Result< Self, SwarmError>
    {
        let     context = engine.BindContext()?;
        let     api = context._Api;
        let     mut stream = Self {
            _Engine: engine,
            _Stream: 0,
            _Event:  0,
        };
        CheckCuda(
            api,
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_stream_create)( &mut stream._Stream, K_CU_STREAM_NON_BLOCKING) },
            "cuStreamCreate",
        )?;
        CheckCuda(
            api,
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_event_create)( &mut stream._Event, K_CU_EVENT_DISABLE_TIMING) },
            "cuEventCreate",
        )?;
        return Ok( stream);
    }

    /// Launches a `CudaFunction` asynchronously on this stream with validated buffers and dims.
    ///
    /// # Safety
    /// The kernel's parameter signature, grid/block work decomposition, and alias rules must match
    /// the supplied arguments, and all passed `CudaBuffer` allocations must outlive execution.
    pub unsafe fn  Launch(
        &self,
        func: &CudaFunction< '_>,
        gridDim: ( u32, u32, u32),
        blockDim: ( u32, u32, u32),
        args: Arr< '_, CudaArg< '_>>,
    ) -> Result< (), SwarmError>
    {
        if gridDim.0 == 0 || gridDim.1 == 0 || gridDim.2 == 0
            || blockDim.0 == 0 || blockDim.1 == 0 || blockDim.2 == 0
        {
            return Err( SwarmError::ExecutionError(
                "CUDA launch grid and block dimensions must be non-zero",
            ));
        }
        if func._Program._Ctx != self._Engine._Ctx
        {
            return Err( SwarmError::ExecutionError( "CUDA program belongs to a different context"));
        }

        #[repr( C)]
        enum ArgSlot
        {
            Ptr( u64),
            U32( u32),
            F32( f32),
        }

        let     mut ctxErr = Ok( ());
        let     mut slots = Stash::WithCapacity( args.Len());
        args.USeg().Span( |idx| {
            match args[idx]
            {
                CudaArg::Buffer( buf) => {
                    if let Err( err) = self._Engine.ValidateBufferContext( buf)
                    {
                        ctxErr = Err( err);
                        return false;
                    }
                    slots.Push( ArgSlot::Ptr( buf._Ptr));
                }
                CudaArg::U32( val) => slots.Push( ArgSlot::U32( val)),
                CudaArg::F32( val) => slots.Push( ArgSlot::F32( val)),
            }
            return true;
        });
        ctxErr?;

        let     mut ptrs = Stash::WithCapacity( slots.Len());
        let     mut slotsMut = slots.MutArr();
        USeg::FromLen( slotsMut.Len()).Traverse( |idx| {
            let     ptr = match &mut slotsMut[idx]
            {
                ArgSlot::Ptr( v) => ( v as *mut u64).cast::< c_void>(),
                ArgSlot::U32( v) => ( v as *mut u32).cast::< c_void>(),
                ArgSlot::F32( v) => ( v as *mut f32).cast::< c_void>(),
            };
            ptrs.Push( ptr);
        });

        let     context = self._Engine.BindContext()?;
        let     api = context._Api;
        let     params: &mut [*mut c_void] = ptrs.MutArr().into();
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe {
            ( api.cu_launch_kernel)(
                func._Function,
                gridDim.0,
                gridDim.1,
                gridDim.2,
                blockDim.0,
                blockDim.1,
                blockDim.2,
                0,
                self._Stream,
                params.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        return CheckCuda( api, res, "cuLaunchKernel");
    }

    /// Records the stream completion event after all prior queued launches.
    pub fn  RecordEvent( &self) -> Result< (), SwarmError>
    {
        let     context = self._Engine.BindContext()?;
        let     api = context._Api;
        return CheckCuda(
            api,
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_event_record)( self._Event, self._Stream) },
            "cuEventRecord",
        );
    }

    /// Non-blocking completion check for the most recently recorded event.
    pub fn  QueryEvent( &self) -> Result< bool, SwarmError>
    {
        let     context = self._Engine.BindContext()?;
        let     api = context._Api;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe { ( api.cu_event_query)( self._Event) };
        if res == K_CUDA_SUCCESS
        {
            return Ok( true);
        }
        if res == K_CUDA_NOT_READY
        {
            return Ok( false);
        }
        return CheckCuda( api, res, "cuEventQuery").map( |_| true);
    }

    /// Blocks until every operation queued on this stream completes.
    pub fn  Synchronize( &self) -> Result< (), SwarmError>
    {
        let     context = self._Engine.BindContext()?;
        let     api = context._Api;
        return CheckCuda(
            api,
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( api.cu_stream_synchronize)( self._Stream) },
            "cuStreamSynchronize",
        );
    }
}

impl Drop for CudaStream< '_>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( context) = self._Engine.BindContext()
        {
            let     api = context._Api;
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe {
                if self._Stream != 0
                {
                    let _ = ( api.cu_stream_synchronize)( self._Stream);
                    let _ = ( api.cu_stream_destroy)( self._Stream);
                }
                if self._Event != 0
                {
                    let _ = ( api.cu_event_destroy)( self._Event);
                }
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// CUDA compute engine executing PTX and NVRTC-compiled kernels through `nvcuda.dll`.
pub struct CudaOxideEngine
{
    _Device:       i32,
    _Ctx:          usize,
    _DeviceName:   String,
    _ComputeMajor: i32,
    _ComputeMinor: i32,
}

unsafe impl Send for CudaOxideEngine {}
unsafe impl Sync for CudaOxideEngine {}

impl Drop for CudaOxideEngine
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe {
                let _ = ( api.cu_device_primary_ctx_release)( self._Device);
            }
        }
    }
}

impl CudaOxideEngine
{
    // Try to new
    pub fn  TryNew() -> Option< Self>
    {
        return Self::WithDevice( 0).ok();
    }

    // Construct CudaOxideEngine
    pub fn  New() -> Result< Self, SwarmError>
    {
        return Self::WithDevice( 0);
    }

    // Construct with device
    pub fn  WithDevice( ordinal: i32) -> Result< Self, SwarmError>
    {
        let     api = Driver()?;
        let     mut count: c_int = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe { ( api.cu_device_get_count)( &mut count) };
        if res != K_CUDA_SUCCESS
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuDeviceGetCount failed ({})",
                DriverErrorText( api, res)
            )));
        }
        if count <= 0 || ordinal < 0 || ordinal >= count
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "No CUDA device at ordinal {} (device count: {})",
                ordinal, count
            )));
        }

        let     mut dev: c_int = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe { ( api.cu_device_get)( &mut dev, ordinal) };
        if res != K_CUDA_SUCCESS
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuDeviceGet failed ({})",
                DriverErrorText( api, res)
            )));
        }

        let     mut nameBuf = [0i8; 256];
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     nameRes = unsafe { ( api.cu_device_get_name)( nameBuf.as_mut_ptr(), 256, dev) };
        let     deviceName = if nameRes == K_CUDA_SUCCESS
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { CStr::from_ptr( nameBuf.as_ptr()) }
                .to_string_lossy()
                .trim()
                .to_string()
        }
        else
        {
            format!( "CUDA Device {}", ordinal)
        };

        let     mut major: c_int = 7;
        let     mut minor: c_int = 5;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        unsafe {
            let _ = ( api.cu_device_get_attribute)( &mut major, K_CU_DEVICE_ATTR_COMPUTE_MAJOR, dev);
            let _ = ( api.cu_device_get_attribute)( &mut minor, K_CU_DEVICE_ATTR_COMPUTE_MINOR, dev);
        }

        let     mut ctx: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     ctxRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut ctx, dev) };
        if ctxRes != K_CUDA_SUCCESS
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuDevicePrimaryCtxRetain failed ({})",
                DriverErrorText( api, ctxRes)
            )));
        }
        return Ok( Self {
            _Device:       dev,
            _Ctx:          ctx,
            _DeviceName:   deviceName,
            _ComputeMajor: major,
            _ComputeMinor: minor,
        });
    }

    #[inline]
    pub fn  DeviceName( &self) -> &str
    {
        return &self._DeviceName;
    }

    // Compute capability
    #[inline]
    pub fn  ComputeCapability( &self) -> ( i32, i32)
    {
        return ( self._ComputeMajor, self._ComputeMinor);
    }

    // Query the CUDA driver version through the loaded driver API
    pub fn  DriverVersion( &self) -> Result< i32, SwarmError>
    {
        let     api = Driver()?;
        let     mut version = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        CheckCuda( api, unsafe { ( api.cu_driver_get_version)( &mut version) }, "cuDriverGetVersion")?;
        return Ok( version);
    }

    // Bind context
    fn  BindContext( &self) -> Result< CudaContextGuard, SwarmError>
    {
        return CudaContextGuard::Push( self._Ctx);
    }

    // Validate buffer context
    fn  ValidateBufferContext( &self, buffer: &CudaBuffer) -> Result< (), SwarmError>
    {
        if buffer._Ctx != self._Ctx
        {
            return Err( SwarmError::BufferError( "CUDA buffer belongs to a different context"));
        }
        return Ok(());
    }

    // Write buffer
    pub fn  WriteBuffer( &self, target: &CudaBuffer, data: Arr< '_, u8>) -> Result< (), SwarmError>
    {
        self.ValidateBufferContext( target)?;
        let     byteLen = data.Len() as usize;
        if byteLen > target.Size()
        {
            return Err( SwarmError::BufferError( format!(
                "CudaOxide WriteBuffer overflow: write {} bytes exceeds buffer capacity {}",
                byteLen,
                target.Size()
            )));
        }
        if byteLen == 0
        {
            return Ok( ());
        }
        let     context = self.BindContext()?;
        let     api = context._Api;
        let     slice: &[u8] = data.into();
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe {
            ( api.cu_memcpy_htod)( target._Ptr, slice.as_ptr() as *const c_void, byteLen)
        };
        return CheckCuda( api, res, "cuMemcpyHtoD_v2");
    }

    // Validate buffer ownership and copy the requested bytes from device to host
    pub fn  ReadbackBuffer( &self, source: &CudaBuffer, byteCount: usize) -> Result< Buff< u8>, SwarmError>
    {
        self.ValidateBufferContext( source)?;
        if byteCount > source.Size()
        {
            return Err( SwarmError::BufferError( format!(
                "CudaOxide ReadbackBuffer overflow: requested {} bytes from buffer of size {}",
                byteCount,
                source.Size()
            )));
        }
        let     countU32 = u32::try_from( byteCount)
            .map_err( |_| SwarmError::BufferError( "Readback size exceeds u32 capacity"))?;
        let     mut out = Buff::FromDispenser( countU32, |_| 0u8);
        if byteCount == 0
        {
            return Ok( out);
        }
        let     context = self.BindContext()?;
        let     api = context._Api;
        let     slice: &mut [u8] = out.MutArr().into();
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe {
            ( api.cu_memcpy_dtoh)( slice.as_mut_ptr() as *mut c_void, source._Ptr, byteCount)
        };
        CheckCuda( api, res, "cuMemcpyDtoH_v2")?;
        return Ok( out);
    }

    // Read back device bytes and decode them as unsigned 32-bit values
    pub fn  ReadbackU32( &self, source: &CudaBuffer, count: usize) -> Result< Buff< u32>, SwarmError>
    {
        let     byteSize = count
            .checked_mul( 4)
            .ok_or_else( || SwarmError::BufferError( "ReadbackU32 byte size overflow"))?;
        let     bytes = self.ReadbackBuffer( source, byteSize)?;
        let     countU32 = count as u32;
        return Ok( Buff::FromDispenser( countU32, |idx| {
            let     off = idx * 4;
            u32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        }));
    }

    // Read back device bytes and decode them as 32-bit floats
    pub fn  ReadbackF32( &self, source: &CudaBuffer, count: usize) -> Result< Buff< f32>, SwarmError>
    {
        let     byteSize = count
            .checked_mul( 4)
            .ok_or_else( || SwarmError::BufferError( "ReadbackF32 byte size overflow"))?;
        let     bytes = self.ReadbackBuffer( source, byteSize)?;
        let     countU32 = count as u32;
        return Ok( Buff::FromDispenser( countU32, |idx| {
            let     off = idx * 4;
            f32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        }));
    }

    // Compile nvrtc ptx
    fn  CompileNvrtcPtx( &self, label: &str, cudaSource: &str) -> Result< String, SwarmError>
    {
        let     nvrtc = Nvrtc()?;
        let     srcC = CString::new( cudaSource)
            .map_err( |_| SwarmError::CompilationError( "CUDA source contains interior NUL byte"))?;
        let     nameC = CString::new( format!( "{}.cu", label))
            .map_err( |_| SwarmError::CompilationError( "Kernel label contains interior NUL byte"))?;

        let     mut prog: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     createRes = unsafe {
            ( nvrtc.create_program)(
                &mut prog,
                srcC.as_ptr(),
                nameC.as_ptr(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if createRes != 0
        {
            return Err( SwarmError::CompilationError( format!(
                "nvrtcCreateProgram failed with code {}",
                createRes
            )));
        }

        let     archOpt = CString::new( format!(
            "--gpu-architecture=compute_{}{}",
            self._ComputeMajor, self._ComputeMinor
        ))
        .unwrap();
        let     opts = [archOpt.as_ptr()];
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     compileRes = unsafe { ( nvrtc.compile_program)( prog, 1, opts.as_ptr()) };
        if compileRes != 0
        {
            let     mut logSize: usize = 0;
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            let     logResult = unsafe { ( nvrtc.get_program_log_size)( prog, &mut logSize) };
            let     Ok( logCap) = u32::try_from( logSize) else
            {
                // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
                unsafe { ( nvrtc.destroy_program)( &mut prog) };
                return Err( SwarmError::CompilationError( "NVRTC log exceeds u32 capacity"));
            };
            let     mut logBuf = Buff::FromDispenser( logCap, |_| 0u8);
            if logResult == 0 && logSize > 1
            {
                let     slice: &mut [u8] = logBuf.MutArr().into();
                // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
                let     _ = unsafe {
                    ( nvrtc.get_program_log)( prog, slice.as_mut_ptr() as *mut c_char)
                };
            }
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            let     _ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
            let     logSlice: &[u8] = logBuf.Arr().into();
            let     logText = String::from_utf8_lossy( logSlice)
                .trim_end_matches( '\0')
                .to_string();
            return Err( SwarmError::CompilationError( format!(
                "NVRTC compilation failed ({}): {}",
                compileRes, logText
            )));
        }

        let     mut ptxSize: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     sizeRes = unsafe { ( nvrtc.get_ptx_size)( prog, &mut ptxSize) };
        if sizeRes != 0 || ptxSize == 0
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            let     _ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
            return Err( SwarmError::CompilationError( "nvrtcGetPTXSize failed"));
        }
        let     Ok( ptxCap) = u32::try_from( ptxSize) else
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe { ( nvrtc.destroy_program)( &mut prog) };
            return Err( SwarmError::CompilationError( "NVRTC PTX exceeds u32 capacity"));
        };
        let     mut ptxBuf = Buff::FromDispenser( ptxCap, |_| 0u8);
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     getRes = unsafe {
            let     slice: &mut [u8] = ptxBuf.MutArr().into();
            ( nvrtc.get_ptx)( prog, slice.as_mut_ptr() as *mut c_char)
        };
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     _ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
        if getRes != 0
        {
            return Err( SwarmError::CompilationError( "nvrtcGetPTX failed"));
        }
        let     ptxSlice: &[u8] = ptxBuf.Arr().into();
        return Ok( String::from_utf8_lossy( ptxSlice)
            .trim_end_matches( '\0')
            .to_string());
    }

    // Load ptx module
    fn  LoadPtxModule( &self, ptxSource: &str) -> Result< ( usize, usize), SwarmError>
    {
        let     ptxC = CString::new( ptxSource)
            .map_err( |_| SwarmError::CompilationError( "PTX source contains interior NUL byte"))?;
        let     context = self.BindContext()?;
        let     api = context._Api;
        let     mut errorLog = [0u8; 4096];
        let     logLen = errorLog.len();
        let     mut jitOpts = [
            K_CU_JIT_ERROR_LOG_BUFFER,
            K_CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES,
        ];
        let     mut jitVals = [
            errorLog.as_mut_ptr() as *mut c_void,
            logLen as *mut c_void,
        ];

        let     mut module: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     loadRes = unsafe {
            ( api.cu_module_load_data_ex)(
                &mut module,
                ptxC.as_ptr() as *const c_void,
                jitOpts.len() as c_uint,
                jitOpts.as_mut_ptr(),
                jitVals.as_mut_ptr(),
            )
        };
        if loadRes != K_CUDA_SUCCESS
        {
            let     logText = CStr::from_bytes_until_nul( &errorLog)
                .map( |s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Err( SwarmError::CompilationError( format!(
                "cuModuleLoadDataEx failed ({}): {}",
                DriverErrorText( api, loadRes),
                logText.trim()
            )));
        }

        let     mut retainedCtx: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     retainRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut retainedCtx, self._Device) };
        if retainRes != K_CUDA_SUCCESS
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe {
                let _ = ( api.cu_module_unload)( module);
            }
            return Err( SwarmError::ExecutionError( format!(
                "cuDevicePrimaryCtxRetain failed ({})",
                DriverErrorText( api, retainRes)
            )));
        }
        return Ok( ( module, retainedCtx));
    }

    /// Compile CUDA C++ source at runtime via NVRTC into a reusable multi-kernel `CudaProgram`.
    pub fn  CompileCudaModule( &self, label: &str, cudaSource: &str) -> Result< CudaProgram, SwarmError>
    {
        let     ptxStr = self.CompileNvrtcPtx( label, cudaSource)?;
        let     ( module, retainedCtx) = self.LoadPtxModule( &ptxStr)?;
        return Ok( CudaProgram {
            _Module: module,
            _Label:  label.to_string(),
            _Device: self._Device,
            _Ctx:    retainedCtx,
        });
    }

    /// Compile CUDA C++ source at runtime via NVRTC and load the resulting PTX module.
    pub fn  CompileCuda(
        &self, label: &str, entryPoint: &str, cudaSource: &str,
    ) -> Result< CudaKernel, SwarmError>
    {
        let     ptxStr = self.CompileNvrtcPtx( label, cudaSource)?;
        return self.CompileKernel( label, entryPoint, &KernelSource::Ptx( ptxStr));
    }

    /// # Safety
    /// Parameters must match the kernel ABI and reference initialized argument storage. The caller
    /// must keep the kernel and device resources alive and respect their access until completion.
    pub unsafe fn  LaunchRaw(
        &self,
        kernel: &CudaKernel,
        gridDim: ( u32, u32, u32),
        blockDim: ( u32, u32, u32),
        kernelParams: crate::silo::MutArr< '_, *mut c_void>,
    ) -> Result< (), SwarmError>
    {
        let     context = self.BindContext()?;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        return unsafe { self.LaunchOnStream( context._Api, kernel, gridDim, blockDim, 0, kernelParams) };
    }

    // Launch on stream
    unsafe fn  LaunchOnStream(
        &self, api: &CudaDriverApi, kernel: &CudaKernel, gridDim: ( u32, u32, u32),
        blockDim: ( u32, u32, u32), stream: usize, kernelParams: crate::silo::MutArr< '_, *mut c_void>,
    ) -> Result< (), SwarmError>
    {
        if gridDim.0 == 0 || gridDim.1 == 0 || gridDim.2 == 0
            || blockDim.0 == 0 || blockDim.1 == 0 || blockDim.2 == 0
        {
            return Err( SwarmError::ExecutionError(
                "CUDA launch grid and block dimensions must be non-zero",
            ));
        }
        if kernel._Ctx != self._Ctx
        {
            return Err( SwarmError::ExecutionError( "CUDA kernel belongs to a different context"));
        }
        let     params: &mut [*mut c_void] = kernelParams.into();
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe {
            ( api.cu_launch_kernel)(
                kernel._Function,
                gridDim.0,
                gridDim.1,
                gridDim.2,
                blockDim.0,
                blockDim.1,
                blockDim.2,
                0,
                stream,
                params.as_mut_ptr(),
                std::ptr::null_mut(),
            )
        };
        return CheckCuda( api, res, "cuLaunchKernel");
    }
}

impl IComputeBackend for CudaOxideEngine
{
    type Buffer = CudaBuffer;
    type Kernel = CudaKernel;

    fn  Backend( &self) -> BackendKind
    {
        return BackendKind::CudaOxide;
    }

    fn  EntryPoint( &self, op: StandardOp) -> &'static str
    {
        return crate::swarm::ops::StandardOpEntryPoint( op, BackendKind::CudaOxide);
    }

    // Select the PTX source for the standard CUDA operation
    fn  Source( &self, op: StandardOp) -> Result< KernelSource, SwarmError>
    {
        return Ok( KernelSource::Ptx( StandardOpPtx( op)));
    }

    // Create buffer
    fn  CreateBuffer(
        &self, _label: &str, size: usize, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let     context = self.BindContext()?;
        let     api = context._Api;
        let     allocSize = size.max( 4);
        let     mut ptr: u64 = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe { ( api.cu_mem_alloc)( &mut ptr, allocSize) };
        CheckCuda( api, res, "cuMemAlloc_v2")?;
        let     mut retainedCtx: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     retainRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut retainedCtx, self._Device) };
        if retainRes != K_CUDA_SUCCESS
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe {
                let _ = ( api.cu_mem_free)( ptr);
            }
            return Err( SwarmError::ExecutionError( format!(
                "cuDevicePrimaryCtxRetain failed ({})",
                DriverErrorText( api, retainRes)
            )));
        }
        return Ok( CudaBuffer {
            _Ptr:    ptr,
            _Size:   size,
            _Usage:  usage,
            _Device: self._Device,
            _Ctx:    retainedCtx,
        });
    }

    // Create buffer init
    fn  CreateBufferInit(
        &self, label: &str, data: Arr< '_, u8>, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let     buf = <Self as IComputeBackend>::CreateBuffer( self, label, data.Len() as usize, usage)?;
        self.WriteBuffer( &buf, data)?;
        return Ok( buf);
    }

    // Compile kernel
    fn  CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result< Self::Kernel, SwarmError>
    {
        if source.Kind() != KernelSourceKind::Ptx
        {
            return Err( SwarmError::CompilationError(
                "CudaOxide CompileKernel requires KernelSourceKind::Ptx",
            ));
        }

        let     operations = [
            StandardOp::Double, StandardOp::VectorAdd, StandardOp::Collatz,
            StandardOp::PointCloud, StandardOp::CameraTransform,
        ];
        let     mut op = None;
        Arr::from( &operations).USeg().Span( |idx| {
            let     candidate = operations[idx as usize];
            if entry_point == self.EntryPoint( candidate) && source.Code() == StandardOpPtx( candidate)
            {
                op = Some( candidate);
                return false;
            }
            return true;
        });

        let     entryC = CString::new( entry_point)
            .map_err( |_| SwarmError::CompilationError( "Entry point contains interior NUL byte"))?;
        let     ( module, retainedCtx) = self.LoadPtxModule( source.Code())?;
        let     context = self.BindContext()?;
        let     api = context._Api;

        let     mut func: usize = 0;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     funcRes = unsafe {
            ( api.cu_module_get_function)( &mut func, module, entryC.as_ptr())
        };
        if funcRes != K_CUDA_SUCCESS
        {
            // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
            unsafe {
                let _ = ( api.cu_module_unload)( module);
                let _ = ( api.cu_device_primary_ctx_release)( self._Device);
            }
            return Err( SwarmError::CompilationError( format!(
                "cuModuleGetFunction '{}' failed ({})",
                entry_point,
                DriverErrorText( api, funcRes)
            )));
        }

        return Ok( CudaKernel {
            _Module:     module,
            _Function:   func,
            _Op:         op,
            _Label:      label.to_string(),
            _EntryPoint: entry_point.to_string(),
            _Device:     self._Device,
            _Ctx:        retainedCtx,
        });
    }

    // Dispatch the prepared compute work
    fn  Dispatch(
        &self, kernel: &Self::Kernel, buffers: Arr< '_, &Self::Buffer>, dim: WorkgroupDim,
    ) -> Result< (), SwarmError>
    {
        let     Some( op) = kernel.Op() else
        {
            return Err( SwarmError::InvalidKernelSource( "Custom CUDA kernels require an explicit launch contract"));
        };
        let     desc = StandardOpDescriptor::ForOp( op);
        let     review = desc.ValidateAndPlan( buffers, dim, BackendKind::CudaOxide)?;
        let     mut bindingResult = Ok(());
        buffers.USeg().Span( |idx| {
            bindingResult = self.ValidateBufferContext( buffers[idx]);
            return bindingResult.is_ok();
        });
        bindingResult?;
        let     mut ptrs = Buff::FromDispenser( buffers.Len(), |idx| buffers[idx]._Ptr);
        let     mut activeItems = review.ActiveItems();
        let     mut params = Stash::WithCapacity( buffers.Len() + 1);
        ptrs.TraverseMut( |ptr| params.Push( (ptr as *mut u64).cast::< c_void>()));
        params.Push( (&mut activeItems as *mut u32).cast::< c_void>());
        // The exact bundled source determines the ABI. Wait on stream zero before the caller's
        // buffer and kernel borrows end.
        let     context = self.BindContext()?;
        let     api = context._Api;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        unsafe {
            self.LaunchOnStream(
                api, kernel, ( dim.X(), dim.Y(), dim.Z()), ( desc.workgroup_width, 1, 1), 0,
                params.MutArr(),
            )?;
            return CheckCuda( api, ( api.cu_stream_synchronize)( 0), "cuStreamSynchronize");
        }
    }

    // Wait for submitted device work to complete
    fn  Synchronize( &self) -> Result< (), SwarmError>
    {
        let     context = self.BindContext()?;
        let     api = context._Api;
        // SAFETY: CUDA/NVRTC driver function pointers are resolved from loaded libraries with valid context/stream/buffer handles.
        let     res = unsafe { ( api.cu_ctx_synchronize)() };
        return CheckCuda( api, res, "cuCtxSynchronize");
    }
}

//-------------------------------------------------------------------------------------------------
