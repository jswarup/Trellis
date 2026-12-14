// mod.rs --------------------------------------------------------------------------------------
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test };
// src/zephyr/_test/mod.rs
use crate::crew::config::CrewLinkConfig;
use crate::crew::hub::CrewHub;
use crate::crew::protocol::*;
use crate::zephyr::app::ZephyrVm;
use crate::zephyr::config::ZephyrVmConfig;
use crate::zephyr::driver::ZephyrCrewDriver;
use std::sync::Arc;

// Zephyr component tests and fixtures for the registered Cove/Rust test harnesses.

//-------------------------------------------------------------------------------------------------

jeeves_test!( Zephyr, SharedCycleGuestReceive, |ctx| {
    use std::fmt::Write;
    use crate::rube::engine::SimEngine;
    use crate::rube::{ CycleEvent, CycleInput, CycleRunner };
    use crate::zephyr::{ CosimPortMap, IZephyrRuntime, LibRuntime, ZephyrCosimHarness };
    use crate::zephyr::driver::{ CrewReceiveError, CrewReceiveSlot };

    let     hub = Arc::new( CrewHub::new());
    hub.AddNode( 0);
    hub.AddNode( 1);
    hub.AddLink( CrewLinkConfig { source_node_id: 0, destination_node_ids: crate::Buff![1] });
    let     sender = ZephyrCrewDriver::new( hub.clone(), 0);
    let     receiver = ZephyrCrewDriver::new( hub.clone(), 1);
    hub.SetNodeOnline( 0, true);
    let     mut runtime = LibRuntime::new( hub.clone(), 1, ZephyrCrewDriver::DEFAULT_BASE_ADDR);
    runtime.start().unwrap();
    let     guest = ZephyrCosimHarness::New( Box::new( runtime), SimEngine::default(), &hub, 1, CosimPortMap::Empty());
    let     mut runner = CycleRunner::WithBudget( receiver.ReceiveSlot(), guest, 24, true);
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     hold = CycleInput { result_ready: false, ..drive };
    let     reset = CycleInput { reset: true, ..drive };
    let     mut trace = String::from( "Edge  Controller event  Guest 1 RX depth\n");
    let     mut edge = |r: &mut CycleRunner< CrewReceiveSlot< '_>, ZephyrCosimHarness< '_>>, input| {
        let     event = r.Step( input).unwrap();
        writeln!( trace, "{:4}  {:16?}  {}", r.Tick(), event, hub.NodeRxCount( 1)).unwrap();
        return event;
    };
    let     empty = [edge( &mut runner, drive), edge( &mut runner, drive), edge( &mut runner, reset), edge( &mut runner, drive)];
    jeeves_assert_eq!( ctx, empty, [CycleEvent::Accepted, CycleEvent::Waiting, CycleEvent::Reset, CycleEvent::Drained]);
    let     sent = sender.send( (&[0, 0x7e]).into());
    jeeves_assert_eq!( ctx, sent, 2);
    edge( &mut runner, hold);
    edge( &mut runner, hold);
    edge( &mut runner, reset);
    jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 2);
    let     mut received = [None; 2];
    crate::silo::USeg::FromLen( 2).Traverse( |i| {
        edge( &mut runner, hold);
        edge( &mut runner, hold);
        let     wait = edge( &mut runner, hold);
        let     transfer = edge( &mut runner, drive);
        let     occupied = edge( &mut runner, drive);
        jeeves_assert_eq!( ctx, (wait, transfer, occupied), (CycleEvent::Waiting, CycleEvent::Published, CycleEvent::Idle));
        received[i as usize] = runner.WorkMut().TakeByte();
    });
    jeeves_assert_eq!( ctx, received, [Some( 0), Some( 0x7e)]);
    edge( &mut runner, drive);
    hub.SetNodeOnline( 1, false);
    let     failure = [edge( &mut runner, drive), edge( &mut runner, drive)];
    jeeves_assert_eq!( ctx, failure, [CycleEvent::Failed, CycleEvent::Rejected]);
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &CrewReceiveError::Offline));
    jeeves_assert_eq!( ctx, hub.GetNodeStats( 1)._ReadsServiced, 2);
    jeeves_assert_eq!( ctx, runner.Model().CycleCount(), runner.Tick());
});

