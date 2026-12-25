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

jeeves_test!( Fenst, HostRunsRoadNetworkAndShelf, |ctx| {
    use crate::shelf::ShelfInput;
    use crate::traffic::{ RoadNetworkInput, RoadNode };

    let mut host = HeadlessHost::New();
    let     net = RoadNetworkInput {
        nodes:   crate::Buff![RoadNode {
            id: 1, capacity: 4, travel_seconds: 0, external_arrival_per_step: 1,
            exit_capacity: 1, initial_on_road: 0, initial_outside: 0,
        }],
        links:   crate::silo::Buff::New(),
        signals: crate::silo::Buff::New(),
        steps:   3,
    };
    let     HostResponse::RoadNetwork( net_run) = host.Handle( HostRequest::RunRoadNetwork( net)) else {
        panic!( "Expected RoadNetwork response");
    };
    jeeves_assert_eq!( ctx, net_run.Samples()[3].arrived, 3);

    let     shelf = ShelfInput {
        shelf_id: 1, revision: 1, shelf_width_mm: 1200, product_width_mm: 100,
        reserved: crate::silo::Buff::New(),
        demand_events: crate::Buff![11],
        delivery_events: crate::silo::Buff::New(),
    };
    let     HostResponse::Shelf( shelf_run) = host.Handle( HostRequest::RunShelf( shelf)) else {
        panic!( "Expected Shelf response");
    };
    jeeves_assert_eq!( ctx, shelf_run.Capacity(), 12);
    jeeves_assert_eq!( ctx, shelf_run.Samples()[1].sold, 11);
});

//-------------------------------------------------------------------------------------------------
