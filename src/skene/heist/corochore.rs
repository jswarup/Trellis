// corochore.rs --------------------------------------------------------------------------------
use crate::heist::choretree::{ChoreNode, ChoreTarget, ErasedCoro};
use crate::heist::placement::ChorePlacement;
use crate::stalks::coro::{Coro, CoroRes, CoroYielder, ICoro};
use crate::stalks::work::{IWorker, WorkPtr};

// Coroutine-backed chores that resume through an explicitly supplied worker context.

/// Erased worker data and dispatch pointers passed across coroutine resumes.
#[derive(Copy, Clone)]
pub struct WorkerFatPtr
{
    _Ptr: *mut (dyn IWorker + 'static),
}
impl WorkerFatPtr
{
    // Construct WorkerFatPtr
    #[inline]
    pub fn New(ptr: *mut (dyn IWorker + 'static)) -> Self { Self { _Ptr: ptr } }
    #[inline]
    pub fn Worker(&self) -> &(dyn IWorker + 'static)
    {
        // SAFETY: `_Ptr` is only dereferenced on the active worker thread during `coro.Resume`.
        unsafe { &*self._Ptr }
    }
    #[inline]
    pub fn AsPtr(&self) -> *mut (dyn IWorker + 'static) { self._Ptr }
}
unsafe impl Send for WorkerFatPtr {}
unsafe impl Sync for WorkerFatPtr {}
pub type CoroSharedFn = Box<dyn Fn(CoroYielder<'_, WorkerFatPtr, ()>, WorkerFatPtr) + Send + Sync>;

/// Coroutine chore descriptor holding its callback, execution target, weight, and placement.
pub struct CoroChore
{
    pub _DocStr:    &'static str,
    pub _Target:    ChoreTarget,
    pub _Weight:    u32,
    pub _Placement: ChorePlacement,
    pub _Closure:   CoroSharedFn,
}
impl CoroChore
{
    // Construct CoroChore
    pub fn New(f: fn(CoroYielder<'_, WorkerFatPtr, ()>, WorkerFatPtr)) -> Self
    {
        Self { _DocStr:    "",
               _Target:    ChoreTarget::Cpu,
               _Weight:    1,
               _Placement: ChorePlacement::Any,
               _Closure:   Box::new(f), }
    }

    // Construct doc
    pub fn NewDoc(docStr: &'static str, f: fn(CoroYielder<'_, WorkerFatPtr, ()>, WorkerFatPtr))
                  -> Self
    {
        Self { _DocStr:    docStr,
               _Target:    ChoreTarget::Cpu,
               _Weight:    1,
               _Placement: ChorePlacement::Any,
               _Closure:   Box::new(f), }
    }

    // Construct from closure
    pub fn FromClosure<F>(docStr: &'static str, f: F) -> Self
        where F: Fn(CoroYielder<'_, WorkerFatPtr, ()>, WorkerFatPtr) + Send + Sync + 'static
    {
        Self { _DocStr:    docStr,
               _Target:    ChoreTarget::Cpu,
               _Weight:    1,
               _Placement: ChorePlacement::Any,
               _Closure:   Box::new(f), }
    }

    // Construct with weight
    pub fn WithWeight(mut self, weight: u32) -> Self
    {
        self._Weight = weight;
        self
    }

    // Require execution on the selected worker
    pub fn Require(mut self, worker: u32) -> Self
    {
        self._Placement = ChorePlacement::Require(worker);
        self
    }

    // Prefer execution on the selected worker
    pub fn Prefer(mut self, worker: u32) -> Self
    {
        self._Placement = ChorePlacement::Prefer(worker);
        self
    }

    // Allow execution on any worker
    pub fn Any(mut self) -> Self
    {
        self._Placement = ChorePlacement::Any;
        self
    }

    // Construct with placement
    pub fn WithPlacement(mut self, placement: ChorePlacement) -> Self
    {
        self._Placement = placement;
        self
    }

    // Compose chores in sequential order
    pub fn Then(self, other: impl Into<ChoreNode>) -> ChoreNode
    {
        ChoreNode::from(self).Then(other)
    }

    // Compose chores for parallel execution
    pub fn Par(self, other: impl Into<ChoreNode>) -> ChoreNode { ChoreNode::from(self).Par(other) }
}

// Coro job func
pub fn coro_job_func(mut coro: Coro<WorkerFatPtr, (), ()>, placement: ChorePlacement,
                     mut stored_succ_id: u16, worker: &mut dyn IWorker)
{
    if stored_succ_id == 0 {
        stored_succ_id = worker.CurSuccId();
    }
    // SAFETY: `worker` outlives the synchronous `coro.Resume(worker_ptr)` call on this thread.
    let worker_ptr = WorkerFatPtr { _Ptr: unsafe {
                                        std::mem::transmute::<&mut dyn IWorker,
                                                            *mut (dyn IWorker + 'static)>(worker)
                                    }, };
    match coro.Resume(worker_ptr) {
        CoroRes::Yield(_) => {
            // Prevent ExecuteLoop from triggering successor prematurely upon yield
            worker.SetCurSuccId(0);
            worker.PostJobWithPlacement(WorkPtr::FromClosure(move |w| {
                                            coro_job_func(coro, placement, stored_succ_id, w);
                                        }),
                                        placement.ToPackedU16(),
                                        stored_succ_id);
        }
        CoroRes::Done(_) => {
            if stored_succ_id != 0 {
                worker.PublishSuccessor(stored_succ_id);
                worker.SetCurSuccId(0);
            }
        }
    }
}
impl From<CoroChore> for ChoreNode
{
    // Convert the source value into the destination representation
    fn from(val: CoroChore) -> Self
    {
        ChoreNode::Coro(ErasedCoro { _DocStr:    val._DocStr,
                                     _Placement: val._Placement,
                                     _Closure:   val._Closure, })
    }
}
#[macro_export]
macro_rules! CoroChore {
    ( |$yielder:ident, $input:ident| $body:expr ) => {
        $crate::heist::corochore::CoroChore::New(|$yielder, $input| $body)
    };
    ( |$yielder:ident| $body:expr ) => {
        $crate::heist::corochore::CoroChore::New(|$yielder, _| $body)
    };
}

//-------------------------------------------------------------------------------------------------
