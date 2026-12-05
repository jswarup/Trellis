// cuda_engine.rs ---------------------------------------------------------------------------------
//! Dynamic CUDA Driver (`nvcuda.dll`) and NVRTC (`nvrtc64_*.dll`) compute backend for Swarm.

use	crate::silo::{ Arr, Buff, Stash, USeg };
use	crate::swarm::backend::IComputeBackend;
use	crate::swarm::ops::{
    ISwarmBufferRef, StandardOp, StandardOpDescriptor, StandardOpPtx,
};
use	crate::swarm::traits::{
    BackendKind, BufferUsage, KernelSource, KernelSourceKind, SwarmError, WorkgroupDim,
};
use	core::ffi::{ c_char, c_int, c_uint, c_void, CStr };
use	std::ffi::CString;
use	std::sync::OnceLock;

//-------------------------------------------------------------------------------------------------

const K_CUDA_SUCCESS: c_int = 0;
const K_CU_DEVICE_ATTR_COMPUTE_MAJOR: c_int = 75;
const K_CU_DEVICE_ATTR_COMPUTE_MINOR: c_int = 76;
const K_CU_JIT_ERROR_LOG_BUFFER: c_int = 5;
const K_CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES: c_int = 6;

//-------------------------------------------------------------------------------------------------

