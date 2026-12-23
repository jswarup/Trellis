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
            HostResponse::JobSnapshot { job_id: jid, state: HostJobState::Completed, events } => {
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
        HostResponse::Cancelled { job_id, acknowledged: true }
    );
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
