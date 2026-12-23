//! Phase 5 verification: headless host protocol, Zephyr Hypervisor snapshot/restore,
//! and Fleck contact impulse mechanics.
#![allow(non_snake_case)]

use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};
use trellislib::crew::hub::CrewHub;
use trellislib::fenst::host::{
    DecodeFrame, EncodeFrame, HeadlessHost, HostJobState, HostRequest, HostResponse,
    K_HOST_PROTOCOL_VERSION, ReadFrame, WriteFrame,
};
use trellislib::fleck::hinge::{HingeLink, HingePose};
use trellislib::zephyr::app::ZephyrVm;
use trellislib::zephyr::config::{ZephyrFlavor, ZephyrVmConfig};
use trellislib::zephyr::runtime::{HypervisorRuntime, StepBudget, ZephyrState};

#[test]
fn HeadlessHostProtocolAndDedup()
{
    let mut host = HeadlessHost::New();
    assert_eq!(
        host.Handle(HostRequest::Ping),
        HostResponse::Pong { protocol_version: K_HOST_PROTOCOL_VERSION }
    );

    let fresco = host.Handle(HostRequest::InspectFresco {
        formula: "x * x + 1.0".into(),
        x: 3.0,
    });
    assert_eq!(fresco, HostResponse::FrescoValue(10.0));

    let first = host.Handle(HostRequest::RunRubeCycle { request_id: 42, cycles: 4 });
    let job_id = match first {
        HostResponse::JobAccepted { job_id, deduplicated } => {
            assert!(!deduplicated);
            job_id
        }
        other => panic!("Expected JobAccepted, got {other:?}"),
    };
    assert_eq!(
        host.Handle(HostRequest::RunRubeCycle { request_id: 42, cycles: 4 }),
        HostResponse::JobAccepted { job_id, deduplicated: true }
    );

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match host.Handle(HostRequest::PollJob { job_id, since_seq: 2 }) {
            HostResponse::JobSnapshot { job_id: jid, state: HostJobState::Completed, events,
                                        oldest_seq: Some( 1), missed_events: 0 } => {
                assert_eq!(jid, job_id);
                assert_eq!(events.len(), 2);
                assert_eq!(events[0].0, 3);
                break;
            }
            HostResponse::JobSnapshot { state: HostJobState::Running, .. } if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            other => panic!("Expected completed JobSnapshot, got {other:?}"),
        }
    }

    assert_eq!(
        host.Handle(HostRequest::CancelJob { job_id }),
        HostResponse::Cancelled { job_id, acknowledged: false }
    );
    assert!( matches!( host.Handle( HostRequest::PollJob { job_id, since_seq: 4 }),
                      HostResponse::JobSnapshot { state: HostJobState::Completed, events, .. } if events.is_empty()));
    assert!(matches!(
        host.Handle(HostRequest::PollJob { job_id: 9999, since_seq: 0 }),
        HostResponse::Rejected { .. }
    ));

    let mut frame = EncodeFrame(b"ping");
    assert_eq!(DecodeFrame(frame.as_slice().into()).unwrap(), b"ping");
    frame[0] = 99;
    assert!(DecodeFrame(frame.as_slice().into()).is_err());

    // Loopback TCP framing check
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = std::thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let req = ReadFrame(&mut sock).unwrap();
        assert_eq!(req, b"InspectFresco");
        WriteFrame(&mut sock, b"10.0").unwrap();
    });
    let mut client = TcpStream::connect(addr).unwrap();
    WriteFrame(&mut client, b"InspectFresco").unwrap();
    let reply = ReadFrame(&mut client).unwrap();
    assert_eq!(reply, b"10.0");
    srv.join().unwrap();
}