jeeves_test!( Zephyr, ReceiveRechecksRegisterOnTransfer, |ctx| {
    use crate::rube::{ CycleError, CycleInput, CycleRunner };
    use crate::zephyr::driver::CrewReceiveError;

    let     hub = Arc::new( CrewHub::new());
    hub.AddNode( 1);
    let     driver = ZephyrCrewDriver::new( hub.clone(), 1);
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    hub.SetNodeOnline( 1, true);
    hub.PushNodeRx( 1, 0);
    {
        let     mut runner = CycleRunner::New( driver.ReceiveSlot(), || {});
        runner.Step( drive).unwrap();
        runner.Step( drive).unwrap();
        hub.SetNodeOnline( 1, false);
        let     transfer = runner.Step( drive);
        jeeves_assert_eq!( ctx, transfer, Err( CycleError::Work( CrewReceiveError::Offline)));
        jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 1);
    }
    hub.SetNodeOnline( 1, true);
    let     mut runner = CycleRunner::New( driver.ReceiveSlot(), || {});
    runner.Step( drive).unwrap();
    runner.Step( drive).unwrap();
    let     byte = driver.reg_read( REG_RX_DATA);
    jeeves_assert_eq!( ctx, byte, 0);
    let     transfer = runner.Step( drive);
    jeeves_assert_eq!( ctx, transfer, Err( CycleError::Work( CrewReceiveError::Unavailable)));
    jeeves_assert_eq!( ctx, runner.WorkMut().TakeByte(), None);
});

jeeves_test!( Zephyr, DriverApi, |ctx| {
    let     hub = Arc::new( CrewHub::new());
    hub.add_node( 0);
    hub.add_node( 1);
    hub.add_link( CrewLinkConfig {
        source_node_id: 0,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 1),
    });
    hub.add_link( CrewLinkConfig {
        source_node_id: 1,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 0),
    });
    let     node0 = hub.find_node( 0).unwrap();
    let     node1 = hub.find_node( 1).unwrap();
    node0.set_online( true);
    node1.set_online( true);
    let     driver0 = ZephyrCrewDriver::new( hub.clone(), node0);
    let     driver1 = ZephyrCrewDriver::new( hub, node1);
    jeeves_assert_eq!( ctx, driver0.get_node_id(), 0);
    jeeves_assert_eq!( ctx, driver1.get_node_id(), 1);
    let     status0 = driver0.get_status();
    jeeves_assert_eq!( ctx, status0 & STATUS_TX_READY, STATUS_TX_READY);
    jeeves_assert_eq!( ctx, status0 & STATUS_PEER_UP, STATUS_PEER_UP);
    let     sent = driver0.send( b"Hello".into());
    jeeves_assert_eq!( ctx, sent, 5);
    jeeves_assert_eq!( ctx, driver1.rx_count(), 5);
    let     mut buf = [0u8; 16];
    let     received = driver1.recv( ( &mut buf).into());
    jeeves_assert_eq!( ctx, received, 5);
    jeeves_assert_eq!( ctx, &buf[..5], b"Hello");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Zephyr, DualVmExchange, |ctx| {
    let     hub = Arc::new( CrewHub::new());
    hub.add_node( 0);
    hub.add_node( 1);
    hub.add_link( CrewLinkConfig {
        source_node_id: 0,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 1),
    });
    hub.add_link( CrewLinkConfig {
        source_node_id: 1,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 0),
    });
    let     node0 = hub.find_node( 0).unwrap();
    let     node1 = hub.find_node( 1).unwrap();
    let     config0 = ZephyrVmConfig {
        node_id: 0,
        ..Default::default()
    };
    let     mut vm0 = ZephyrVm::new( config0, hub.clone(), node0);
    let     config1 = ZephyrVmConfig {
        node_id: 1,
        ..Default::default()
    };
    let     mut vm1 = ZephyrVm::new( config1, hub.clone(), node1);
    jeeves_assert_eq!( ctx, vm0.node_id(), 0);
    jeeves_assert_eq!( ctx, vm1.node_id(), 1);
    // Heartbeat ticks
    jeeves_assert_eq!( ctx, vm0.tick_heartbeat(), 1);
    jeeves_assert_eq!( ctx, vm1.tick_heartbeat(), 1);
    let     msg0 = "Hello World from Zephyr VM0!\n";
    let     msg1 = "Hello World back from Zephyr VM1!\n";
    // VM0 sends hello message
    let     sent0 = vm0.send_message( msg0);
    jeeves_assert_eq!( ctx, sent0, msg0.len());
    // VM1 receives message
    let     rx1 = vm1.recv_message( 128);
    jeeves_assert_eq!( ctx, rx1.as_str(), msg0);
    // VM1 replies back
    let     sent1 = vm1.send_message( msg1);
    jeeves_assert_eq!( ctx, sent1, msg1.len());
    // VM0 receives reply
    let     rx0 = vm0.recv_message( 128);
    jeeves_assert_eq!( ctx, rx0.as_str(), msg1);
    // Verify stats
    let     s0 = hub.get_node_stats( 0);
    let     s1 = hub.get_node_stats( 1);
    jeeves_assert_eq!( ctx, s0._BytesSent, msg0.len() as u32);
    jeeves_assert_eq!( ctx, s0._BytesReceived, msg1.len() as u32);
    jeeves_assert_eq!( ctx, s1._BytesSent, msg1.len() as u32);
    jeeves_assert_eq!( ctx, s1._BytesReceived, msg0.len() as u32);
});