#[cfg( windows)]
#[link( name = "kernel32")]
unsafe extern "system"
{
    fn	LoadLibraryW( lpLibFileName: *const u16) -> *mut c_void;
    fn	GetProcAddress( hModule: *mut c_void, lpProcName: *const c_char) -> *const c_void;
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
type CuCtxSetCurrentFn = unsafe extern "system" fn( usize) -> c_int;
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
    cu_ctx_set_current:            CuCtxSetCurrentFn,
    cu_ctx_synchronize:            CuCtxSynchronizeFn,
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

#[cfg( windows)]
unsafe fn	LoadProc< T: Copy>( module: *mut c_void, name: &CStr) -> Result< T, SwarmError>
{
    let  	sym = unsafe { GetProcAddress( module, name.as_ptr()) };
    if sym.is_null()
    {
        return Err( SwarmError::DeviceUnavailable( format!(
            "Missing CUDA symbol '{}'",
            name.to_string_lossy()
        )));
    }
    return Ok( unsafe { std::mem::transmute_copy( &sym) });
}

#[cfg( windows)]
unsafe fn	LoadDll( path: &str) -> *mut c_void
{
    let  	mut wide: Vec< u16> = path.encode_utf16().collect();
    wide.push( 0);
    return unsafe { LoadLibraryW( wide.as_ptr()) };
}

#[cfg( windows)]
fn	LoadCudaDriver() -> Result< CudaDriverApi, SwarmError>
{
    let  	module = unsafe { LoadDll( "nvcuda.dll") };
    if module.is_null()
    {
        return Err( SwarmError::DeviceUnavailable( "NVIDIA CUDA driver (nvcuda.dll) not found"));
    }

    let  	api = unsafe {
        let  	releaseSym = GetProcAddress( module, c"cuDevicePrimaryCtxRelease_v2".as_ptr());
        let  	cu_device_primary_ctx_release: CuDevicePrimaryCtxReleaseFn = if !releaseSym.is_null()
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
            cu_ctx_set_current:            LoadProc( module, c"cuCtxSetCurrent")?,
            cu_ctx_synchronize:            LoadProc( module, c"cuCtxSynchronize")?,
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

    let  	initRes = unsafe { ( api.cu_init)( 0) };
    if initRes != K_CUDA_SUCCESS
    {
        return Err( SwarmError::DeviceUnavailable( format!(
            "cuInit failed ({})",
            DriverErrorText( &api, initRes)
        )));
    }
    return Ok( api);
}

#[cfg( not( windows))]
fn	LoadCudaDriver() -> Result< CudaDriverApi, SwarmError>
{
    return Err( SwarmError::DeviceUnavailable(
        "CudaOxide driver loader is currently implemented for Windows",
    ));
}

#[cfg( windows)]
fn	LoadNvrtc() -> Result< NvrtcApi, SwarmError>
{
    let  	candidates = [
        "nvrtc64_130_0.dll",
        "nvrtc64_120_0.dll",
    ];
    let  	mut module: *mut c_void = std::ptr::null_mut();
    USeg::FromLen( candidates.len() as u32).Span( |idx| {
        let  	dll = candidates[idx as usize];
        let  	loaded = unsafe { LoadDll( dll) };
        if !loaded.is_null()
        {
            module = loaded;
            return false;
        }
        if let Ok( cudaPath) = std::env::var( "CUDA_PATH")
        {
            let  	full = format!( "{}\\bin\\{}", cudaPath, dll);
            let  	loaded = unsafe { LoadDll( &full) };
            if !loaded.is_null()
            {
                module = loaded;
                return false;
            }
        }
        let  	fallback = format!( "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v13.3\\bin\\{}", dll);
        let  	loaded = unsafe { LoadDll( &fallback) };
        if !loaded.is_null()
        {
            module = loaded;
            return false;
        }
        return true;
    });

    if module.is_null()
    {
        return Err( SwarmError::CompilationError(
            "NVRTC runtime compiler DLL (nvrtc64_130_0.dll / nvrtc64_120_0.dll) not found",
        ));
    }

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

#[cfg( not( windows))]
fn	LoadNvrtc() -> Result< NvrtcApi, SwarmError>
{
    return Err( SwarmError::CompilationError(
        "NVRTC loader is currently implemented for Windows",
    ));
}

fn	Driver() -> Result< &'static CudaDriverApi, SwarmError>
{
    return CUDA_DRIVER.get_or_init( LoadCudaDriver).as_ref().map_err( Clone::clone);
}

fn	Nvrtc() -> Result< &'static NvrtcApi, SwarmError>
{
    return NVRTC_API.get_or_init( LoadNvrtc).as_ref().map_err( Clone::clone);
}

fn	DriverErrorText( api: &CudaDriverApi, code: c_int) -> String
{
    let  	mut ptr: *const c_char = std::ptr::null();
    let  	res = unsafe { ( api.cu_get_error_string)( code, &mut ptr) };
    if res == K_CUDA_SUCCESS && !ptr.is_null()
    {
        return unsafe { CStr::from_ptr( ptr) }.to_string_lossy().into_owned();
    }
    return format!( "CUDA error {}", code);
}

fn	CheckCuda( api: &CudaDriverApi, code: c_int, context: &str) -> Result< (), SwarmError>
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
    pub fn	DevicePtr( &self) -> u64
    {
        return self._Ptr;
    }

    #[inline]
    pub fn	Size( &self) -> usize
    {
        return self._Size;
    }

    #[inline]
    pub fn	Usage( &self) -> BufferUsage
    {
        return self._Usage;
    }
}

impl Drop for CudaBuffer
{
    fn	drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            unsafe {
                let _ = ( api.cu_ctx_set_current)( self._Ctx);
                if self._Ptr != 0
                {
                    let _ = ( api.cu_mem_free)( self._Ptr);
                    self._Ptr = 0;
                }
                let _ = ( api.cu_device_primary_ctx_release)( self._Device);
            }
        }
    }
}

impl ISwarmBufferRef for CudaBuffer
{
    fn	BufferId( &self) -> usize
    {
        return self._Ptr as usize;
    }

    fn	ByteSize( &self) -> usize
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
    pub fn	Label( &self) -> &str
    {
        return &self._Label;
    }

    #[inline]
    pub fn	EntryPoint( &self) -> &str
    {
        return &self._EntryPoint;
    }

    #[inline]
    pub fn	Op( &self) -> Option< StandardOp>
    {
        return self._Op;
    }
}

impl Drop for CudaKernel
{
    fn	drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            unsafe {
                let _ = ( api.cu_ctx_set_current)( self._Ctx);
                if self._Module != 0
                {
                    let _ = ( api.cu_module_unload)( self._Module);
                    self._Module = 0;
                }
                let _ = ( api.cu_device_primary_ctx_release)( self._Device);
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
    fn	drop( &mut self)
    {
        if let Ok( api) = Driver()
        {
            unsafe {
                let _ = ( api.cu_device_primary_ctx_release)( self._Device);
            }
        }
    }
}

impl CudaOxideEngine
{
    pub fn	TryNew() -> Option< Self>
    {
        return Self::WithDevice( 0).ok();
    }

