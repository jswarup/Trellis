// traits.rs -------------------------------------------------------------------------------------------------------
pub use crate::flock::CpuKernelFn;
use crate::silo::{ Arr, Buff, MutArr };
use crate::stalks::work::{ SpinMutex, SpinMutexGuard };
use crate::symph::StandardOp;
use std::fmt;
use std::ops::{ BitOr, BitOrAssign };

// Compute buffers, kernel sources, backend labels, usage flags, and dispatch dimensions.

//-------------------------------------------------------------------------------------------------
// Target hardware / runtime backend kind.
// Modeled directly from Trellis swarm/traits.h.
#[derive( Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendKind {
    #[default]
    Cpu,
    RustGpu,
    CudaOxide,
}
impl BackendKind
{
    pub const fn    Str( &self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::RustGpu => "Rust-GPU (WebGPU/SPIR-V)",
            Self::CudaOxide => "Cuda-Oxide (CUDA/PTX)",
        }
    }
}
impl fmt::Display for BackendKind {
    // Format the backend's display name
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        write!( f, "{}", self.Str())
    }
}

//-------------------------------------------------------------------------------------------------
/// Value carrying composable flags describing storage, uniform, access, and copy usage of compute buffers.
#[derive( Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BufferUsage
{
    _Bits: u32,
}
impl BufferUsage
{
    pub const fn    Bits( &self) -> u32
    {
        return self._Bits;
    }
    pub const STORAGE: Self = Self { _Bits: 1 << 0 };
    pub const UNIFORM: Self = Self { _Bits: 1 << 1 };
    pub const READ_ONLY: Self = Self { _Bits: 1 << 2 };
    pub const READ_WRITE: Self = Self { _Bits: 1 << 3 };
    pub const COPY_SRC: Self = Self { _Bits: 1 << 4 };
    pub const COPY_DST: Self = Self { _Bits: 1 << 5 };

    // Construct storage-buffer usage flags
    pub const fn    Storage() -> Self
    {
        Self::STORAGE
    }

    // Construct uniform-buffer usage flags
    pub const fn    Uniform() -> Self
    {
        Self::UNIFORM
    }

    // Read only
    pub const fn    ReadOnly() -> Self
    {
        Self::READ_ONLY
    }

    // Read write
    pub const fn    ReadWrite() -> Self
    {
        Self::READ_WRITE
    }

    // Copy src
    pub const fn    CopySrc() -> Self
    {
        Self::COPY_SRC
    }

    // Copy dst
    pub const fn    CopyDst() -> Self
    {
        Self::COPY_DST
    }
    pub const fn    Contains( &self, other: Self) -> bool
    {
        ( self._Bits & other._Bits) == other._Bits
    }
}
impl BitOr for BufferUsage {
    type Output = Self;

    // Combine flag bits
    fn  bitor( self, rhs: Self) -> Self
    {
        Self {
            _Bits: self._Bits | rhs._Bits,
        }
    }
}
impl BitOrAssign for BufferUsage {
    // Merge flags into the current value
    fn  bitor_assign( &mut self, rhs: Self)
    {
        self._Bits |= rhs._Bits;
    }
}

//-------------------------------------------------------------------------------------------------
/// Value carrying the X, Y, and Z workgroup counts for a three-dimensional compute dispatch.
#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkgroupDim
{
    _X: u32,
    _Y: u32,
    _Z: u32,
}
impl Default for WorkgroupDim {
    // Construct the default WorkgroupDim
    fn  default() -> Self
    {
        Self {
            _X: 1,
            _Y: 1,
            _Z: 1,
        }
    }
}
impl WorkgroupDim
{
    pub const fn    X( &self) -> u32
    {
        return self._X;
    }
    pub const fn    Y( &self) -> u32
    {
        return self._Y;
    }
    pub const fn    Z( &self) -> u32
    {
        return self._Z;
    }