//-------------------------------------------------------------------------------------------------
// Console test
jeeves_test!( Zephyr, Console, Console, |ctx| {
    jeeves_println!( ctx, "         [Zephyr Console Test: Guest Driver Active]");
});

//-------------------------------------------------------------------------------------------------
//-------------------------------------------------------------------------------------------------
// Renode VM Integration Test
jeeves_test!( Zephyr, RenodeVmExecution, |ctx| {
    if std::env::var( "TRELLIS_RUN_RENODE_TESTS").as_deref() != Ok( "1") {
        jeeves_println!(
            ctx,
            "         [Skipping Renode test: set TRELLIS_RUN_RENODE_TESTS=1 to enable]"
        );
        return;
    }
    let     elf_path = std::path::PathBuf::from( r"out\zephyr\ae350-n25\zephyr.elf");
    let     renode_exe = std::path::PathBuf::from( r"C:\Tools\Renode\renode.exe");
    if !elf_path.exists() || !renode_exe.exists() {
        jeeves_println!(
            ctx,
            "         [Skipping Renode test: Renode or zephyr.elf not found]"
        );
        return;
    }
    let     hub = Arc::new( CrewHub::new());
    hub.add_node( 0);
    hub.add_node( 1);
    hub.add_link( CrewLinkConfig {
        source_node_id: 0,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 1),
    });
    hub.add_link( CrewLinkConfig {
        source_node_id: 1,
        destination_node_ids: crate::silo::buff::Buff::FromDispenser( 1, |_| 0),
    });
    let     node0 = hub.find_node( 0).unwrap();
    let     node1 = hub.find_node( 1).unwrap();
    let     config0 = ZephyrVmConfig {
        flavor: crate::zephyr::config::ZephyrFlavor::Renode,
        node_id: 0,
        machine: crate::zephyr::config::ZephyrMachineConfig {
            firmware_elf: Some( elf_path),
            ..ZephyrVmConfig::default().machine
        },
        ..Default::default()
    };
    let     mut vm0 = ZephyrVm::new( config0, hub.clone(), node0);
    let     config1 = ZephyrVmConfig {
        flavor: crate::zephyr::config::ZephyrFlavor::Lib,
        node_id: 1,
        ..Default::default()
    };
    let     vm1 = ZephyrVm::new( config1, hub.clone(), node1);
    jeeves_assert_eq!( ctx, vm0.node_id(), 0);
    jeeves_assert_eq!( ctx, vm1.node_id(), 1);
    // Start Renode VM
    let     start_res = vm0.runtime().start();
    if let      Err( ref e) = start_res {
        jeeves_println!( ctx, "         [start_res ERROR: {:?}]", e);
    }
    jeeves_assert!( ctx, start_res.is_ok());
    // Step VM0 to allow Renode to boot and send message
    for _ in 0..200 {
        let     _ = vm0.runtime().step( crate::zephyr::runtime::StepBudget {
            instruction_limit: 100_000,
            time_ns: 10_000_000,
        });
        if hub.get_node_stats( 0)._BytesSent > 0 {
            break;
        }
        std::thread::sleep( std::time::Duration::from_millis( 100));
    }
    // Read the message on VM1
    let     rx_msg = vm1.recv_message( 128);
    jeeves_assert!(
        ctx,
        rx_msg.contains( "Hello from custom Renode Zephyr Guest!")
    );
    // Verify stats
    let     s0 = hub.get_node_stats( 0);
    let     s1 = hub.get_node_stats( 1);
    jeeves_assert!( ctx, s0._BytesSent > 0);
    jeeves_assert_eq!( ctx, s1._BytesReceived, s0._BytesSent);
    // Stop VM0 cleanly
    let     _ = vm0.runtime().stop();
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Zephyr, ShmRingRejectsInvalidOffsetsWithoutMutation, |ctx| {
    use crate::silo::{ Arr, USeg };
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer };
    let packet = ShmPacket::New( 7, 0, Arr::Empty());
    let invalid = [u32::MAX, 1001, 1000, 1, 281];
    USeg::FromLen( 5).Traverse( |index| {
        let mut ring = ShmRingBuffer::New( 1000);
        ring.IvcbMut().SetWriteOffset( invalid[index as usize]);
        jeeves_assert!( ctx, ring.PushPacket( &packet).is_err());
        jeeves_assert_eq!( ctx, ring.PacketCount(), 0);
        ring.IvcbMut().SetWriteOffset( 0);
        ring.PushPacket( &packet).unwrap();
        ring.IvcbMut().SetReadOffset( invalid[index as usize]);
        jeeves_assert!( ctx, ring.PopPacket().is_err());
        ring.SkipPacket();
        jeeves_assert_eq!( ctx, ring.PacketCount(), 1);
        jeeves_assert_eq!( ctx, ring.Ivcb().ReadOffset(), invalid[index as usize]);
        ring.IvcbMut().SetReadOffset( 0);
        jeeves_assert_eq!( ctx, ring.PopPacket().unwrap().unwrap()._SeqNum, 7);
    });
});

