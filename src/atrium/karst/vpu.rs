// vpu.rs --------------------------------------------------------------------------------------
// src/karst/vpu.rs
use crate::karst::memchan::MemChan;
use crate::swarm::cpu::ComputeDevice;
use crate::swarm::traits::{ ComputeKernel, SwarmError, WorkgroupDim };
use std::sync::atomic::{ AtomicU32, Ordering };

// Near-memory compute execution over channel buffers through Swarm kernels.

//-------------------------------------------------------------------------------------------------
/// Models a near-memory processing unit with a Swarm kernel and a dispatch counter.
/// Runs compute against its assigned DDR5 memory channel.
/// Renamed from Epu per architecture specification.
pub struct Vpu
{
    _vpu_idx: u32,
    _kernel: ComputeKernel,
    _dispatches: AtomicU32,
}
impl Vpu
{
    // Construct Vpu
    pub fn  new( vpu_idx: u32) -> Self
    {
        Self {
            _vpu_idx: vpu_idx,
            _kernel: ComputeDevice::DoubleKernel(),
            _dispatches: AtomicU32::new( 0),
        }
    }
    #[inline]
    pub fn  vpu_idx( &self) -> u32
    {
        self._vpu_idx
    }
    #[inline]
    pub fn  dispatches( &self) -> u32
    {
        self._dispatches.load( Ordering::Acquire)
    }

    // Dispatch the prepared compute work
    pub fn  dispatch(
        &self, device: &ComputeDevice, chan: &MemChan, dim: WorkgroupDim,
    ) -> Result< (), SwarmError>
    {
        let     bufs = [chan.buffer()];
        let     res = device.Dispatch( &self._kernel, ( &bufs).into(), dim);
        if res.is_ok() {
            self._dispatches.fetch_add( 1, Ordering::Release);
        }
        res
    }
}

//-------------------------------------------------------------------------------------------------
