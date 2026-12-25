// _tests.rs --------------------------------------------------------------------------------------
use super::*;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

// Hold an active record without racing a worker thread.

//-------------------------------------------------------------------------------------------------

jeeves_test!( Fenst, HostProtectsRunningJobAtCapacity, |ctx| {
    let mut host = HeadlessHost::WithJobLimit( 1);
    let     active = Arc::new( Mutex::new( HostJobShared {
        _RequestId: 10, _State: HostJobState::Running, _Events: VecDeque::new(),
    }));
    host._Jobs.InsertKey( 1, active);
    host._DedupByReqId.InsertKey( 10, CycleRequest { cycles: 1, jobId: 1 });
    host._NextJobId = 2;
    jeeves_assert!( ctx, matches!( host.StartCycles( 11, 1), HostResponse::Rejected { .. }));
    jeeves_assert_eq!( ctx, host.StartCycles( 10, 1), HostResponse::JobAccepted { job_id: 1, deduplicated: true });
    jeeves_assert_eq!( ctx, host._Jobs.Size(), 1);
    jeeves_assert_eq!( ctx, host._DedupByReqId.Size(), 1);
    let     cancel = host.Handle( HostRequest::CancelJob { job_id: 1 });
    jeeves_assert_eq!( ctx, cancel, HostResponse::Cancelled { job_id: 1, acknowledged: true });
    host._NextJobId = u64::MAX;
    jeeves_assert!( ctx, matches!( host.StartCycles( 11, 1), HostResponse::Rejected { .. }));
    jeeves_assert!( ctx, host._Jobs.Value( &1).is_some());
    jeeves_assert!( ctx, host._DedupByReqId.Value( &10).is_some());
});

//-------------------------------------------------------------------------------------------------