    // Construct WorkgroupDim
    pub const fn    New( x: u32, y: u32, z: u32) -> Self
    {
        Self {
            _X: x,
            _Y: y,
            _Z: z,
        }
    }

    // Construct one-dimensional workgroup dimensions
    pub const fn    Linear( x: u32) -> Self
    {
        Self {
            _X: x,
            _Y: 1,
            _Z: 1,
        }
    }
    pub const fn    Total( &self) -> u64
    {
        ( self._X as u64) * ( self._Y as u64) * ( self._Z as u64)
    }
}

//-------------------------------------------------------------------------------------------------
//-------------------------------------------------------------------------------------------------
// Unified compute kernel source representation.
#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub enum KernelSourceKind {
    Wgsl,
    SpirV,
    Ptx,
    CpuClosure,
}
// Keep each source's discriminator and owned payload together. Only CPU sources
// carry a closure and optional standard operation.
#[derive( Clone)]
enum KernelPayload
{
    Wgsl( String),
    SpirV( Buff< u8>),
    Ptx( String),
    Cpu( CpuKernelFn, Option< StandardOp>),
}

/// Owns a kernel's source representation and optional standard-operation metadata.
#[derive( Clone)]
pub struct KernelSource
{
    _Payload:   KernelPayload,
}

impl KernelSource
{
    pub fn    Kind( &self) -> KernelSourceKind
    {
        return match &self._Payload
        {
            KernelPayload::Wgsl( _) => KernelSourceKind::Wgsl,
            KernelPayload::SpirV( _) => KernelSourceKind::SpirV,
            KernelPayload::Ptx( _) => KernelSourceKind::Ptx,
            KernelPayload::Cpu( ..) => KernelSourceKind::CpuClosure,
        };
    }

    pub fn    Code( &self) -> &str
    {
        return match &self._Payload
        {
            KernelPayload::Wgsl( code) | KernelPayload::Ptx( code) => code,
            _ => "",
        };
    }

    pub fn    ByteCode( &self) -> Arr< '_, u8>
    {
        return match &self._Payload
        {
            KernelPayload::SpirV( bytes) => bytes.Arr(),
            _ => Arr::Empty(),
        };
    }

    pub fn    Closure( &self) -> Option< &CpuKernelFn>
    {
        return match &self._Payload
        {
            KernelPayload::Cpu( closure, _) => Some( closure),
            _ => None,
        };
    }

    // Construct a WGSL kernel source
    pub fn    Wgsl( code: impl Into< String>) -> Self
    {
        return Self { _Payload: KernelPayload::Wgsl( code.into()) };
    }

    // Spir v
    pub fn    SpirV( bytes: Arr< '_, u8>) -> Self
    {
        return Self {
            _Payload: KernelPayload::SpirV( Buff::FromDispenser( bytes.Len(), |index| bytes[index])),
        };
    }

    // Construct a PTX kernel source
    pub fn    Ptx( code: impl Into< String>) -> Self
    {
        return Self { _Payload: KernelPayload::Ptx( code.into()) };
    }

    // Construct a CPU token work slot
    pub fn    Cpu( closure: CpuKernelFn) -> Self
    {
        return Self { _Payload: KernelPayload::Cpu( closure, None) };
    }

    // CPU standard
    pub fn    CpuStandard( op: StandardOp, closure: CpuKernelFn) -> Self
    {
        return Self { _Payload: KernelPayload::Cpu( closure, Some( op)) };
    }

    pub fn    StandardOp( &self) -> Option< StandardOp>
    {
        return match &self._Payload
        {
            KernelPayload::Cpu( _, op) => *op,
            _ => None,
        };
    }
}

//-------------------------------------------------------------------------------------------------
// Error types occurring during compute operations.
#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwarmErrorKind {
    None,
    DeviceUnavailable,
    CompilationError,
    BufferError,
    ExecutionError,
    UnsupportedBackend,
    InvalidKernelSource,
}