jeeves_test!( Zephyr, ShmRingRejectsOversizedPayloadWithoutConsumption, |ctx| {
    use crate::silo::Arr;
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer, SHM_PAYLOAD_CAPACITY };
    let mut packet = ShmPacket::New( 8, 0, Arr::Empty());
    packet._PayloadLen = SHM_PAYLOAD_CAPACITY as u32;
    packet._Checksum = crate::zephyr::shm::Fletcher32( packet.PayloadBytes());
    packet._PayloadLen += 1;
    jeeves_assert!( ctx, !packet.VerifyChecksum());
    let mut ring = ShmRingBuffer::New( 560);
    ring.PushPacket( &packet).unwrap();
    jeeves_assert!( ctx, ring.PopPacket().is_err());
    jeeves_assert_eq!( ctx, ring.PacketCount(), 1);
    jeeves_assert_eq!( ctx, ring.Ivcb().ReadOffset(), 0);
    ring.SkipPacket();
    jeeves_assert!( ctx, !ring.HasPackets());
});

jeeves_test!( Zephyr, ShmRingCompleteSlotsWrapAtEveryCapacity, |ctx| {
    use crate::silo::{ Arr, USeg };
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer };
    let capacities = [280, 560, 1000];
    USeg::FromLen( 3).Traverse( |index| {
        let mut ring = ShmRingBuffer::New( capacities[index as usize]);
        USeg::FromLen( 20).Traverse( |round| {
            USeg::FromLen( ring.MaxPackets()).Traverse( |slot| {
                ring.PushPacket( &ShmPacket::New( round * 10 + slot, 0, Arr::Empty())).unwrap();
            });
            jeeves_assert!( ctx, ring.IsFull());
            USeg::FromLen( ring.MaxPackets()).Traverse( |slot| {
                jeeves_assert_eq!( ctx, ring.PopPacket().unwrap().unwrap()._SeqNum, round * 10 + slot);
            });
            jeeves_assert!( ctx, !ring.HasPackets());
        });
    });
});
// ShmRingBuffer Lossless & Protocol Tests
jeeves_test!( Zephyr, ShmRingLosslessWrap, |ctx| {
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer };
    use crate::silo::Arr;

    // 1000 bytes capacity: fits 3 packets of 280 bytes (840 bytes), then wraps
    let     mut ring = ShmRingBuffer::New( 1000);
    ring.InitSender();
    ring.InitReceiver();

    for round in 0..2000u32 {
        let     msg = format!( "Packet payload for round {}", round);
        let     pkt = ShmPacket::New( round, round as u64 * 10, Arr::from( msg.as_bytes()));
        jeeves_assert!( ctx, ring.PushPacket( &pkt).is_ok());

        let     popped = ring.PopPacket();
        jeeves_assert!( ctx, popped.is_ok());
        let     rx = popped.unwrap();
        jeeves_assert!( ctx, rx.is_some());
        let     rx_pkt = rx.unwrap();
        jeeves_assert_eq!( ctx, rx_pkt._SeqNum, round);
        jeeves_assert_eq!( ctx, rx_pkt.PayloadStr(), msg.as_str());
    }
});