    pub fn	New() -> Result< Self, SwarmError>
    {
        return Self::WithDevice( 0);
    }

    pub fn	WithDevice( ordinal: i32) -> Result< Self, SwarmError>
    {
        let  	api = Driver()?;
        let  	mut count: c_int = 0;
        let  	res = unsafe { ( api.cu_device_get_count)( &mut count) };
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

        let  	mut dev: c_int = 0;
        let  	res = unsafe { ( api.cu_device_get)( &mut dev, ordinal) };
        if res != K_CUDA_SUCCESS
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuDeviceGet failed ({})",
                DriverErrorText( api, res)
            )));
        }

        let  	mut nameBuf = [0i8; 256];
        let  	nameRes = unsafe { ( api.cu_device_get_name)( nameBuf.as_mut_ptr(), 256, dev) };
        let  	deviceName = if nameRes == K_CUDA_SUCCESS
        {
            unsafe { CStr::from_ptr( nameBuf.as_ptr()) }
                .to_string_lossy()
                .trim()
                .to_string()
        }
        else
        {
            format!( "CUDA Device {}", ordinal)
        };

        let  	mut major: c_int = 7;
        let  	mut minor: c_int = 5;
        unsafe {
            let _ = ( api.cu_device_get_attribute)( &mut major, K_CU_DEVICE_ATTR_COMPUTE_MAJOR, dev);
            let _ = ( api.cu_device_get_attribute)( &mut minor, K_CU_DEVICE_ATTR_COMPUTE_MINOR, dev);
        }

        let  	mut ctx: usize = 0;
        let  	ctxRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut ctx, dev) };
        if ctxRes != K_CUDA_SUCCESS
        {
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuDevicePrimaryCtxRetain failed ({})",
                DriverErrorText( api, ctxRes)
            )));
        }
        let  	curRes = unsafe { ( api.cu_ctx_set_current)( ctx) };
        if curRes != K_CUDA_SUCCESS
        {
            unsafe {
                let _ = ( api.cu_device_primary_ctx_release)( dev);
            }
            return Err( SwarmError::DeviceUnavailable( format!(
                "cuCtxSetCurrent failed ({})",
                DriverErrorText( api, curRes)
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
    pub fn	DeviceName( &self) -> &str
    {
        return &self._DeviceName;
    }

    #[inline]
    pub fn	ComputeCapability( &self) -> ( i32, i32)
    {
        return ( self._ComputeMajor, self._ComputeMinor);
    }

    fn	BindContext( &self) -> Result< &'static CudaDriverApi, SwarmError>
    {
        let  	api = Driver()?;
        let  	res = unsafe { ( api.cu_ctx_set_current)( self._Ctx) };
        CheckCuda( api, res, "cuCtxSetCurrent")?;
        return Ok( api);
    }

    pub fn	WriteBuffer( &self, target: &CudaBuffer, data: Arr< '_, u8>) -> Result< (), SwarmError>
    {
        let  	byteLen = data.Len() as usize;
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
        let  	api = self.BindContext()?;
        let  	slice: &[u8] = data.into();
        let  	res = unsafe {
            ( api.cu_memcpy_htod)( target._Ptr, slice.as_ptr() as *const c_void, byteLen)
        };
        return CheckCuda( api, res, "cuMemcpyHtoD_v2");
    }

    pub fn	ReadbackBuffer( &self, source: &CudaBuffer, byteCount: usize) -> Result< Buff< u8>, SwarmError>
    {
        if byteCount > source.Size()
        {
            return Err( SwarmError::BufferError( format!(
                "CudaOxide ReadbackBuffer overflow: requested {} bytes from buffer of size {}",
                byteCount,
                source.Size()
            )));
        }
        let  	countU32 = u32::try_from( byteCount)
            .map_err( |_| SwarmError::BufferError( "Readback size exceeds u32 capacity"))?;
        let  	mut out = Buff::FromDispenser( countU32, |_| 0u8);
        if byteCount == 0
        {
            return Ok( out);
        }
        let  	api = self.BindContext()?;
        let  	slice: &mut [u8] = out.MutArr().into();
        let  	res = unsafe {
            ( api.cu_memcpy_dtoh)( slice.as_mut_ptr() as *mut c_void, source._Ptr, byteCount)
        };
        CheckCuda( api, res, "cuMemcpyDtoH_v2")?;
        return Ok( out);
    }

    pub fn	ReadbackU32( &self, source: &CudaBuffer, count: usize) -> Result< Buff< u32>, SwarmError>
    {
        let  	byteSize = count
            .checked_mul( 4)
            .ok_or_else( || SwarmError::BufferError( "ReadbackU32 byte size overflow"))?;
        let  	bytes = self.ReadbackBuffer( source, byteSize)?;
        let  	countU32 = count as u32;
        return Ok( Buff::FromDispenser( countU32, |idx| {
            let  	off = idx * 4;
            u32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        }));
    }

    pub fn	ReadbackF32( &self, source: &CudaBuffer, count: usize) -> Result< Buff< f32>, SwarmError>
    {
        let  	byteSize = count
            .checked_mul( 4)
            .ok_or_else( || SwarmError::BufferError( "ReadbackF32 byte size overflow"))?;
        let  	bytes = self.ReadbackBuffer( source, byteSize)?;
        let  	countU32 = count as u32;
        return Ok( Buff::FromDispenser( countU32, |idx| {
            let  	off = idx * 4;
            f32::from_ne_bytes( [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
        }));
    }

    /// Compile CUDA C++ source at runtime via NVRTC and load the resulting PTX module.
    pub fn	CompileCuda(
        &self, label: &str, entryPoint: &str, cudaSource: &str,
    ) -> Result< CudaKernel, SwarmError>
    {
        let  	nvrtc = Nvrtc()?;
        let  	srcC = CString::new( cudaSource)
            .map_err( |_| SwarmError::CompilationError( "CUDA source contains interior NUL byte"))?;
        let  	nameC = CString::new( format!( "{}.cu", label))
            .map_err( |_| SwarmError::CompilationError( "Kernel label contains interior NUL byte"))?;

        let  	mut prog: usize = 0;
        let  	createRes = unsafe {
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

        let  	archOpt = CString::new( format!(
            "--gpu-architecture=compute_{}{}",
            self._ComputeMajor, self._ComputeMinor
        ))
        .unwrap();
        let  	opts = [archOpt.as_ptr()];
        let  	compileRes = unsafe { ( nvrtc.compile_program)( prog, 1, opts.as_ptr()) };
        if compileRes != 0
        {
            let  	mut logSize: usize = 0;
            let  	_ = unsafe { ( nvrtc.get_program_log_size)( prog, &mut logSize) };
            let  	logCap = u32::try_from( logSize.max( 1)).unwrap_or( 4096);
            let  	mut logBuf = Buff::FromDispenser( logCap, |_| 0u8);
            if logSize > 1
            {
                let  	slice: &mut [u8] = logBuf.MutArr().into();
                let  	_ = unsafe {
                    ( nvrtc.get_program_log)( prog, slice.as_mut_ptr() as *mut c_char)
                };
            }
            let  	_ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
            let  	logSlice: &[u8] = logBuf.Arr().into();
            let  	logText = String::from_utf8_lossy( logSlice)
                .trim_end_matches( '\0')
                .to_string();
            return Err( SwarmError::CompilationError( format!(
                "NVRTC compilation failed ({}): {}",
                compileRes, logText
            )));
        }

        let  	mut ptxSize: usize = 0;
        let  	sizeRes = unsafe { ( nvrtc.get_ptx_size)( prog, &mut ptxSize) };
        if sizeRes != 0 || ptxSize == 0
        {
            let  	_ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
            return Err( SwarmError::CompilationError( "nvrtcGetPTXSize failed"));
        }
        let  	ptxCap = u32::try_from( ptxSize)
            .map_err( |_| SwarmError::CompilationError( "NVRTC PTX exceeds u32 capacity"))?;
        let  	mut ptxBuf = Buff::FromDispenser( ptxCap, |_| 0u8);
        let  	getRes = unsafe {
            let  	slice: &mut [u8] = ptxBuf.MutArr().into();
            ( nvrtc.get_ptx)( prog, slice.as_mut_ptr() as *mut c_char)
        };
        let  	_ = unsafe { ( nvrtc.destroy_program)( &mut prog) };
        if getRes != 0
        {
            return Err( SwarmError::CompilationError( "nvrtcGetPTX failed"));
        }
        let  	ptxSlice: &[u8] = ptxBuf.Arr().into();
        let  	ptxStr = String::from_utf8_lossy( ptxSlice)
            .trim_end_matches( '\0')
            .to_string();
        return self.CompileKernel( label, entryPoint, &KernelSource::Ptx( ptxStr));
    }

    pub fn	LaunchRaw(
        &self,
        kernel: &CudaKernel,
        gridDim: ( u32, u32, u32),
        blockDim: ( u32, u32, u32),
        kernelParams: &mut [*mut c_void],
    ) -> Result< (), SwarmError>
    {
        if gridDim.0 == 0 || gridDim.1 == 0 || gridDim.2 == 0
            || blockDim.0 == 0 || blockDim.1 == 0 || blockDim.2 == 0
        {
            return Err( SwarmError::ExecutionError(
                "CUDA launch grid and block dimensions must be non-zero",
            ));
        }
        let  	api = self.BindContext()?;
        let  	res = unsafe {
            ( api.cu_launch_kernel)(
                kernel._Function,
                gridDim.0,
                gridDim.1,
                gridDim.2,
                blockDim.0,
                blockDim.1,
                blockDim.2,
                0,
                0,
                kernelParams.as_mut_ptr(),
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

    fn	Backend( &self) -> BackendKind
    {
        return BackendKind::CudaOxide;
    }

    fn	EntryPoint( &self, op: StandardOp) -> &'static str
    {
        return crate::swarm::ops::StandardOpEntryPoint( op, BackendKind::CudaOxide);
    }

    fn	Source( &self, op: StandardOp) -> Result< KernelSource, SwarmError>
    {
        return Ok( KernelSource::Ptx( StandardOpPtx( op)));
    }

    fn	CreateBuffer(
        &self, _label: &str, size: usize, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let  	api = self.BindContext()?;
        let  	allocSize = size.max( 4);
        let  	mut ptr: u64 = 0;
        let  	res = unsafe { ( api.cu_mem_alloc)( &mut ptr, allocSize) };
        CheckCuda( api, res, "cuMemAlloc_v2")?;
        let  	mut retainedCtx: usize = 0;
        let  	retainRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut retainedCtx, self._Device) };
        if retainRes != K_CUDA_SUCCESS
        {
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

    fn	CreateBufferInit(
        &self, label: &str, data: Arr< '_, u8>, usage: BufferUsage,
    ) -> Result< Self::Buffer, SwarmError>
    {
        let  	buf = <Self as IComputeBackend>::CreateBuffer( self, label, data.Len() as usize, usage)?;
        self.WriteBuffer( &buf, data)?;
        return Ok( buf);
    }

    fn	CompileKernel(
        &self, label: &str, entry_point: &str, source: &KernelSource,
    ) -> Result< Self::Kernel, SwarmError>
    {
        if source.Kind() != KernelSourceKind::Ptx
        {
            return Err( SwarmError::CompilationError(
                "CudaOxide CompileKernel requires KernelSourceKind::Ptx",
            ));
        }

        let  	op = match label
        {
            "Double" | "double_kernel" => Some( StandardOp::Double),
            "VectorAdd" | "vecadd_kernel" => Some( StandardOp::VectorAdd),
            "Collatz" | "collatz_kernel" => Some( StandardOp::Collatz),
            "PointCloud" | "pointcloud_kernel" => Some( StandardOp::PointCloud),
            "CameraTransform" | "camera_transform_kernel" => Some( StandardOp::CameraTransform),
            _ => match entry_point
            {
                "double_kernel" => Some( StandardOp::Double),
                "vecadd_kernel" => Some( StandardOp::VectorAdd),
                "collatz_kernel" => Some( StandardOp::Collatz),
                "pointcloud_kernel" => Some( StandardOp::PointCloud),
                "camera_transform_kernel" => Some( StandardOp::CameraTransform),
                _ => None,
            },
        };

        let  	ptxC = CString::new( source.Code())
            .map_err( |_| SwarmError::CompilationError( "PTX source contains interior NUL byte"))?;
        let  	entryC = CString::new( entry_point)
            .map_err( |_| SwarmError::CompilationError( "Entry point contains interior NUL byte"))?;

        let  	api = self.BindContext()?;
        let  	mut errorLog = [0u8; 4096];
        let  	logLen = errorLog.len();
        let  	mut jitOpts = [
            K_CU_JIT_ERROR_LOG_BUFFER,
            K_CU_JIT_ERROR_LOG_BUFFER_SIZE_BYTES,
        ];
        let  	mut jitVals = [
            errorLog.as_mut_ptr() as *mut c_void,
            logLen as *mut c_void,
        ];

        let  	mut module: usize = 0;
        let  	loadRes = unsafe {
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
            let  	logText = CStr::from_bytes_until_nul( &errorLog)
                .map( |s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Err( SwarmError::CompilationError( format!(
                "cuModuleLoadDataEx failed ({}): {}",
                DriverErrorText( api, loadRes),
                logText.trim()
            )));
        }

        let  	mut func: usize = 0;
        let  	funcRes = unsafe {
            ( api.cu_module_get_function)( &mut func, module, entryC.as_ptr())
        };
        if funcRes != K_CUDA_SUCCESS
        {
            unsafe {
                let _ = ( api.cu_module_unload)( module);
            }
            return Err( SwarmError::CompilationError( format!(
                "cuModuleGetFunction '{}' failed ({})",
                entry_point,
                DriverErrorText( api, funcRes)
            )));
        }

        let  	mut retainedCtx: usize = 0;
        let  	retainRes = unsafe { ( api.cu_device_primary_ctx_retain)( &mut retainedCtx, self._Device) };
        if retainRes != K_CUDA_SUCCESS
        {
            unsafe {
                let _ = ( api.cu_module_unload)( module);
            }
            return Err( SwarmError::ExecutionError( format!(
                "cuDevicePrimaryCtxRetain failed ({})",
                DriverErrorText( api, retainRes)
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

    fn	Dispatch(
        &self, kernel: &Self::Kernel, buffers: Arr< '_, &Self::Buffer>, dim: WorkgroupDim,
    ) -> Result< (), SwarmError>
    {
        if let Some( op) = kernel._Op
        {
            let  	desc = StandardOpDescriptor::ForOp( op);
            let  	review = desc.ValidateAndPlan( buffers, dim, BackendKind::CudaOxide)?;
            let  	mut activeItems = review.ActiveItems();
            let  	mut ptrs = Stash::WithCapacity( buffers.Len());
            buffers.USeg().Traverse( |idx| {
                ptrs.Push( buffers[idx]._Ptr);
            });
            let  	mut ptrBuff = ptrs.IntoBuff();
            let  	mut params = Stash::WithCapacity( buffers.Len() + 1);
            ptrBuff.USeg().Traverse( |idx| {
                let  	ptrRef = &mut ptrBuff[idx] as *mut u64 as *mut c_void;
                params.Push( ptrRef);
            });
            params.Push( &mut activeItems as *mut u32 as *mut c_void);
            let  	mut paramBuff = params.IntoBuff();
            let  	paramSlice: &mut [*mut c_void] = paramBuff.MutArr().into();
            return self.LaunchRaw(
                kernel,
                ( dim.X(), dim.Y(), dim.Z()),
                ( desc.workgroup_width, 1, 1),
                paramSlice,
            );
        }

        let  	mut ptrs = Stash::WithCapacity( buffers.Len());
        buffers.USeg().Traverse( |idx| {
            ptrs.Push( buffers[idx]._Ptr);
        });
        let  	mut ptrBuff = ptrs.IntoBuff();
        let  	mut params = Stash::WithCapacity( buffers.Len());
        ptrBuff.USeg().Traverse( |idx| {
            params.Push( &mut ptrBuff[idx] as *mut u64 as *mut c_void);
        });
        let  	mut paramBuff = params.IntoBuff();
        let  	paramSlice: &mut [*mut c_void] = paramBuff.MutArr().into();
        return self.LaunchRaw(
            kernel,
            ( dim.X(), dim.Y(), dim.Z()),
            ( 64, 1, 1),
            paramSlice,
        );
    }

    fn	Synchronize( &self) -> Result< (), SwarmError>
    {
        let  	api = self.BindContext()?;
        let  	res = unsafe { ( api.cu_ctx_synchronize)() };
        return CheckCuda( api, res, "cuCtxSynchronize");
    }
}

//-------------------------------------------------------------------------------------------------