/// Compute error value describing backend, kernel, buffer, or execution failure.
#[derive( Debug, Clone, PartialEq, Eq)]
pub struct SwarmError
{
    _Kind: SwarmErrorKind,
    _Message: String,
}
impl SwarmError
{
    pub fn  Kind( &self) -> SwarmErrorKind
    {
        return self._Kind;
    }
    pub fn  Message( &self) -> &str
    {
        return &self._Message;
    }

    // Construct a successful compute status
    pub const fn    Ok() -> Self
    {
        Self {
            _Kind: SwarmErrorKind::None,
            _Message: String::new(),
        }
    }

    // Device unavailable
    pub fn  DeviceUnavailable( msg: impl Into< String>) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::DeviceUnavailable,
            _Message: msg.into(),
        }
    }

    // Compilation error
    pub fn  CompilationError( msg: impl Into< String>) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::CompilationError,
            _Message: msg.into(),
        }
    }

    // Buffer error
    pub fn  BufferError( msg: impl Into< String>) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::BufferError,
            _Message: msg.into(),
        }
    }

    // Execution error
    pub fn  ExecutionError( msg: impl Into< String>) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::ExecutionError,
            _Message: msg.into(),
        }
    }

    // Unsupported backend
    pub fn  UnsupportedBackend( backend: BackendKind) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::UnsupportedBackend,
            _Message: format!( "Unsupported compute backend: {}", backend),
        }
    }

    // Invalid kernel source
    pub fn  InvalidKernelSource( msg: impl Into< String>) -> Self
    {
        Self {
            _Kind: SwarmErrorKind::InvalidKernelSource,
            _Message: msg.into(),
        }
    }
    pub fn  IsOk( &self) -> bool
    {
        self._Kind == SwarmErrorKind::None
    }
    pub fn  IsError( &self) -> bool
    {
        self._Kind != SwarmErrorKind::None
    }
}
impl fmt::Display for SwarmError {
    // Format the compute error kind and diagnostic message
    fn  fmt( &self, f: &mut fmt::Formatter< '_>) -> fmt::Result {
        write!( f, "{:?}: {}", self._Kind, self._Message)
    }
}
impl std::error::Error for SwarmError {}

//-------------------------------------------------------------------------------------------------
/// Owns synchronized contiguous bytes, a label, usage flags, and a backend identifier for host compute.
pub struct ComputeBuffer
{
    _Label: String,
    _Data: SpinMutex< Buff< u8>>,
    _Usage: BufferUsage,
    _Backend: BackendKind,
}
impl ComputeBuffer
{
    // Construct ComputeBuffer
    pub fn  New( label: &str, size: usize, usage: BufferUsage, backend: BackendKind) -> Self
    {
        let size    = u32::try_from( size).expect( "Compute buffer size exceeds u32 capacity");
        let buff    = Buff::FromDispenser( size, |_| 0u8);
        Self {
            _Label: label.to_string(),
            _Data: SpinMutex::New( buff),
            _Usage: usage,
            _Backend: backend,
        }
    }