jeeves_test!( Zephyr, ShmRingFullRejection, |ctx| {
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer };
    use crate::silo::Arr;

    let     mut ring = ShmRingBuffer::New( 1000);
    ring.InitSender();
    ring.InitReceiver();

    let     p0 = ShmPacket::New( 0, 0, Arr::from( b"Pkt0".as_slice()));
    let     p1 = ShmPacket::New( 1, 1, Arr::from( b"Pkt1".as_slice()));
    let     p2 = ShmPacket::New( 2, 2, Arr::from( b"Pkt2".as_slice()));
    let     p3 = ShmPacket::New( 3, 3, Arr::from( b"Pkt3".as_slice()));

    jeeves_assert!( ctx, ring.PushPacket( &p0).is_ok());
    jeeves_assert!( ctx, ring.PushPacket( &p1).is_ok());
    jeeves_assert!( ctx, ring.PushPacket( &p2).is_ok());

    // 4th packet must be rejected because ring is full
    let     full_res = ring.PushPacket( &p3);
    jeeves_assert!( ctx, full_res.is_err());
    jeeves_assert!( ctx, ring.IsFull());

    // Pop one packet
    let     rx0 = ring.PopPacket().unwrap().unwrap();
    jeeves_assert_eq!( ctx, rx0._SeqNum, 0);

    // Now p3 can be pushed (wrapping around to offset 0)
    jeeves_assert!( ctx, ring.PushPacket( &p3).is_ok());

    // Pop remaining: p1, p2, p3
    let     rx1 = ring.PopPacket().unwrap().unwrap();
    jeeves_assert_eq!( ctx, rx1._SeqNum, 1);
    let     rx2 = ring.PopPacket().unwrap().unwrap();
    jeeves_assert_eq!( ctx, rx2._SeqNum, 2);
    let     rx3 = ring.PopPacket().unwrap().unwrap();
    jeeves_assert_eq!( ctx, rx3._SeqNum, 3);

    // Now empty
    jeeves_assert!( ctx, ring.PopPacket().unwrap().is_none());
});