// A delayed client can distinguish a gap from a normal incremental response
#[test]
fn  HeadlessHostReplayAndRetry()
{
    let mut host = HeadlessHost::New();
    let     request = |cycles| HostRequest::RunRubeCycle { request_id: 17, cycles };
    assert!( matches!( host.Handle( request( 0)), HostResponse::Rejected { .. }));
    assert!( matches!( host.Handle( request( 257)), HostResponse::Rejected { .. }));
    let     HostResponse::JobAccepted { job_id, deduplicated: false } = host.Handle( request( 80)) else {
        panic!( "Expected a new job after invalid requests");
    };
    assert!( matches!( host.Handle( request( 81)), HostResponse::Rejected { .. }));
    assert_eq!( host.Handle( request( 80)), HostResponse::JobAccepted { job_id, deduplicated: true });

    let     poll = |since_seq| HostRequest::PollJob { job_id, since_seq };
    let     deadline = Instant::now() + Duration::from_secs( 5);
    loop {
        match host.Handle( poll( 4)) {
            HostResponse::JobSnapshot { state: HostJobState::Running, .. } if Instant::now() < deadline => {
                std::thread::sleep( Duration::from_millis( 2));
            }
            HostResponse::JobSnapshot { state: HostJobState::Completed, oldest_seq: Some( 17),
                                        missed_events: 12, events, .. } => {
                assert_eq!( events.len(), 64);
                assert_eq!( events[0].0, 17);
                assert_eq!( events[63].0, 80);
                break;
            }
            other => panic!( "Expected a bounded replay with a gap, got {other:?}"),
        }
    }
    assert!( matches!( host.Handle( poll( 16)), HostResponse::JobSnapshot { missed_events: 0, events, .. }
                       if events.len() == 64));
    assert!( matches!( host.Handle( poll( u64::MAX)), HostResponse::JobSnapshot { missed_events: 0, events, .. }
                       if events.is_empty()));

    // Cancellation races the last cycle. Whichever wins, future polls must be identical.
    let     HostResponse::JobAccepted { job_id: second, .. } = host.Handle( HostRequest::RunRubeCycle {
        request_id: 18, cycles: 256,
    }) else { panic!( "Expected a second job"); };
    let     cancel = HostRequest::CancelJob { job_id: second };
    let     reply = host.Handle( cancel.clone());
    let     read = HostRequest::PollJob { job_id: second, since_seq: 0 };
    let     end = host.Handle( read.clone());
    let     expected = match reply {
        HostResponse::Cancelled { acknowledged: true, .. } => HostJobState::Cancelled,
        HostResponse::Cancelled { acknowledged: false, .. } => HostJobState::Completed,
        other => panic!( "Expected a cancellation response, got {other:?}"),
    };
    assert!( matches!( end, HostResponse::JobSnapshot { state, .. } if state == expected));
    assert_eq!( host.Handle( cancel), reply);
    assert_eq!( host.Handle( read), end);
}

#[test]
fn ZephyrHypervisorSnapshotAndCrewMmio()
{
    let hub = Arc::new(CrewHub::new());
    let cfg = ZephyrVmConfig {
        flavor: ZephyrFlavor::Hypervisor,
        node_id: 0,
        ..Default::default()
    };

    let mut vm = ZephyrVm::TryNew(cfg, hub, 0).expect("Hypervisor flavor must construct");
    vm.runtime().start().unwrap();
    let step1 = vm
        .runtime()
        .step(StepBudget { instruction_limit: 50, time_ns: 500_000 })
        .unwrap();
    assert_eq!(step1.instructions_executed, 50);
    assert_eq!(step1.state, ZephyrState::Running);

    let snap = vm
        .runtime()
        .as_any()
        .downcast_ref::<HypervisorRuntime>()
        .unwrap()
        .Snapshot();
    let _ = vm
        .runtime()
        .step(StepBudget { instruction_limit: 100, time_ns: 1_000_000 })
        .unwrap();
    // Restore via concrete runtime
    let hub2 = Arc::new(CrewHub::new());
    let mut hv = HypervisorRuntime::new(hub2, 0, 0x4000_0000);
    hv.Restore(&snap);
    assert_eq!(hv.Snapshot(), snap);
}

#[test]
fn FleckContactImpulseBounce()
{
    let link = HingeLink::New(1.0, 0.5, 0.05, 0.01, HingePose { angle: 0.0, angular_velocity: 0.0 }).unwrap();
    let impacted = link.ApplyContactImpulse(HingePose { angle: -0.04, angular_velocity: -2.0 }, 0.04, 0.5);
    assert!((impacted.angle - 0.0).abs() < 1e-12);
    assert!((impacted.angular_velocity - 1.0).abs() < 1e-12);
}