    // Construct with data
    pub fn  WithData( label: &str, data: Arr< '_, u8>, usage: BufferUsage, backend: BackendKind) -> Self
    {
        let     buff = Buff::FromDispenser( data.Len(), |i| data[i]);
        Self {
            _Label: label.to_string(),
            _Data: SpinMutex::New( buff),
            _Usage: usage,
            _Backend: backend,
        }
    }
    pub fn  Size( &self) -> usize
    {
        self._Data.Lock().Cap() as usize
    }
    pub fn  Label( &self) -> &str
    {
        &self._Label
    }
    pub fn  Usage( &self) -> BufferUsage
    {
        self._Usage
    }
    pub fn  Backend( &self) -> BackendKind
    {
        self._Backend
    }

    // Write to the output destination
    pub fn  Write( &self, data: Arr< '_, u8>) -> Result< (), SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        let     mut buff = self._Data.Lock();
        if data.Len() > buff.Cap() {
            *buff = Buff::FromDispenser( data.Len(), |i| data[i]);
        } else {
            data.USeg().Traverse( |i| buff[i] = data[i]);
        }
        Ok( ())
    }

    // Read from the input source
    pub fn  Read( &self) -> Buff< u8>
    {
        if self._Backend != BackendKind::Cpu {
            return Buff::New();
        }
        let     buff = self._Data.Lock();
        Buff::FromDispenser( buff.Cap(), |i| buff[i])
    }

    // Write the supplied bytes at the requested offset
    pub fn  WriteAt( &self, offset: u32, data: Arr< '_, u8>) -> Result< (), SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        let     mut buff = self._Data.Lock();
        let     cap = buff.Cap();
        if offset <= cap && data.Len() <= cap - offset {
            data.USeg().Traverse( |i| buff[offset + i] = data[i]);
            Ok( ())
        } else {
            Err( SwarmError::BufferError( "WriteAt: offset out of bounds"))
        }
    }

    // Read the requested data at the supplied offset
    pub fn  ReadAt( &self, offset: u32, mut dest: MutArr< '_, u8>) -> Result< (), SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        let     buff = self._Data.Lock();
        let     cap = buff.Cap();
        if offset <= cap && dest.Len() <= cap - offset {
            dest.USeg().Traverse( |i| dest[i] = buff[offset + i]);
            Ok( ())
        } else {
            Err( SwarmError::BufferError( "ReadAt: offset out of bounds"))
        }
    }

    // Fill the destination elements
    pub fn  Fill( &self, pattern: u8) -> Result< (), SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        let     mut buff = self._Data.Lock();
        let     slice: &mut [u8] = buff.MutArr().into();
        slice.fill( pattern);
        Ok( ())
    }

    // Verify the encoded file integrity
    pub fn  Verify( &self, pattern: u8) -> bool
    {
        if self._Backend != BackendKind::Cpu {
            return false;
        }
        let     buff = self._Data.Lock();
        let     slice: &[u8] = buff.Arr().into();
        !slice.is_empty() && slice.iter().all( |&b| b == pattern)
    }

    // Construct with mutable
    pub(crate) fn   WithMut< R>( &self, action: impl FnOnce( MutArr< '_, u8>) -> R) -> Result< R, SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        let     mut buff = self._Data.Lock();
        Ok( action( buff.MutArr()))
    }

    // Construct with input output
    pub(crate) fn   WithInputOutput< R>(
        &self, output: &ComputeBuffer, action: impl FnOnce( Arr< '_, u8>, MutArr< '_, u8>) -> R,
    ) -> Result< R, SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        if output._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( output._Backend));
        }
        if std::ptr::eq( self, output) {
            return Err( SwarmError::BufferError( "Input and output buffers must be distinct"));
        }
        let     input_addr = self as *const Self as usize;
        let     output_addr = output as *const Self as usize;
        if input_addr < output_addr {
            let     input_lock = self._Data.Lock();
            let     mut output_lock = output._Data.Lock();
            Ok( action( input_lock.Arr(), output_lock.MutArr()))
        } else {
            let     mut output_lock = output._Data.Lock();
            let     input_lock = self._Data.Lock();
            Ok( action( input_lock.Arr(), output_lock.MutArr()))
        }
    }

    // Construct with inputs output
    pub(crate) fn   WithInputsOutput< R>(
        &self, other_input: &ComputeBuffer, output: &ComputeBuffer,
        action: impl FnOnce( Arr< '_, u8>, Arr< '_, u8>, MutArr< '_, u8>) -> R,
    ) -> Result< R, SwarmError>
    {
        if self._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( self._Backend));
        }
        if other_input._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( other_input._Backend));
        }
        if output._Backend != BackendKind::Cpu {
            return Err( SwarmError::UnsupportedBackend( output._Backend));
        }
        let     buffers = [self, other_input, output];
        let     addresses = [
            self as *const Self as usize,
            other_input as *const Self as usize,
            output as *const Self as usize,
        ];
        if addresses[0] == addresses[1] || addresses[0] == addresses[2] || addresses[1] == addresses[2] {
            return Err( SwarmError::BufferError( "VectorAdd buffers must be distinct"));
        }
        let     mut order = [0usize, 1, 2];
        if addresses[order[0]] > addresses[order[1]] {
            order.swap( 0, 1);
        }
        if addresses[order[1]] > addresses[order[2]] {
            order.swap( 1, 2);
        }
        if addresses[order[0]] > addresses[order[1]] {
            order.swap( 0, 1);
        }
        let     mut locks: [Option< SpinMutexGuard< '_, Buff< u8>>>; 3] = std::array::from_fn( |_| None);
        locks[order[0]] = Some( buffers[order[0]]._Data.Lock());
        locks[order[1]] = Some( buffers[order[1]]._Data.Lock());
        locks[order[2]] = Some( buffers[order[2]]._Data.Lock());
        let     ( inputs, outputs) = locks.split_at_mut( 2);
        let     input_a = inputs[0].as_ref().unwrap().Arr();
        let     input_b = inputs[1].as_ref().unwrap().Arr();
        let     output_view = outputs[0].as_mut().unwrap().MutArr();
        Ok( action( input_a, input_b, output_view))
    }
}
pub type CpuBuffer = ComputeBuffer;
pub type IComputeBuffer = ComputeBuffer;

