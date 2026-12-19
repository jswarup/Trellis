//-- coro_kernel.rs ------------------------------------------------------------------------------------------
//------------------------------------------------------------------------------------------------------------------

use crate::rube::trigger::TriggerId;
use crate::silo::{ Arr, Buff, USeg };
use crate::stalks::Coro;
use std::ops::{ Index, IndexMut };
use std::sync::Arc;

// Coroutine-backed logic modules with fixed-capacity port-value exchanges.

//------------------------------------------------------------------------------------------------------------------

pub const CORO_MAX_PORTS: usize = 64;

//------------------------------------------------------------------------------------------------------------------
/// Fixed-capacity port values array (up to 64 values) for zero-allocation coroutine exchange.
/// Modeled directly from Trellis `coro_kernel.h`.
#[derive( Copy, Clone, Debug, PartialEq, Eq)]
pub struct CoroPorts
{
    pub _Vals: [u64; CORO_MAX_PORTS],
    pub _Len: u32,
}
impl Default for CoroPorts {
    // Construct the default CoroPorts
    #[inline]
    fn  default() -> Self
    {
        Self::New()
    }
}
impl CoroPorts
{
    // Construct CoroPorts
    #[inline]
    pub const fn    New() -> Self
    {
        Self {
            _Vals: [0u64; CORO_MAX_PORTS],
            _Len: 0,
        }
    }

    // Construct an empty value
    #[inline]
    pub const fn    Empty() -> Self
    {
        Self::New()
    }

    // Construct a single-value port exchange
    #[inline]
    pub fn  Single( val: impl Into< u64>) -> Self
    {
        let     mut ports = Self::New();
        ports._Vals[0] = val.into();
        ports._Len = 1;
        ports
    }

    // Construct a two-value port exchange
    #[inline]
    pub fn  Pair( v1: impl Into< u64>, v2: impl Into< u64>) -> Self
    {
        let     mut ports = Self::New();
        ports._Vals[0] = v1.into();
        ports._Vals[1] = v2.into();
        ports._Len = 2;
        ports
    }

    // Construct from array
    pub fn  FromArr( arr: Arr< '_, u64>) -> Self {
        let     mut ports = Self::New();
        let     count = arr.Size().min( CORO_MAX_PORTS as u32);
        USeg::FromLen( count).Traverse( |i| {
            ports._Vals[i as usize] = arr[i];
        });
        ports._Len = count;
        ports
    }
    #[inline]
    pub const fn    Len( &self) -> u32
    {
        self._Len
    }
    #[inline]
    pub const fn    IsEmpty( &self) -> bool
    {
        self._Len == 0
    }
    #[inline]
    pub fn  GetBool( &self, idx: u32) -> bool
    {
        assert!( idx < self._Len, "Index out of bounds");
        ( self._Vals[idx as usize] & 1) != 0
    }
    #[inline]
    pub fn  GetU64( &self, idx: u32) -> u64
    {
        assert!( idx < self._Len, "Index out of bounds");
        self._Vals[idx as usize]
    }
    #[inline]
    pub fn  GetU32( &self, idx: u32) -> u32
    {
        assert!( idx < self._Len, "Index out of bounds");
        self._Vals[idx as usize] as u32
    }

    // Replace the selected stored value
    #[inline]
    pub fn  Set( &mut self, idx: u32, val: impl Into< u64>)
    {
        assert!( idx < self._Len, "Index out of bounds");
        self._Vals[idx as usize] = val.into();
    }

    // Append an item to the container
    #[inline]
    pub fn  Push( &mut self, val: impl Into< u64>)
    {
        assert!(
            ( self._Len as usize) < CORO_MAX_PORTS,
            "CoroPorts capacity exceeded"
        );
        self._Vals[self._Len as usize] = val.into();
        self._Len += 1;
    }
}
impl Index< u32> for CoroPorts {
    type Output = u64;
    #[inline]
    fn  index( &self, idx: u32) -> &Self::Output
    {
        assert!( idx < self._Len, "Index out of bounds");
        &self._Vals[idx as usize]
    }
}
impl IndexMut< u32> for CoroPorts {
    #[inline]
    fn  index_mut( &mut self, idx: u32) -> &mut Self::Output
    {
        assert!( idx < self._Len, "Index out of bounds");
        &mut self._Vals[idx as usize]
    }
}
impl Index< usize> for CoroPorts {
    type Output = u64;
    #[inline]
    fn  index( &self, idx: usize) -> &Self::Output
    {
        assert!( ( idx as u32) < self._Len, "Index out of bounds");
        &self._Vals[idx]
    }
}
impl IndexMut< usize> for CoroPorts {
    #[inline]
    fn  index_mut( &mut self, idx: usize) -> &mut Self::Output
    {
        assert!( ( idx as u32) < self._Len, "Index out of bounds");
        &mut self._Vals[idx]
    }
}

//------------------------------------------------------------------------------------------------------------------

pub type CoroInstance = Coro< CoroPorts, CoroPorts, ()>;
pub type CoroKernelFactory = Arc< dyn Fn() -> CoroInstance + Send + Sync>;

//------------------------------------------------------------------------------------------------------------------
/// Coroutine instance with exclusive mutable access for resumption.
pub struct CoroCell
{
    _Inner: CoroInstance,
}
impl CoroCell
{
    // Construct CoroCell
    #[inline]
    pub fn  New( coro: CoroInstance) -> Self
    {
        Self {
            _Inner: coro,
        }
    }
    #[inline]
    pub fn  GetMut( &mut self) -> &mut CoroInstance
    {
        &mut self._Inner
    }
}

//------------------------------------------------------------------------------------------------------------------
/// Compiled warp executing a batch of homogeneous coroutine module instances.
pub struct CoroWarp
{
    pub(crate) _ModStart: u32,
    pub(crate) _Count: u32,
    pub(crate) _Instances: Buff< CoroCell>,
    pub(crate) _InTriggers: Buff< Buff< TriggerId>>,
    pub(crate) _OutTriggers: Buff< Buff< TriggerId>>,
}
impl CoroWarp
{
    // Construct CoroWarp
    #[inline]
    pub fn  New(
        modStart: u32, count: u32, instances: Buff< CoroCell>, inTriggers: Buff< Buff< TriggerId>>,
        outTriggers: Buff< Buff< TriggerId>>,
    ) -> Self
    {
        Self {
            _ModStart: modStart,
            _Count: count,
            _Instances: instances,
            _InTriggers: inTriggers,
            _OutTriggers: outTriggers,
        }
    }

    // Calculate the bounded lane range assigned to a worker
    #[inline]
    pub fn  WorkerLanes( &self, worker: u32, total_workers: u32) -> ( u32, u32)
    {
        if total_workers == 0 || self._Count == 0 {
            return ( 0, 0);
        }
        let     chunk_size = self._Count.div_ceil( total_workers);
        let     start = ( worker * chunk_size).min( self._Count);
        let     end = ( start + chunk_size).min( self._Count);
        ( start, end)
    }
}

//-------------------------------------------------------------------------------------------------