jeeves_test!( Zephyr, ShmRingCorruptPacketHandling, |ctx| {
    use crate::zephyr::shm::{ ShmPacket, ShmRingBuffer };
    use crate::silo::Arr;

    let     mut ring = ShmRingBuffer::New( 1000);
    ring.InitSender();
    ring.InitReceiver();

    let     p0 = ShmPacket::New( 42, 100, Arr::from( b"Corruptible".as_slice()));
    jeeves_assert!( ctx, ring.PushPacket( &p0).is_ok());

    // Corrupt a byte in payload (offset 30)
    ring.CorruptByteForTest( 30, 0xAA);

    // PopPacket must detect checksum mismatch and return Err
    let     pop_res = ring.PopPacket();
    jeeves_assert!( ctx, pop_res.is_err());
    // Read offset must NOT advance on corruption
    jeeves_assert_eq!( ctx, ring.Ivcb()._ReadOffset, 0);

    // Recover by skipping the corrupt packet
    ring.SkipPacket();
    jeeves_assert_eq!( ctx, ring.Ivcb()._ReadOffset, 280);

    // Now push another valid packet
    let     p1 = ShmPacket::New( 43, 200, Arr::from( b"ValidAfterSkip".as_slice()));
    jeeves_assert!( ctx, ring.PushPacket( &p1).is_ok());

    let     rx1 = ring.PopPacket().unwrap().unwrap();
    jeeves_assert_eq!( ctx, rx1._SeqNum, 43);
    jeeves_assert_eq!( ctx, rx1.PayloadStr(), "ValidAfterSkip");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Zephyr, CosimHarnessLockstepAndMmio, XplrExample, |ctx| {
    use crate::fleck::{ ConstraintSolveSlot, ConstraintSolver };
    use crate::rube::{ CycleError, CycleEvent, CycleInput, CycleRunner };
    use crate::rube::gates::AndGate;
    use crate::rube::engine::SimEngine;
    use crate::rube::layout::Layout;
    use crate::rube::port::PortId;
    use crate::zephyr::cosim::{ CosimPortMap, ZephyrCosimHarness };
    use crate::zephyr::runtime::{ IZephyrRuntime, LibRuntime, ZephyrError };

    let     hub = Arc::new( CrewHub::new());
    hub.add_node( 0);
    let     mut layout = Layout::New();
    let     andG = AndGate::New( &mut layout, "AndG");
    layout.Freeze();
    let     engine = SimEngine::Create( &layout);

    let     mut runtime = Box::new( LibRuntime::new( hub.clone(), 0, 0x50000000));
    runtime.start().unwrap();

    let     portMap = CosimPortMap::New(
        PortId::Invalid(),
        andG.In1(),
        andG.Out(),
        andG.In2(),
        PortId::Invalid(),
        andG.Out(),
        PortId::Invalid(),
    );

    let     mut harness = ZephyrCosimHarness::New( runtime, engine, &hub, 0, portMap);
    jeeves_assert_eq!( ctx, harness.NodeId(), 0);
    jeeves_assert_eq!( ctx, harness.CycleCount(), 0);

    // Perform MMIO write
    harness.WriteHardwareMmio( 1);
    jeeves_assert_eq!( ctx, harness.MmioCount(), 1);

    // Step lockstep
    let     summary = harness.StepLockstep( 10).unwrap();
    jeeves_assert_eq!( ctx, summary.TotalCycles(), 10);
    jeeves_assert_eq!( ctx, summary.VmInstructions(), 10);
    jeeves_assert_eq!( ctx, harness.CycleCount(), 10);
    let     mut solver = ConstraintSolver::New();
    let     slot = ConstraintSolveSlot::New( &mut solver, 8, 1e-8);
    let     mut runner = CycleRunner::New( slot, harness);
    let     ready = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    jeeves_assert_eq!( ctx, runner.Step( ready), Ok( CycleEvent::Accepted));
    jeeves_assert_eq!( ctx, runner.Step( ready), Ok( CycleEvent::Completed));
    jeeves_assert_eq!( ctx, runner.Model().CycleCount(), 12);
    runner.ModelMut().RuntimeMut().stop().unwrap();
    jeeves_assert_eq!( ctx, runner.Step( ready), Err( CycleError::Model( ZephyrError::NotStarted)));
    jeeves_assert_eq!( ctx, runner.Step( ready), Err( CycleError::Faulted));
    jeeves_assert_eq!( ctx, runner.PublishedCount(), 0);
    jeeves_assert_eq!( ctx, runner.Work().LastResult(), None);

    let     root_path = "example://Zephyr/CosimHarnessLockstepAndMmio";
    let     root = crate::fenst::example::ExampleBranch::New( "CosimHarnessLockstepAndMmio", root_path)
        .WithLeaf(
            "LockstepSummary",
            format!( "{root_path}/LockstepSummary"),
            "txt",
            format!(
                "Zephyr Cosim Harness Lockstep & MMIO\nNode ID: 0\nMMIO writes: {}\nLockstep cycles: {}\nGuest instructions: {}\nPost-solver cycles: {}",
                summary.MmioTransactions(), summary.TotalCycles(), summary.VmInstructions(), runner.Model().CycleCount()
            ),
        )
        .WithLeaf(
            "PortMapping",
            format!( "{root_path}/PortMapping"),
            "json",
            "{\n  \"gate\": \"AndG\",\n  \"mmio_base\": \"0x50000000\",\n  \"rx_port\": \"In1\",\n  \"tx_port\": \"Out\",\n  \"irq_port\": \"In2\"\n}",
        )
        .WithLeaf(
            "FaultAndConstraintSolver",
            format!( "{root_path}/FaultAndConstraintSolver"),
            "txt",
            "CycleRunner + ConstraintSolveSlot:\n  Step 1: Accepted\n  Step 2: Completed\n  After Runtime.stop(): Err(CycleError::Model(ZephyrError::NotStarted)) -> Err(CycleError::Faulted)\n  Published count: 0",
        );
    return Ok( Box::new( root));
});

jeeves_test!( Zephyr, CrewDmaAndIrqDelivery, |ctx| {
    use crate::rube::{ engine::SimEngine, gates::AndGate, layout::Layout, port::PortId };
    use crate::rube::{ CycleError, CycleEvent, CycleInput, CycleRunner };
    use crate::zephyr::{ CosimPortMap, IZephyrRuntime, LibRuntime, ZephyrCosimHarness };
    use crate::zephyr::driver::CrewReceiveError;

    let     hub = Arc::new( CrewHub::new());
    hub.AddNode( 0);
    hub.AddNode( 1);
    hub.AddLink( CrewLinkConfig { source_node_id: 0, destination_node_ids: crate::Buff![1] });
    hub.SetNodeOnline( 0, true);
    hub.SetNodeOnline( 1, true);
    let     sender = ZephyrCrewDriver::new( hub.clone(), 0);
    let     receiver = ZephyrCrewDriver::new( hub.clone(), 1);
    jeeves_assert!( ctx, receiver.DmaReceiveSlot( 0).is_err());

    let     mut layout = Layout::New();
    let     irqGate = AndGate::New( &mut layout, "dma_irq");
    layout.Freeze();
    let     engine = SimEngine::Create( &layout);
    let     mut runtime = LibRuntime::new( hub.clone(), 1, ZephyrCrewDriver::DEFAULT_BASE_ADDR);
    runtime.start().unwrap();
    let     portMap = CosimPortMap::New(
        PortId::Invalid(),
        irqGate.In1(),
        irqGate.Out(),
        irqGate.In2(),
        PortId::Invalid(),
        irqGate.Out(),
        PortId::Invalid(),
    );
    let     guest = ZephyrCosimHarness::New( Box::new( runtime), engine, &hub, 1, portMap);
    let     dma = receiver.DmaReceiveSlot( 4).unwrap();
    let     mut runner = CycleRunner::WithBudget( dma, guest, 32, true);
    let     drive = CycleInput { offer: true, completion_visible: true, result_ready: true, reset: false };
    let     hold = CycleInput { result_ready: false, ..drive };

    // 3 bytes arriving keeps a 4-byte DMA transfer Pending without draining the FIFO.
    jeeves_assert_eq!( ctx, sender.send( (&[0x10, 0x00, 0x20]).into()), 3);
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Accepted));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Waiting));
    runner.Reset().unwrap();
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Drained));
    jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 3);

    // Deliver the 4th byte + next 4-byte frame, and assert Rube hardware IRQ before publishing.
    jeeves_assert_eq!( ctx, sender.send( (&[0x30, 0xaa, 0xbb, 0xcc, 0xdd]).into()), 5);
    let     in1 = runner.Model().PortMap().DataIn();
    let     in2 = runner.Model().PortMap().WriteEnable();
    runner.ModelMut().EngineMut().SetBool( in1, true);
    runner.ModelMut().EngineMut().SetBool( in2, true);

    jeeves_assert_eq!( ctx, runner.Step( hold), Ok( CycleEvent::Accepted));
    jeeves_assert_eq!( ctx, runner.Step( hold), Ok( CycleEvent::Completed));
    jeeves_assert!( ctx, runner.Model().IsIrqActive());
    jeeves_assert_eq!( ctx, runner.Model().IrqCount(), 1);
    // Backpressure holds the 8 FIFO bytes unconsumed until transfer.
    jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 8);
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Published));
    jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 4);
    let     frame0 = runner.WorkMut().TakeBlock().unwrap();
    jeeves_assert_eq!( ctx, <&[_]>::from( frame0.Arr()), &[0x10u8, 0x00, 0x20, 0x30]);

    // Second DMA frame transfers cleanly, then short FIFO on transfer leaves remaining bytes intact.
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Accepted));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Completed));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Published));
    let     frame1 = runner.WorkMut().TakeBlock().unwrap();
    jeeves_assert_eq!( ctx, <&[_]>::from( frame1.Arr()), &[0xaau8, 0xbb, 0xcc, 0xdd]);
    jeeves_assert_eq!( ctx, hub.NodeRxCount( 1), 0);

    // Offline disconnect rejects DMA admission.
    hub.SetNodeOnline( 1, false);
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Accepted));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Failed));
    jeeves_assert_eq!( ctx, runner.Step( drive), Ok( CycleEvent::Rejected));
    jeeves_assert_eq!( ctx, runner.LastError(), Some( &CrewReceiveError::Offline));
    let     _ = CycleError::< CrewReceiveError>::Controller;
});

//-------------------------------------------------------------------------------------------------