//-------------------------------------------------------------------------------------------------
/// Carries the backend and entry point along with an optional executable CPU closure and standard operation.
#[derive( Clone)]
pub struct ComputeKernel
{
    _Name: String,
    _EntryPoint: String,
    _Backend: BackendKind,
    _KernelFn: Option< CpuKernelFn>,
    _StandardOp: Option< StandardOp>,
}
impl ComputeKernel
{
    // Construct ComputeKernel
    pub fn  New(
        name: impl Into< String>, entry_point: impl Into< String>, backend: BackendKind,
        kernel_fn: Option< CpuKernelFn>,
    ) -> Self
    {
        Self {
            _Name: name.into(),
            _EntryPoint: entry_point.into(),
            _Backend: backend,
            _KernelFn: kernel_fn,
            _StandardOp: None,
        }
    }

    // Construct a standard compute kernel
    pub fn  Standard(
        name: impl Into< String>, op: StandardOp, entry_point: impl Into< String>, backend: BackendKind,
        kernel_fn: Option< CpuKernelFn>,
    ) -> Self
    {
        Self {
            _Name: name.into(),
            _EntryPoint: entry_point.into(),
            _Backend: backend,
            _KernelFn: kernel_fn,
            _StandardOp: Some( op),
        }
    }
    pub fn  Name( &self) -> &str
    {
        &self._Name
    }
    pub fn  EntryPoint( &self) -> &str
    {
        &self._EntryPoint
    }
    pub fn  Backend( &self) -> BackendKind
    {
        self._Backend
    }
    pub fn  KernelFn( &self) -> Option< &CpuKernelFn>
    {
        self._KernelFn.as_ref()
    }
    pub fn  StandardOp( &self) -> Option< StandardOp>
    {
        self._StandardOp
    }

    // Execute the prepared work
    pub fn  Execute< 'i, 'o>(
        &self, inputs: Arr< 'i, Arr<'i, u8>>, outputs: MutArr< 'o, MutArr<'o, u8>>,
        gid_x: u32, gid_y: u32, gid_z: u32,
    )
    {
        if let      Some( ref f) = self._KernelFn {
            f( inputs, outputs, gid_x, gid_y, gid_z);
        }
    }
}
pub type CpuKernel = ComputeKernel;
pub type IComputeKernel = ComputeKernel;

//-------------------------------------------------------------------------------------------------
