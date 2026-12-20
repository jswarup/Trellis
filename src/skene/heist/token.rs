//-- token.rs --------------------------------------------------------------------------------------
//--------------------------------------------------------------------------------------------------

use std::sync::Arc;
use std::sync::atomic::{ AtomicBool, AtomicU64, Ordering };

// Cooperative cancellation and preemption epochs shared with running work.

//--------------------------------------------------------------------------------------------------
/// Cooperative cancellation token supporting epoch-based preemption for long-running jobs.
#[derive( Clone)]
pub struct CancellationToken
{
    _Cancelled: Arc< AtomicBool>,
    _Epoch:     Arc< AtomicU64>,
}

impl Default for CancellationToken {
    // Construct the default CancellationToken
    fn  default() -> Self
    {
        Self::New()
    }
}

impl CancellationToken
{
    // Construct CancellationToken
    pub fn  New() -> Self
    {
        Self {
            _Cancelled: Arc::new( AtomicBool::new( false)),
            _Epoch:     Arc::new( AtomicU64::new( 0)),
        }
    }

    // Construct with epoch
    pub fn  WithEpoch( initialEpoch: u64) -> Self
    {
        Self {
            _Cancelled: Arc::new( AtomicBool::new( false)),
            _Epoch:     Arc::new( AtomicU64::new( initialEpoch)),
        }
    }

    // Request cancellation and advance the preemption epoch
    #[inline]
    pub fn  Cancel( &self)
    {
        self._Cancelled.store( true, Ordering::Release);
        self._Epoch.fetch_add( 1, Ordering::Release);
    }

    #[inline]
    pub fn  IsCancelled( &self) -> bool
    {
        self._Cancelled.load( Ordering::Acquire)
    }

    /// Borrow the cancellation signal for operations that poll an atomic flag.
    #[cfg(feature = "desktop")]
    pub(crate) fn CancelFlag( &self) -> &AtomicBool
    {
        return &self._Cancelled;
    }

    #[inline]
    pub fn  Epoch( &self) -> u64
    {
        self._Epoch.load( Ordering::Acquire)
    }

    // Advance epoch
    #[inline]
    pub fn  AdvanceEpoch( &self) -> u64
    {
        self._Epoch.fetch_add( 1, Ordering::AcqRel) + 1
    }

    // Check cancellation or a newer execution epoch
    #[inline]
    pub fn  ShouldPreempt( &self, expectedEpoch: u64) -> bool
    {
        self.IsCancelled() || self.Epoch() > expectedEpoch
    }
}

//--------------------------------------------------------------------------------------------------
/// Atomic epoch tracker for cooperative timeslice preemption.
pub struct PreemptionEpoch
{
    _Value: AtomicU64,
}

impl Default for PreemptionEpoch {
    // Construct the default PreemptionEpoch
    fn  default() -> Self
    {
        Self::New( 0)
    }
}

impl PreemptionEpoch
{
    // Construct PreemptionEpoch
    pub fn  New( initial: u64) -> Self
    {
        Self {
            _Value: AtomicU64::new( initial),
        }
    }

    #[inline]
    pub fn  Current( &self) -> u64
    {
        self._Value.load( Ordering::Acquire)
    }

    // Advance the current execution state
    #[inline]
    pub fn  Advance( &self) -> u64
    {
        self._Value.fetch_add( 1, Ordering::AcqRel) + 1
    }

    // Check whether the job belongs to an older epoch
    #[inline]
    pub fn  ShouldYield( &self, jobEpoch: u64) -> bool
    {
        self.Current() > jobEpoch
    }
}

//-------------------------------------------------------------------------------------------------
