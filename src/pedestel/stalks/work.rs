// work.rs ---------------------------------------------------------------------------------------------------------
use std::sync::atomic::{ AtomicBool, Ordering };

// Spin locks, scoped lock guards, worker contracts, and erased worker handles.

//-------------------------------------------------------------------------------------------------
/// Lightweight mutual exclusion lock using an atomic compare-and-exchange and spin waiting.
/// Modeled directly from Trellis stalks/atm.h.
pub struct Spinlock
{
    _locked: AtomicBool,
}

/// Scoped lock ownership that releases the spin lock when dropped.
pub struct SpinlockGuard< 'a> {
    _lock: &'a Spinlock,
}
impl Spinlock
{
    // Construct Spinlock
    pub const fn    New() -> Self
    {
        Self {
            _locked: AtomicBool::new( false),
        }
    }

    // Acquire the spin lock
    pub fn  Acquire( &self)
    {
        while self._locked.load( Ordering::Relaxed) || self._locked.swap( true, Ordering::Acquire) {
            std::hint::spin_loop();
        }
    }

    // Release the spin lock with publication ordering
    pub fn  Release( &self)
    {
        self._locked.store( false, Ordering::Release);
    }

    // Acquire exclusive access to the protected value
    pub fn  Lock( &self) -> SpinlockGuard< '_> {
        self.Acquire();
        SpinlockGuard { _lock: self }
    }
}
impl Default for Spinlock {
    // Construct the default Spinlock
    fn  default() -> Self
    {
        Self::New()
    }
}
impl< 'a> Drop for SpinlockGuard<'a>
{
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        self._lock.Release();
    }
}

//-------------------------------------------------------------------------------------------------
/// Owns protected data and uses a Spinlock to grant exclusive access through a scoped guard.
pub struct SpinMutex< T>
{
    _lock: Spinlock,
    _data: std::cell::UnsafeCell< T>,
}
unsafe impl< T: Send> Send for SpinMutex< T> {}
unsafe impl< T: Send> Sync for SpinMutex< T> {}
/// Exclusive access to protected data while holding a SpinMutex lock.
pub struct SpinMutexGuard< 'a, T> {
    _guard: SpinlockGuard< 'a>,
    _data: *mut T,
}
impl< T> SpinMutex< T>
{
    // Construct SpinMutex
    pub const fn    New( val: T) -> Self
    {
        Self {
            _lock: Spinlock::New(),
            _data: std::cell::UnsafeCell::new( val),
        }
    }

    // Acquire exclusive access to the protected value
    pub fn  Lock( &self) -> SpinMutexGuard< '_, T> {
        let     guard = self._lock.Lock();
        let     data = self._data.get();
        SpinMutexGuard {
            _guard: guard,
            _data: data,
        }
    }
}
impl< 'a, T> std::ops::Deref for SpinMutexGuard<'a, T>
{
    type Target = T;
    fn  deref( &self) -> &Self::Target
    {
        // SAFETY: `SpinMutexGuard` holds the spinlock exclusively for `'a`.
        unsafe { &*self._data }
    }
}
impl< 'a, T> std::ops::DerefMut for SpinMutexGuard<'a, T>
{
    fn  deref_mut( &mut self) -> &mut Self::Target
    {
        // SAFETY: `SpinMutexGuard` holds exclusive mutable access for `'a`.
        unsafe { &mut *self._data }
    }
}

//-------------------------------------------------------------------------------------------------
/// Worker execution contract for accepting jobs, enqueueing job IDs, applying placement policies,
/// and publishing dependency successors.
pub trait IWorker {
    // Post job
    fn  PostJob( &mut self, job: WorkPtr);
    fn  WorkerIndex( &self) -> u32;

    // Enqueue job id
    fn  EnqueueJobId( &mut self, _job_id: u16)
    { }

    // Post job with placement
    fn  PostJobWithPlacement( &mut self, job: WorkPtr, _placement_packed: u16, _succ_id: u16)
    {
        self.PostJob( job);
    }

    // Publish successor
    fn  PublishSuccessor( &mut self, _succ_id: u16)
    { }
    fn  CurSuccId( &self) -> u16
    {
        0
    }

    // Set cur succ id
    fn  SetCurSuccId( &mut self, _val: u16)
    { }
}

//-------------------------------------------------------------------------------------------------

pub type WorkerFn = Box< dyn FnOnce( &mut dyn IWorker) + Send>;
/// Optional erased worker callback invoked through the IWorker contract.
pub struct WorkPtr
{
    _func: Option< WorkerFn>,
}
impl WorkPtr
{
    // Construct an empty worker callback
    pub const fn    Null() -> Self
    {
        Self { _func: None }
    }

    // Construct from closure
    pub fn  FromClosure< F>( f: F) -> Self
    where
        F: FnOnce( &mut dyn IWorker) + Send + 'static,
    {
        Self {
            _func: Some( Box::new( f)),
        }
    }

    // Construct from function
    pub fn  FromFn( f: fn( &mut dyn IWorker)) -> Self
    {
        Self::FromClosure( move |w| f( w))
    }
    pub fn  IsNull( &self) -> bool
    {
        self._func.is_none()
    }

    // Do work
    pub fn  DoWork( &mut self, worker: &mut dyn IWorker)
    {
        if let      Some( task) = self._func.take() {
            task( worker);
        }
    }
}
impl Default for WorkPtr {
    // Construct the default WorkPtr
    fn  default() -> Self
    {
        Self::Null()
    }
}

//-------------------------------------------------------------------------------------------------
