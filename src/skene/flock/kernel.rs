// kernel.rs ------------------------------------------------------------------------------------------------------
use crate::heist::ScopedExecutor;
use crate::silo::{Arr, IArrMut, MutArr};
use crate::symph::{ Collatz, HashToFloat, StandardOp, WangHash };
use std::sync::Arc;

// CPU kernels over borrowed inputs and writable output partitions joined by a scoped executor.

//-------------------------------------------------------------------------------------------------
/// Owns exclusive access to one contiguous output region and its global index base.
/// Ownership can move to a worker or split into non-overlapping regions.
pub struct CpuOutputPartition< 'a, T>
{
    _GlobalBase: u32,
    _Output: MutArr< 'a, T>,
}
impl< 'a, T> CpuOutputPartition< 'a, T>
{
    // Take ownership of a writable view and associate it with its global starting index
    pub fn  New( global_base: u32, output: MutArr< 'a, T>) -> Self
    {
        Self {
            _GlobalBase: global_base,
            _Output: output,
        }
    }
    #[inline]
    pub fn  GlobalBase( &self) -> u32
    {
        self._GlobalBase
    }
    #[inline]
    pub fn  Count( &self) -> u32
    {
        self._Output.Len()
    }

    // Consume the partition, splitting its writable region and preserving both global bases
    pub fn  SplitAt( self, count: u32) -> ( Self, Self)
    {
        let     ( left, right) = self._Output.SplitAt( count);
        let     right_base = self
            ._GlobalBase
            .checked_add( left.Len())
            .expect( "CPU output partition index overflow");
        (
            Self::New( self._GlobalBase, left),
            Self::New( right_base, right),
        )
    }
    /// Execute disjoint output partitions in a caller-owned Heist scope.
    /// Every worker joins before this returns, so `action` may borrow caller data.
    pub fn  ExecuteScoped< F>( self, executor: &ScopedExecutor, action: F)
    where
        T: Send,
        F: Fn( u32, CpuOutputPartition< 'a, T>) + Sync,
    {
        let base = self._GlobalBase;
        executor.ForEachMut(self._Output, |worker, start, output| {
            let global = base.checked_add(start).expect("CPU output partition index overflow");
            action(worker, Self::New(global, output));
        });
    }

    // Visit each writable element and supply its global index to the callback
    pub fn  ForEach( &mut self, mut action: impl FnMut( u32, &mut T))
    {
        let     base = self._GlobalBase;
        self._Output.USeg().Traverse( |local| {
            let     global = base.checked_add( local).expect( "CPU output partition index overflow");
            action( global, self._Output.GetMut( local).unwrap());
        });
    }
    /// Visit the output elements with global indices and join the workers before returning.
    pub fn  ForEachScoped( &mut self, executor: &ScopedExecutor, action: impl Fn( u32, &mut T) + Sync)
    where
        T: Send,
    {
        CpuOutputPartition::New( self._GlobalBase, self._Output.MutArr())
            .ExecuteScoped( executor, |_, mut partition| partition.ForEach( &action));
    }

    // Return ownership of the writable output view
    pub fn  IntoOutput( self) -> MutArr< 'a, T>
    {
        self._Output
    }
}

//-------------------------------------------------------------------------------------------------
// CPU SIMT kernel signature. The caller supplies immutable inputs and one or more output views.
pub type CpuKernelFn = Arc< dyn for< 'i, 'o> Fn(
    Arr< 'i, Arr<'i, u8>>, MutArr< 'o, MutArr<'o, u8>>, u32, u32, u32,
) + Send + Sync>;

//-------------------------------------------------------------------------------------------------
// Build the CPU closure for a standard compute operation
pub fn  StandardOpCpuKernelFn( op: StandardOp) -> CpuKernelFn
{
    match op {
        StandardOp::Double => Arc::new( |_inputs, outputs, gid_x, _gid_y, _gid_z| {
            if outputs.IsEmpty() {
                return;
            }
            let   output = outputs.Get( 0).unwrap();
            let   count = output.Len() / std::mem::size_of::< f32>() as u32;
            if gid_x < count {
                // SAFETY: `gid_x < count` ensures the element index is in-bounds of the sealed `MutArr`.
                unsafe {
                    output.WriteValue( gid_x, output.Arr().ReadValue::< f32>( gid_x) * 2.0);
                }
            }
        }),
        StandardOp::VectorAdd => Arc::new( |inputs, outputs, gid_x, _gid_y, _gid_z| {
            if inputs.Len() < 2 || outputs.IsEmpty() {
                return;
            }
            let   a = inputs.Get( 0).unwrap();
            let   b = inputs.Get( 1).unwrap();
            let   output = outputs.Get( 0).unwrap();
            let   count = ( output.Len() / 4).min( a.Len() / 4).min( b.Len() / 4);
            if gid_x < count {
                // SAFETY: `gid_x < count` bounds both inputs and output within their respective `Arr`/`MutArr` lengths.
                unsafe {
                    output.WriteValue( gid_x, a.ReadValue::< f32>( gid_x) + b.ReadValue::< f32>( gid_x));
                }
            }
        }),
        StandardOp::Collatz => Arc::new( |inputs, outputs, gid_x, _gid_y, _gid_z| {
            if inputs.IsEmpty() || outputs.IsEmpty() {
                return;
            }
            let   input = inputs.Get( 0).unwrap();
            let   output = outputs.Get( 0).unwrap();
            let   count = ( output.Len() / 4).min( input.Len() / 4);
            if gid_x < count {
                // SAFETY: `gid_x < count` bounds both `input` and `output` `u32` elements.
                unsafe {
                    output.WriteValue( gid_x, Collatz( input.ReadValue::< u32>( gid_x)));
                }
            }
        }),
        StandardOp::PointCloud => Arc::new( |_inputs, outputs, gid_x, _gid_y, _gid_z| {
            if outputs.IsEmpty() {
                return;
            }
            let   output = outputs.Get( 0).unwrap();
            if gid_x >= output.Len() / 16
            {
                return;
            }
            let   base = gid_x * 4;
            if base + 3 < output.Len() / 4 {
                let   x = HashToFloat( WangHash( gid_x * 3)) * 40.0 - 20.0;
                let   y = HashToFloat( WangHash( gid_x * 3 + 1)) * 40.0 - 20.0;
                let   z = HashToFloat( WangHash( gid_x * 3 + 2)) * 40.0 - 20.0;
                // SAFETY: `base + 3 < output.Len() / 4` guarantees all 4 `f32` writes stay in-bounds.
                unsafe {
                    output.WriteValue( base, x);
                    output.WriteValue( base + 1, y);
                    output.WriteValue( base + 2, z);
                    output.WriteValue( base + 3, 1.0f32);
                }
            }
        }),
        StandardOp::CameraTransform => Arc::new( |inputs, outputs, gid_x, _gid_y, _gid_z| {
            if inputs.Len() < 2 || outputs.IsEmpty() {
                return;
            }
            let   points = inputs.Get( 0).unwrap();
            let   camera = inputs.Get( 1).unwrap();
            let   output = outputs.Get( 0).unwrap();
            if gid_x >= points.Len() / 12 || gid_x >= output.Len() / 24
                || camera.Len() / 4 < crate::symph::CameraUniforms::VALUE_COUNT
            {
                return;
            }
            let inputBase   = gid_x * 3;
            let outputBase  = gid_x * 6;
            // SAFETY: `gid_x` bounds-check guarantees 3 `f32` reads in `points`, 13 in `camera`, and 6 writes in `output`.
            unsafe {
                let   x = points.ReadValue::< f32>( inputBase);
                let   y = points.ReadValue::< f32>( inputBase + 1);
                let   z = points.ReadValue::< f32>( inputBase + 2);
                let values      = std::array::from_fn::<_, 13, _>( |index| camera.ReadValue::<f32>( index as u32));
                let uniforms    = crate::symph::CameraUniforms::FromValues( ( &values).into()).unwrap();
                let projection  = crate::symph::CameraProjection::New( &uniforms);
                let projected   = projection.Project( &crate::symph::Vec3 { x, y, z });
                crate::silo::USeg::FromLen( 6).Traverse( |component| {
                    output.WriteValue( outputBase + component, projected[component as usize]);
                });
            }
        }),
    }
}

//-------------------------------------------------------------------------------------------------
