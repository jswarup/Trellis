//-- _tests.rs -----------------------------------------------------------------------------------------------------
use crate::rube::*;
use crate::stalks::Coro;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_println, jeeves_test };
use std::sync::Arc;
use std::sync::atomic::{ AtomicU64, Ordering };

// Rube component tests and fixtures for the registered Cove/Rust test harnesses.

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, ModuleHierarchyCompilation, |ctx| {
    use crate::silo::{Arr, IArr};
    let mut layout  = Layout::New();
    let root        = layout.AddModule( "top", ModuleId::None(), Arr::Empty(), Arr::Empty(), KernelKind::None);
    let half        = HalfAdder::WithParent( &mut layout, "top.half", root);
    layout.AddModule( "spare", ModuleId::None(), Arr::Empty(), Arr::Empty(), KernelKind::None);
    let mut before  = String::new();
    layout.TraverseModules( |module, depth, enter| {
        before.push_str( &format!( "{}:{depth}:{enter};", module.Name()));
        return true;
    });
    layout.Freeze();
    layout.Freeze();
    let mut after   = String::new();
    let mut top     = ModuleId::None();
    layout.TraverseModules( |module, depth, enter| {
        after.push_str( &format!( "{}:{depth}:{enter};", module.Name()));
        if module.Name() == "top"
        {
            top = module.Id();
        }
        return true;
    });
    jeeves_assert_eq!( ctx, before, after);
    jeeves_assert!( ctx, top != root);
    jeeves_assert_eq!( ctx, layout.Descendants( top).Size(), 3);
    let halfId  = layout.Children( top)[0];
    jeeves_assert_eq!( ctx, layout.LocalName( halfId), "half");
    jeeves_assert_eq!( ctx, layout.Descendants( halfId).Size(), 2);
    layout.Modules().Traverse( |module| {
        layout.Children( module.Id()).Traverse( |&child| {
            jeeves_assert_eq!( ctx, layout.Module( child).Parent(), module.Id());
        });
        module.InPorts().Traverse( |index| {
            jeeves_assert_eq!( ctx, layout.Port( PortId::In( index)).Owner(), module.Id());
        });
        module.OutPorts().Traverse( |index| {
            jeeves_assert_eq!( ctx, layout.Port( PortId::Out( index)).Owner(), module.Id());
        });
        if layout.Children( module.Id()).IsEmpty()
        {
            jeeves_assert!( ctx, layout.Descendants( module.Id()).IsEmpty());
        }
    });
    let mut engine  = SimEngine::Create( &layout);
    engine.SetBool( half.In1(), true);
    engine.SetBool( half.In2(), true);
    engine.Drive();
    jeeves_assert!( ctx, engine.GetBool( half.Carry()));
    jeeves_assert!( ctx, !engine.GetBool( half.Sum()));
    let mut vcd     = String::new();
    VcdWriter::New( &layout, &engine).WriteHeader( &layout, &engine, &mut vcd);
    let model       = ParseVcd( &vcd).unwrap();
    jeeves_assert_eq!( ctx, model._Scopes.Size(), 2);
    let topScope    = &model._Scopes[0];
    jeeves_assert_eq!( ctx, topScope._Name, "top");
    jeeves_assert_eq!( ctx, topScope._Scopes.Size(), 1);
    let halfScope   = &topScope._Scopes[0];
    jeeves_assert_eq!( ctx, halfScope._Name, "half");
    jeeves_assert_eq!( ctx, halfScope._Scopes.Size(), 2);
    jeeves_assert_eq!( ctx, halfScope._Vars[0]._Name, "a");
    jeeves_assert_eq!( ctx, halfScope._Scopes[0]._Name, "Xor");
});

jeeves_test!( Rube, ModuleHierarchyDeepAndEmpty, |ctx| {
    use crate::silo::{Arr, USeg};
    let mut layout  = Layout::New();
    layout.Freeze();
    layout.Freeze();
    jeeves_assert_eq!( ctx, layout.Modules().Size(), 0);
    let mut layout  = Layout::New();
    let mut parent  = ModuleId::None();
    USeg::FromLen( 1024).Traverse( |index| {
        parent = layout.AddModule( &format!( "node{index}"), parent,
                                   Arr::Empty(), Arr::Empty(), KernelKind::None);
    });
    layout.SortModules();
    layout.Freeze();
    jeeves_assert_eq!( ctx, layout.Descendants( ModuleId::New( 0)).Size(), 1023);
    jeeves_assert!( ctx, layout.Descendants( parent).IsEmpty());
    let mut events  = 0;
    layout.TraverseModules( |_, depth, enter| {
        events += 1;
        return !enter || depth < 10;
    });
    jeeves_assert_eq!( ctx, events, 21);
    events = 0;
    layout.TraverseModules( |_, _, enter| {
        events += 1;
        return enter;
    });
    jeeves_assert_eq!( ctx, events, 1025);
});

jeeves_test!( Rube, ModuleHierarchyRejectsInvalidParent, |ctx| {
    use crate::silo::Arr;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    let mut layout  = Layout::New();
    let rejected    = catch_unwind( AssertUnwindSafe( || {
        layout.AddModule( "self", ModuleId::New( 0), Arr::Empty(), Arr::Empty(), KernelKind::None);
    }));
    jeeves_assert!( ctx, rejected.is_err());
    jeeves_assert_eq!( ctx, layout.Modules().Size(), 0);
    jeeves_assert_eq!( ctx, layout.Ports().Size(), 0);
    let root        = layout.AddModule( "root", ModuleId::None(), Arr::Empty(), Arr::Empty(), KernelKind::None);
    layout.SealModule( root);
    let rejected    = catch_unwind( AssertUnwindSafe( || {
        layout.AddModule( "child", root, Arr::Empty(), Arr::Empty(), KernelKind::None);
    }));
    jeeves_assert!( ctx, rejected.is_err());
    jeeves_assert_eq!( ctx, layout.Modules().Size(), 1);
    layout.Freeze();
    jeeves_assert!( ctx, layout.Children( root).IsEmpty());
    let rejected    = catch_unwind( AssertUnwindSafe( || {
        layout.AddModule( "late", ModuleId::None(), Arr::Empty(), Arr::Empty(), KernelKind::None);
    }));
    jeeves_assert!( ctx, rejected.is_err());
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, FourStateLogicOperations, |ctx| {
    // NOT
    {
        let     r1 = Eval4State( KernelOp::Not, 1, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r1._Val, 0);
        jeeves_assert!( ctx, !r1._IsX);
        jeeves_assert!( ctx, !r1._IsI);
        let     r2 = Eval4State( KernelOp::Not, 0, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r2._Val, 1);
        jeeves_assert!( ctx, !r2._IsX);
        let     rx = Eval4State( KernelOp::Not, 0, true, false, 0, false, false, 1);
        jeeves_assert!( ctx, rx._IsX);
        let     rz = Eval4State( KernelOp::Not, 0, false, true, 0, false, false, 1);
        jeeves_assert!( ctx, rz._IsX);
    }
    // AND
    {
        let     r11 = Eval4State( KernelOp::And, 1, false, false, 1, false, false, 1);
        jeeves_assert_eq!( ctx, r11._Val, 1);
        jeeves_assert!( ctx, !r11._IsX);
        let     r10 = Eval4State( KernelOp::And, 1, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r10._Val, 0);
        jeeves_assert!( ctx, !r10._IsX);
        let     r01 = Eval4State( KernelOp::And, 0, false, false, 1, false, false, 1);
        jeeves_assert_eq!( ctx, r01._Val, 0);
        jeeves_assert!( ctx, !r01._IsX);
        let     r00 = Eval4State( KernelOp::And, 0, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r00._Val, 0);
        jeeves_assert!( ctx, !r00._IsX);
        // Dominant 0 over X and Z
        let     r0x = Eval4State( KernelOp::And, 0, false, false, 0, true, false, 1);
        jeeves_assert_eq!( ctx, r0x._Val, 0);
        jeeves_assert!( ctx, !r0x._IsX);
        let     r1x = Eval4State( KernelOp::And, 1, false, false, 0, true, false, 1);
        jeeves_assert!( ctx, r1x._IsX);
    }
    // OR
    {
        let     r11 = Eval4State( KernelOp::Or, 1, false, false, 1, false, false, 1);
        jeeves_assert_eq!( ctx, r11._Val, 1);
        jeeves_assert!( ctx, !r11._IsX);
        let     r10 = Eval4State( KernelOp::Or, 1, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r10._Val, 1);
        jeeves_assert!( ctx, !r10._IsX);
        // Dominant 1 over X
        let     r1x = Eval4State( KernelOp::Or, 1, false, false, 0, true, false, 1);
        jeeves_assert_eq!( ctx, r1x._Val, 1);
        jeeves_assert!( ctx, !r1x._IsX);
        let     r01 = Eval4State( KernelOp::Or, 0, false, false, 1, false, false, 1);
        jeeves_assert_eq!( ctx, r01._Val, 1);
        jeeves_assert!( ctx, !r01._IsX);
        let     r00 = Eval4State( KernelOp::Or, 0, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r00._Val, 0);
        jeeves_assert!( ctx, !r00._IsX);
        let     r0x = Eval4State( KernelOp::Or, 0, false, false, 0, true, false, 1);
        jeeves_assert!( ctx, r0x._IsX);
    }
    // XOR
    {
        let     r11 = Eval4State( KernelOp::Xor, 1, false, false, 1, false, false, 1);
        jeeves_assert_eq!( ctx, r11._Val, 0);
        jeeves_assert!( ctx, !r11._IsX);
        let     r10 = Eval4State( KernelOp::Xor, 1, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r10._Val, 1);
        jeeves_assert!( ctx, !r10._IsX);
        let     r00 = Eval4State( KernelOp::Xor, 0, false, false, 0, false, false, 1);
        jeeves_assert_eq!( ctx, r00._Val, 0);
        jeeves_assert!( ctx, !r00._IsX);
        let     r1x = Eval4State( KernelOp::Xor, 1, false, false, 0, true, false, 1);
        jeeves_assert!( ctx, r1x._IsX);
    }
    // Engine port flag inspection
    {
        let     mut layout = Layout::New();
        let     andG = AndGate::New( &mut layout, "AndG");
        layout.Freeze();
        let     mut engine = SimEngine::Create( &layout);
        jeeves_assert!( ctx, engine.IsValid( andG.In1()));
        engine.Set( andG.In1(), 0, true, false);                       // Set X
        jeeves_assert!( ctx, engine.IsX( andG.In1()));
        jeeves_assert!( ctx, !engine.IsValid( andG.In1()));
        engine.Set( andG.In2(), 0, false, true);                       // Set Z / I
        jeeves_assert!( ctx, engine.IsZ( andG.In2()));
        jeeves_assert!( ctx, engine.IsI( andG.In2()));
        jeeves_assert!( ctx, !engine.IsValid( andG.In2()));
        engine.Set( andG.In1(), 1, false, false);
        jeeves_assert!( ctx, engine.IsValid( andG.In1()));
        jeeves_assert_eq!( ctx, engine.Get( andG.In1()), 1);
    }
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, KernelOpFullSet, |ctx| {
    let     mask = 0xFFFFu64;
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::And, 0x00FF, 0x0F0F, mask), 0x000F);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Or, 0x00F0, 0x0F00, mask), 0x0FF0);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Xor, 0x00FF, 0x000F, mask), 0x00F0);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Nand, 0x0001, 0x0001, 1), 0);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Not, 0x0000, 0x0000, 1), 1);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Nor, 0, 0, 1), 1);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Xnor, 1, 1, 1), 1);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Add, 100, 200, mask), 300);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Sub, 200, 50, mask), 150);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Shl, 1, 4, mask), 16);
    jeeves_assert_eq!( ctx, EvalRaw( KernelOp::Shr, 16, 2, mask), 4);
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, BasicLogicGates, |ctx| {
    let     mut layout = Layout::New();
    let     andG = AndGate::New( &mut layout, "AndG");
    let     orG = OrGate::New( &mut layout, "OrG");
    let     xorG = XorGate::New( &mut layout, "XorG");
    let     notG = NotGate::New( &mut layout, "NotG");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    // Set inputs
    engine.SetBool( andG.In1(), true);
    engine.SetBool( andG.In2(), false);
    engine.SetBool( orG.In1(), false);
    engine.SetBool( orG.In2(), true);
    engine.SetBool( xorG.In1(), true);
    engine.SetBool( xorG.In2(), true);
    engine.SetBool( notG.In(), false);
    engine.Drive();
    jeeves_assert!( ctx, !engine.GetBool( andG.Out()));
    jeeves_assert!( ctx, engine.GetBool( orG.Out()));
    jeeves_assert!( ctx, !engine.GetBool( xorG.Out()));
    jeeves_assert!( ctx, engine.GetBool( notG.Out()));
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, RSLatchSettle, |ctx| {
    let     mut layout = Layout::New();
    let     latch = RSLatch::New( &mut layout, "L1");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    // Active-low Set (S=0, R=1) -> Q=1, Q1=0
    latch.SetS( &mut engine, false);
    latch.SetR( &mut engine, true);
    engine.Settle( 10);
    jeeves_assert!( ctx, engine.GetBool( latch.Q()));
    jeeves_assert!( ctx, !engine.GetBool( latch.Q1()));
    // Release (S=1, R=1) -> Hold previous state (Q=1, Q1=0)
    latch.SetS( &mut engine, true);
    latch.SetR( &mut engine, true);
    engine.Settle( 10);
    jeeves_assert!( ctx, engine.GetBool( latch.Q()));
    jeeves_assert!( ctx, !engine.GetBool( latch.Q1()));
    // Active-low Reset (S=1, R=0) -> Q=0, Q1=1
    latch.SetS( &mut engine, true);
    latch.SetR( &mut engine, false);
    engine.Settle( 10);
    jeeves_assert!( ctx, !engine.GetBool( latch.Q()));
    jeeves_assert!( ctx, engine.GetBool( latch.Q1()));
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, Adder16SerialAndParallel, |ctx| {
    let     mut layout = Layout::New();
    let     adder = Adder::< 16>::New( &mut layout, "Adder16");
    layout.Freeze();
    // 1. Serial Test
    {
        let     mut engine = SimEngine::Create( &layout);
        engine.WithMode( SimEngineMode::Serial);
        adder.SetA( &mut engine, 1234);
        adder.SetB( &mut engine, 5678);
        adder.SetCarryIn( &mut engine, false);
        // 16-bit ripple carry requires up to 32 delta cycles to settle
        let     cycles = engine.Settle( 64);
        jeeves_assert!( ctx, cycles > 0);
        let     sum = adder.GetSum( &engine);
        jeeves_assert_eq!( ctx, sum, 1234 + 5678);
        jeeves_assert!( ctx, !engine.GetBool( adder.Carry()));
        // Test carry out
        adder.SetA( &mut engine, 0xFFFF);
        adder.SetB( &mut engine, 1);
        adder.SetCarryIn( &mut engine, false);
        engine.Settle( 64);
        let     sum2 = adder.GetSum( &engine);
        jeeves_assert_eq!( ctx, sum2, 0);
        jeeves_assert!( ctx, engine.GetBool( adder.Carry()));
    }
    // 2. Parallel Test
    {
        let     mut engine = SimEngine::Create( &layout);
        engine.WithMode( SimEngineMode::Parallel( 4));
        adder.SetA( &mut engine, 20000);
        adder.SetB( &mut engine, 15000);
        adder.SetCarryIn( &mut engine, false);
        engine.Settle( 64);
        let     sum = adder.GetSum( &engine);
        jeeves_assert_eq!( ctx, sum, 35000);
        jeeves_assert!( ctx, !engine.GetBool( adder.Carry()));
    }
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, CoroModuleSinkMonitor, |ctx| {
    let     received = Arc::new( AtomicU64::new( 0));
    let     mut layout = Layout::New();
    let     inPorts = [PortDesc::U32( "DataIn")];
    let     recClone = received.clone();
    let     modId = layout.AddCoroModule(
        "SinkMonitor",
        ModuleId::None(),
        &inPorts[..],
        &[][..],
        move || {
            let     rec = recClone.clone();
            Coro::New( move |yielder, mut inPorts: CoroPorts| {
                loop {
                    let     val = inPorts[0usize];
                    rec.store( val, Ordering::SeqCst);
                    inPorts = yielder.Suspend( CoroPorts::Empty());
                }
            })
        },
    );
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    let     inPortId = layout.InPort( modId, 0);
    // Cycle 0: initial evaluation (inport is 0)
    engine.Drive();
    jeeves_assert_eq!( ctx, received.load( Ordering::SeqCst), 0);
    // Cycle 1: send 42
    engine.Set( inPortId, 42, false, false);
    engine.Drive();
    jeeves_assert_eq!( ctx, received.load( Ordering::SeqCst), 42);
    // Cycle 2: unchanged
    engine.Drive();
    jeeves_assert_eq!( ctx, received.load( Ordering::SeqCst), 42);
    // Cycle 3: send 99
    engine.Set( inPortId, 99, false, false);
    engine.Drive();
    jeeves_assert_eq!( ctx, received.load( Ordering::SeqCst), 99);
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, CoroModuleMultiStepProtocol, |ctx| {
    let     mut runProtocolTest = |parallelMode: bool| {
        let     mut layout = Layout::New();
        let     inPorts = [PortDesc::Bool( "Req"), PortDesc::U32( "Data")];
        let     outPorts = [PortDesc::Bool( "Ack"), PortDesc::U32( "Result")];
        let     modId = layout.AddCoroModule(
            "ProtocolServer",
            ModuleId::None(),
            &inPorts[..],
            &outPorts[..],
            || {
                Coro::New( move |yielder, mut inPorts: CoroPorts| {
                    loop {
                        // Idle state: Ack = 0, Result = 0
                        while !inPorts.GetBool( 0) {
                            inPorts = yielder.Suspend( CoroPorts::Pair( 0u64, 0u64));
                        }
                        // Req received: compute result and Ack = 1
                        let     dataVal = inPorts[1usize];
                        let     res = dataVal * 2;
                        while inPorts.GetBool( 0) {
                            inPorts = yielder.Suspend( CoroPorts::Pair( 1u64, res));
                        }
                        // Req de-asserted: return to Ack = 0
                        inPorts = yielder.Suspend( CoroPorts::Pair( 0u64, 0u64));
                    }
                })
            },
        );
        layout.Freeze();
        let     mut engine = SimEngine::Create( &layout);
        if parallelMode {
            engine.WithMode( SimEngineMode::Parallel( 4));
        }
        let     reqPort = layout.InPort( modId, 0);
        let     dataPort = layout.InPort( modId, 1);
        let     ackPort = layout.OutPort( modId, 0);
        let     resultPort = layout.OutPort( modId, 1);
        // Cycle 0: initial idle state
        engine.Drive();
        let     c0Ack = engine.GetBool( ackPort);
        let     c0Res = engine.Get( resultPort);
        jeeves_assert_eq!( ctx, c0Ack, false);
        jeeves_assert_eq!( ctx, c0Res, 0);
        // Cycle 1: Request with Data=21
        engine.Set( dataPort, 21, false, false);
        engine.SetBool( reqPort, true);
        engine.Drive();
        let     c1Ack = engine.GetBool( ackPort);
        let     c1Res = engine.Get( resultPort);
        jeeves_assert_eq!( ctx, c1Ack, true);
        jeeves_assert_eq!( ctx, c1Res, 42);
        // Cycle 2: Keep Req=1
        engine.Drive();
        let     c2Ack = engine.GetBool( ackPort);
        let     c2Res = engine.Get( resultPort);
        jeeves_assert_eq!( ctx, c2Ack, true);
        jeeves_assert_eq!( ctx, c2Res, 42);
        // Cycle 3: Deassert Req=0
        engine.SetBool( reqPort, false);
        engine.Drive();
        let     c3Ack = engine.GetBool( ackPort);
        let     c3Res = engine.Get( resultPort);
        jeeves_assert_eq!( ctx, c3Ack, false);
        jeeves_assert_eq!( ctx, c3Res, 0);
    };
    // 1. Serial Test
    runProtocolTest( false);
    // 2. Parallel Test
    runProtocolTest( true);
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, ClockedSequentialCircuit, |ctx| {
    // 1. Gate-level sequential circuit (CRSLatch)
    let     mut crsTotalTicks = 0u32;
    let     mut crsTotalDeltaCycles = 0u32;
    {
        let     mut layout = Layout::New();
        let     clkOutDescs = [PortDesc::Bool( "Clk")];
        let     clkMod = layout.AddModule(
            "ClockGen",
            ModuleId::None(),
            &[][..],
            &clkOutDescs[..],
            KernelKind::None,
        );
        let     clkPort = layout.OutPort( clkMod, 0);
        let     crs = CRSLatch::New( &mut layout, "CRS");
        layout.Connect( clkPort, crs.Clk1());
        layout.Connect( clkPort, crs.Clk2());
        layout.Freeze();
        let     mut engine = SimEngine::Create( &layout);
        engine.WithClock( clkPort);
        jeeves_assert_eq!( ctx, engine.GetClock(), clkPort);
        // Initial clock baseline is false (0)
        engine.SetBool( clkPort, false);
        // Set S=1, R=0 (Active Set)
        crs.SetS( &mut engine, true);
        crs.SetR( &mut engine, false);
        // Before advancing clock, S/R are blocked by NAND gate because Clk=0
        engine.Settle( 10);
        // Advance 1 complete clock tick (0 -> 1 -> Settle -> 0 -> Settle)
        let     d1 = engine.Advance();
        crsTotalTicks += 1;
        crsTotalDeltaCycles += d1;
        let     crsStep1Q = engine.GetBool( crs.Q());
        let     crsStep1Q1 = engine.GetBool( crs.Q1());
        jeeves_assert!( ctx, d1 > 0);
        jeeves_assert!( ctx, crsStep1Q);
        jeeves_assert!( ctx, !crsStep1Q1);
        jeeves_assert!( ctx, !engine.GetBool( clkPort));
        // Change inputs while clock is 0: S=0, R=1 (Active Reset)
        crs.SetS( &mut engine, false);
        crs.SetR( &mut engine, true);
        engine.Settle( 10);
        // Q should hold previous state (1) until clock advances
        jeeves_assert!( ctx, engine.GetBool( crs.Q()));
        jeeves_assert!( ctx, !engine.GetBool( crs.Q1()));
        // Advance 1 complete clock tick: latch updates to Q=0, Q1=1
        let     d2 = engine.Advance();
        crsTotalTicks += 1;
        crsTotalDeltaCycles += d2;
        let     crsStep2Q = engine.GetBool( crs.Q());
        let     crsStep2Q1 = engine.GetBool( crs.Q1());
        jeeves_assert!( ctx, d2 > 0);
        jeeves_assert!( ctx, !crsStep2Q);
        jeeves_assert!( ctx, crsStep2Q1);
        jeeves_assert!( ctx, !engine.GetBool( clkPort));
        // Multi-tick advance (5 ticks)
        let     d3 = engine.AdvanceTicks( 5);
        crsTotalTicks += 5;
        crsTotalDeltaCycles += d3;
        let     crsStep3Q = engine.GetBool( crs.Q());
        let     crsStep3Q1 = engine.GetBool( crs.Q1());
        jeeves_assert!( ctx, d3 > 0);
        jeeves_assert!( ctx, !crsStep3Q);
        jeeves_assert!( ctx, crsStep3Q1);
        // TriggerId overload
        let     clkTrig = engine.GetPortTrigger( clkPort);
        crs.SetS( &mut engine, true);
        crs.SetR( &mut engine, false);
        let     d4 = engine.AdvanceTriggerTicks( clkTrig, 1);
        crsTotalTicks += 1;
        crsTotalDeltaCycles += d4;
        let     crsStep4Q = engine.GetBool( crs.Q());
        let     crsStep4Q1 = engine.GetBool( crs.Q1());
        jeeves_assert!( ctx, d4 > 0);
        jeeves_assert!( ctx, crsStep4Q);
        jeeves_assert!( ctx, !crsStep4Q1);
    }
    // 2. Synchronous edge-triggered counter with CoroModule
    let     mut counterTotalTicks = 0u32;
    let     mut counterTotalDeltaCycles = 0u32;
    {
        let     mut coroLayout = Layout::New();
        let     inPorts = [PortDesc::Bool( "Clk")];
        let     outPorts = [PortDesc::U32( "Count")];
        let     counterMod = coroLayout.AddCoroModule(
            "SyncCounter",
            ModuleId::None(),
            &inPorts[..],
            &outPorts[..],
            || {
                Coro::New( move |yielder, mut inPorts: CoroPorts| {
                    let     mut counter = 0u32;
                    let     mut lastClk = false;
                    loop {
                        let     clk = inPorts.GetBool( 0);
                        if !lastClk && clk {
                            counter += 1;
                        }
                        lastClk = clk;
                        inPorts = yielder.Suspend( CoroPorts::Single( counter as u64));
                    }
                })
            },
        );
        coroLayout.Freeze();
        let     mut counterEngine = SimEngine::Create( &coroLayout);
        let     clkIn = coroLayout.InPort( counterMod, 0);
        let     countOut = coroLayout.OutPort( counterMod, 0);
        counterEngine.WithClock( clkIn);
        counterEngine.SetBool( clkIn, false);
        counterEngine.Drive();
        let     c0 = counterEngine.Get( countOut);
        jeeves_assert_eq!( ctx, c0, 0);
        // Advance 1 tick -> counter increments to 1
        let     cd1 = counterEngine.Advance();
        counterTotalTicks += 1;
        counterTotalDeltaCycles += cd1;
        let     c1 = counterEngine.Get( countOut);
        jeeves_assert_eq!( ctx, c1, 1);
        // Advance 5 ticks -> counter increments to 6
        let     cd2 = counterEngine.AdvanceTicks( 5);
        counterTotalTicks += 5;
        counterTotalDeltaCycles += cd2;
        let     c2 = counterEngine.Get( countOut);
        jeeves_assert_eq!( ctx, c2, 6);
        // Clock returned to baseline
        jeeves_assert!( ctx, !counterEngine.GetBool( clkIn));
    }
    let     _ = (
        crsTotalTicks,
        crsTotalDeltaCycles,
        counterTotalTicks,
        counterTotalDeltaCycles,
    );
});

//------------------------------------------------------------------------------------------------------------------
// VCD Tests
jeeves_test!( Rube, VcdParserRejectsTrailingGarbage, |ctx| {
    let source = "$timescale 1ns $end\n#0\n0!\ninvalid trailing data";
    jeeves_assert!(ctx, ParseVcd(source).is_err());
});

jeeves_test!( Rube, VcdParserBasic, |ctx| {
    let     vcdContent = r#"
$version
   Trellis Rube Engine
$end
$timescale 1ns $end
$date 2026-09-18 $end
$scope module top $end
$var wire 1 ! sig1 $end
$var wire 4 " sig2 $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
b1010 "
$end
#1
1!
#2
0!
b1100 "
"#;
    let     model = ParseVcd( vcdContent).expect( "Failed to parse VCD");
    jeeves_assert_eq!( ctx, model._Version.trim(), "Trellis Rube Engine");
    jeeves_assert_eq!( ctx, model._Timescale.trim(), "1ns");
    jeeves_assert_eq!( ctx, model._Date.trim(), "2026-09-18");
    jeeves_assert_eq!( ctx, model._Scopes.Size(), 1);
    jeeves_assert_eq!( ctx, model._Scopes[0]._Type, "module");
    jeeves_assert_eq!( ctx, model._Scopes[0]._Name, "top");
    jeeves_assert_eq!( ctx, model._TimeSteps.Size(), 3);
    let     ts0 = &model._TimeSteps[0];
    jeeves_assert_eq!( ctx, ts0._Time, 0);
    jeeves_assert_eq!( ctx, ts0._Values.Size(), 2);
    jeeves_assert_eq!( ctx, ts0._Values[0]._Id, "!");
    jeeves_assert_eq!( ctx, ts0._Values[0]._ValStr, "0");
    jeeves_assert_eq!( ctx, ts0._Values[1]._Id, "\"");
    jeeves_assert_eq!( ctx, ts0._Values[1]._ValStr, "1010");
    let     ts1 = &model._TimeSteps[1];
    jeeves_assert_eq!( ctx, ts1._Time, 1);
    jeeves_assert_eq!( ctx, ts1._Values.Size(), 1);
    jeeves_assert_eq!( ctx, ts1._Values[0]._Id, "!");
    jeeves_assert_eq!( ctx, ts1._Values[0]._ValStr, "1");
    let     ts2 = &model._TimeSteps[2];
    jeeves_assert_eq!( ctx, ts2._Time, 2);
    jeeves_assert_eq!( ctx, ts2._Values.Size(), 2);
    jeeves_assert_eq!( ctx, ts2._Values[0]._Id, "!");
    jeeves_assert_eq!( ctx, ts2._Values[0]._ValStr, "0");
    jeeves_assert_eq!( ctx, ts2._Values[1]._Id, "\"");
    jeeves_assert_eq!( ctx, ts2._Values[1]._ValStr, "1100");
});
jeeves_test!( Rube, VcdParserHierarchy, |ctx| {
    let     vcdContent = r#"
$version Trellis Rube Engine $end
$timescale 1ns $end
$scope module top $end
$var wire 1 ! clk $end
$scope module alu $end
$var wire 4 " a $end
$var wire 4 # b $end
$var wire 4 % out $end
$upscope $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
b0000 "
b0000 #
b0000 %
$end
#5
1!
b0011 "
b0101 #
#10
0!
b1000 %
"#;
    let     model = ParseVcd( vcdContent).expect( "Failed to parse hierarchical VCD");
    jeeves_assert_eq!( ctx, model._Scopes.Size(), 1);
    let     top = &model._Scopes[0];
    jeeves_assert_eq!( ctx, top._Name, "top");
    jeeves_assert_eq!( ctx, top._Vars.Size(), 1);
    jeeves_assert_eq!( ctx, top._Vars[0]._Name, "clk");
    jeeves_assert_eq!( ctx, top._Scopes.Size(), 1);
    let     alu = &top._Scopes[0];
    jeeves_assert_eq!( ctx, alu._Name, "alu");
    jeeves_assert_eq!( ctx, alu._Vars.Size(), 3);
    jeeves_assert_eq!( ctx, alu._Vars[0]._Name, "a");
    jeeves_assert_eq!( ctx, alu._Vars[1]._Name, "b");
    jeeves_assert_eq!( ctx, alu._Vars[2]._Name, "out");
});
jeeves_test!( Rube, VcdDisplayAliasesAndUnorderedTimes, |ctx| {
    let source = r#"
$timescale 1ns $end
$scope module top $end
$var wire 1 ! clk $end
$scope module child $end
$var wire 1 ! alias $end
$var wire 1 ? idle $end
$upscope $end
$upscope $end
$enddefinitions $end
#20
0!
#0
0!
#10
1!
#10
x!
#30
1!
"#;
    let parsed  = ParseVcd( source).unwrap();
    let model   = VcdDisplayModel::FromVcdModel( &parsed);
    jeeves_assert_eq!( ctx, model.TimeMin(), 0);
    jeeves_assert_eq!( ctx, model.TimeMax(), 30);
    jeeves_assert_eq!( ctx, model.SignalCount(), 3);
    let clock   = model.SignalByName( "top.clk").unwrap();
    let alias   = model.SignalByName( "top.child.alias").unwrap();
    jeeves_assert_eq!( ctx, clock.Changes().Size(), 4);
    jeeves_assert_eq!( ctx, clock.ValueAt( 15), "x");
    jeeves_assert_eq!( ctx, clock.ValueAt( 25), "0");
    jeeves_assert_eq!( ctx, alias.ValueAt( 15), "x");
    jeeves_assert_eq!( ctx, alias.ValueAt( 25), "0");
    let visible = clock.ChangesBetween( 10, 20);
    jeeves_assert_eq!( ctx, visible.Size(), 1);
    jeeves_assert_eq!( ctx, visible[0].0, 20);
    jeeves_assert!( ctx, clock.ChangesBetween( 20, 10).IsEmpty());
    jeeves_assert_eq!( ctx, clock.NextChange( 10), Some( 20));
    jeeves_assert_eq!( ctx, clock.PreviousChange( 10), Some( 0));
    jeeves_assert_eq!( ctx, clock.PreviousChange( 0), None);
    jeeves_assert_eq!( ctx, clock.NextChange( u64::MAX), None);
    let idle    = model.SignalByName( "idle").unwrap();
    jeeves_assert_eq!( ctx, idle.ValueAt( 10), "x");
    jeeves_assert!( ctx, idle.ChangesBetween( 0, 30).IsEmpty());
    jeeves_assert_eq!( ctx, idle.NextChange( 0), None);
});

jeeves_test!( Rube, VcdDisplayModelTimeline, |ctx| {
    let     vcdContent = r#"
$version Trellis Rube Engine $end
$timescale 1ns $end
$scope module top $end
$var wire 1 ! clk $end
$scope module alu $end
$var wire 4 " a $end
$var wire 4 % out $end
$upscope $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
b0001 "
b0001 %
$end
#10
1!
b0010 "
#20
0!
b0100 %
"#;
    let     model = ParseVcd( vcdContent).expect( "Failed to parse VCD");
    let     display = VcdDisplayModel::FromVcdModel( &model);
    jeeves_assert_eq!( ctx, display.SignalCount(), 3);
    jeeves_assert_eq!( ctx, display.TimeMin(), 0);
    jeeves_assert_eq!( ctx, display.TimeMax(), 20);
    let     clk = display.Signal( 0).unwrap();
    jeeves_assert_eq!( ctx, clk.FullName(), "top.clk");
    jeeves_assert!( ctx, clk.IsSingleBit());
    jeeves_assert_eq!( ctx, clk.ValueAt( 0), "0");
    jeeves_assert_eq!( ctx, clk.ValueAt( 5), "0");
    jeeves_assert_eq!( ctx, clk.ValueAt( 10), "1");
    jeeves_assert_eq!( ctx, clk.ValueAt( 15), "1");
    jeeves_assert_eq!( ctx, clk.ValueAt( 20), "0");
    jeeves_assert_eq!( ctx, clk.ValueAt( 100), "0");
    let     aluA = display.Signal( 1).unwrap();
    jeeves_assert_eq!( ctx, aluA.FullName(), "top.alu.a");
    jeeves_assert!( ctx, !aluA.IsSingleBit());
    jeeves_assert_eq!( ctx, aluA.ValueAt( 0), "0001");
    jeeves_assert_eq!( ctx, aluA.ValueAt( 9), "0001");
    jeeves_assert_eq!( ctx, aluA.ValueAt( 10), "0010");
    jeeves_assert_eq!( ctx, aluA.ValueAt( 25), "0010");
    let     aluOut = display.Signal( 2).unwrap();
    jeeves_assert_eq!( ctx, aluOut.FullName(), "top.alu.out");
    jeeves_assert_eq!( ctx, aluOut.ValueAt( 0), "0001");
    jeeves_assert_eq!( ctx, aluOut.ValueAt( 19), "0001");
    jeeves_assert_eq!( ctx, aluOut.ValueAt( 20), "0100");
    jeeves_assert_eq!( ctx, display.ValueAt( "top.clk", 12), Some( "1"));
    jeeves_assert_eq!( ctx, display.ValueAt( "top.alu.a", 12), Some( "0010"));
    jeeves_assert_eq!( ctx, display.ValueAt( "top.nonexistent", 0), None);
});
jeeves_test!( Rube, VcdSerializeRoundTrip, |ctx| {
    let     vcdContent = r#"
$version Trellis Rube Engine $end
$timescale 1ns $end
$date 2026-09-18 $end
$scope module top $end
$var wire 1 ! clk $end
$var wire 4 " data $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
b0001 "
$end
#10
1!
b0010 "
#20
0!
b0100 "
"#;
    let     model1 = ParseVcd( vcdContent).expect( "Failed to parse initial VCD");
    let     mut serialized = String::new();
    SerializeVcd( &model1, &mut serialized);
    let     model2 = ParseVcd( &serialized).expect( "Failed to parse serialized VCD");
    jeeves_assert_eq!( ctx, model1._Version, model2._Version);
    jeeves_assert_eq!( ctx, model1._Timescale, model2._Timescale);
    jeeves_assert_eq!( ctx, model1._Date, model2._Date);
    jeeves_assert_eq!( ctx, model1._Scopes.Size(), model2._Scopes.Size());
    jeeves_assert_eq!( ctx, model1._TimeSteps.Size(), model2._TimeSteps.Size());
    let     d1 = VcdDisplayModel::FromVcdModel( &model1);
    let     d2 = VcdDisplayModel::FromVcdModel( &model2);
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.clk", 0), d2.ValueAt( "top.clk", 0));
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.clk", 10), d2.ValueAt( "top.clk", 10));
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.clk", 20), d2.ValueAt( "top.clk", 20));
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.data", 0), d2.ValueAt( "top.data", 0));
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.data", 10), d2.ValueAt( "top.data", 10));
    jeeves_assert_eq!( ctx, d1.ValueAt( "top.data", 20), d2.ValueAt( "top.data", 20));
});
jeeves_test!( Rube, VcdWriterSimulation, |ctx| {
    use crate::silo::useg::USeg;
    let     mut layout = Layout::New();
    let     dLatch = DLatch::New( &mut layout, "DLatch");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    let     vcdWriter = VcdWriter::New( &layout, &engine);
    let     mut vcdStr = String::new();
    vcdWriter.WriteHeader( &layout, &engine, &mut vcdStr);
    dLatch.SetEnable( &mut engine, false);
    dLatch.SetD( &mut engine, true);
    USeg::FromLen( 4).Traverse( |_| {
        engine.Drive();
        vcdWriter.DumpCycle( &engine, &mut vcdStr);
    });
    jeeves_assert!( ctx, vcdStr.contains( "$timescale 1ns $end"));
    jeeves_assert!( ctx, vcdStr.contains( "$scope module Inv $end"));
    jeeves_assert!( ctx, vcdStr.contains( "$var wire 1"));
    jeeves_assert!( ctx, vcdStr.contains( "$dumpvars"));
    jeeves_assert!( ctx, vcdStr.contains( "#1"));
    let     parsed = ParseVcd( &vcdStr);
    jeeves_assert!( ctx, parsed.is_ok());
    let     model = parsed.unwrap();
    jeeves_assert!( ctx, model._Scopes.Size() > 0);
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, Adder8ConsoleExample, Console, |ctx| {
    use std::fs;
    // 1. Build an 8-bit ripple-carry adder
    let     mut layout = Layout::New();
    let     adder = Adder::< 8>::New( &mut layout, "Adder8");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    // 2. Initialize VCD writer and write header
    let     vcd_writer = VcdWriter::New( &layout, &engine);
    let     mut vcd_str = String::new();
    vcd_writer.WriteHeader( &layout, &engine, &mut vcd_str);
    // ── Phase 1: 35 + 78 = 113 ──────────────────────────────────────────
    let     a1: u64 = 35;
    let     b1: u64 = 78;
    adder.SetA( &mut engine, a1);
    adder.SetB( &mut engine, b1);
    adder.SetCarryIn( &mut engine, false);
    let     mut settled1 = 0u32;
    let     max_cycles = 32;
    for cycle in 1..=max_cycles {
        engine.Drive();
        vcd_writer.DumpCycle( &engine, &mut vcd_str);
        let     mut any_edge = false;
        let     sz = engine.Triggers().Size();
        for t in 0..sz {
            if engine.Triggers().IsEdge( t) {
                any_edge = true;
                break;
            }
        }
        if !any_edge && settled1 == 0 {
            settled1 = cycle;
        }
    }
    let     sum1 = adder.GetSum( &engine);
    let     carry1 = engine.GetBool( adder.Carry());
    jeeves_assert_eq!( ctx, sum1, a1 + b1);
    jeeves_assert_eq!( ctx, sum1, 113);
    jeeves_assert!( ctx, !carry1);
    // ── Phase 2: 113 + 142 = 255 ─────────────────────────────────────────
    let     a2: u64 = sum1;                                            // result of phase 1
    let     b2: u64 = 142;
    adder.SetA( &mut engine, a2);
    adder.SetB( &mut engine, b2);
    adder.SetCarryIn( &mut engine, false);
    let     mut settled2 = 0u32;
    for cycle in 1..=max_cycles {
        engine.Drive();
        vcd_writer.DumpCycle( &engine, &mut vcd_str);
        let     mut any_edge = false;
        let     sz = engine.Triggers().Size();
        for t in 0..sz {
            if engine.Triggers().IsEdge( t) {
                any_edge = true;
                break;
            }
        }
        if !any_edge && settled2 == 0 {
            settled2 = cycle;
        }
    }
    let     sum2 = adder.GetSum( &engine);
    let     carry2 = engine.GetBool( adder.Carry());
    jeeves_assert_eq!( ctx, sum2, ( a2 + b2) & 0xFF);
    jeeves_assert_eq!( ctx, sum2, 255);
    jeeves_assert!( ctx, !carry2);
    // ── Dump common VCD file ─────────────────────────────────────────────
    let     vcd_dir = "out";
    let     vcd_path = "out/adder8_chained.vcd";
    let     _ = fs::create_dir_all( vcd_dir);
    let     write_res = fs::write( vcd_path, &vcd_str);
    jeeves_assert!( ctx, write_res.is_ok());
    // Verify VCD parses
    let     parsed = ParseVcd( &vcd_str);
    jeeves_assert!( ctx, parsed.is_ok());
    let     model = parsed.unwrap();
    jeeves_assert!( ctx, model._Scopes.Size() > 0);
    jeeves_assert!( ctx, model._TimeSteps.Size() > 0);
    // ── Console report ───────────────────────────────────────────────────
    jeeves_println!( ctx, "         [Rube 8-Bit Adder: Chained Addition]");
    jeeves_println!(
        ctx,
        "           ================================================="
    );
    jeeves_println!( ctx, "           Phase 1 : {} + {} = {}", a1, b1, sum1);
    jeeves_println!( ctx, "             A        : 0b{:08b} (0x{:02X})", a1, a1);
    jeeves_println!( ctx, "             B        : 0b{:08b} (0x{:02X})", b1, b1);
    jeeves_println!(
        ctx,
        "             Sum      : 0b{:08b} (0x{:02X})",
        sum1,
        sum1
    );
    jeeves_println!( ctx, "             Carry    : {}", carry1);
    jeeves_println!( ctx, "             Settled  : {} cycles", settled1);
    jeeves_println!(
        ctx,
        "           -------------------------------------------------"
    );
    jeeves_println!( ctx, "           Phase 2 : {} + {} = {}", a2, b2, sum2);
    jeeves_println!( ctx, "             A        : 0b{:08b} (0x{:02X})", a2, a2);
    jeeves_println!( ctx, "             B        : 0b{:08b} (0x{:02X})", b2, b2);
    jeeves_println!(
        ctx,
        "             Sum      : 0b{:08b} (0x{:02X})",
        sum2,
        sum2
    );
    jeeves_println!( ctx, "             Carry    : {}", carry2);
    jeeves_println!( ctx, "             Settled  : {} cycles", settled2);
    jeeves_println!(
        ctx,
        "           -------------------------------------------------"
    );
    jeeves_println!( ctx, "           VCD File    : {}", vcd_path);
    jeeves_println!( ctx, "           VCD Size    : {} bytes", vcd_str.len());
    jeeves_println!( ctx, "           VCD Scopes  : {}", model._Scopes.Size());
    jeeves_println!( ctx, "           VCD Steps   : {}", model._TimeSteps.Size());
    jeeves_println!(
        ctx,
        "           ================================================="
    );
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, Console, Console, |ctx| {
    jeeves_println!(
        ctx,
        "         [Rube Console Test: Digital Circuit Simulation Active]"
    );
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, Example, Example, |ctx| {
    let     mut layout = Layout::New();
    let     adder = Adder::< 8>::New( &mut layout, "Adder8");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    // Phase 1: 35 + 78 = 113
    adder.SetA( &mut engine, 35);
    adder.SetB( &mut engine, 78);
    engine.Settle( 32);
    jeeves_assert_eq!( ctx, adder.GetSum( &engine), 113);
    // Phase 2: 113 + 142 = 255
    adder.SetA( &mut engine, 113);
    adder.SetB( &mut engine, 142);
    engine.Settle( 32);
    jeeves_assert_eq!( ctx, adder.GetSum( &engine), 255);
});

//------------------------------------------------------------------------------------------------------------------

jeeves_test!( Rube, RubeMultiCoroParallelAffinityParity, |ctx| {
    const   NUM_MODULES: usize = 16;
    let     runSim = |parallelMode: bool| -> [u64; NUM_MODULES] {
        let     mut layout = Layout::New();
        let     inPortsDesc = [PortDesc::U32( "In")];
        let     outPortsDesc = [PortDesc::U32( "Out")];
        let     mut inPorts = [PortId::Invalid(); NUM_MODULES];
        let     mut outPorts = [PortId::Invalid(); NUM_MODULES];

        for i in 0..NUM_MODULES {
            let     modId = layout.AddCoroModule(
                "CounterAccumulator",
                ModuleId::None(),
                &inPortsDesc[..],
                &outPortsDesc[..],
                move || {
                    Coro::New( move |yielder, mut inPorts: CoroPorts| {
                        let     mut accum = ( i as u64) * 10;
                        loop {
                            let     inVal = inPorts[0usize];
                            accum += inVal + 1;
                            inPorts = yielder.Suspend( CoroPorts::Single( accum));
                        }
                    })
                },
            );
            inPorts[i] = layout.InPort( modId, 0);
            outPorts[i] = layout.OutPort( modId, 0);
        }
        layout.Freeze();
        let     mut engine = SimEngine::Create( &layout);
        if parallelMode {
            engine.WithMode( SimEngineMode::Parallel( 4));
        }

        // Run 8 cycles
        for cycle in 0..8 {
            for (i, &port) in inPorts.iter().enumerate().take(NUM_MODULES) {
                engine.Set( port, ( ( cycle * 3) + i) as u64, false, false);
            }
            engine.Drive();
        }

        let     mut results = [0u64; NUM_MODULES];
        for (i, &port) in outPorts.iter().enumerate().take(NUM_MODULES) {
            results[i] = engine.Get( port);
        }
        results
    };

    let     serialResults = runSim( false);
    let     parallelResults = runSim( true);

    for i in 0..NUM_MODULES {
        jeeves_assert_eq!( ctx, serialResults[i], parallelResults[i]);
        jeeves_assert!( ctx, serialResults[i] > 0);
    }
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Rube, ParallelFourStateConnectedWarpParity, |ctx| {
    use crate::silo::{Buff, USeg};
    let mut layout = Layout::New();
    let mut previous = PortId::Invalid();
    let gates = Buff::FromDispenser(33001, |index| {
        let op = match index % 3 {
            0 => KernelOp::Nand,
            1 => KernelOp::Or,
            _ => KernelOp::Xor,
        };
        let (_, in1, in2, out) = CreateGate2(&mut layout, "gate", ModuleId::None(), op);
        if previous.IsValid() {
            layout.Connect(previous, in1);
        }
        previous = out;
        [in1, in2, out]
    });
    layout.Freeze();
    let mut serial = SimEngine::Create(&layout);
    let mut parallel = SimEngine::Create(&layout);
    jeeves_assert!(ctx, parallel.OutputsAreDisjoint());
    parallel.WithMode(SimEngineMode::Parallel(4));
    gates.USeg().Traverse(|index| {
        let gate = gates[index];
        serial.SetBool(gate[1], index % 2 == 0);
        parallel.SetBool(gate[1], index % 2 == 0);
        let isX = index % 3 == 0;
        let isI = index % 3 == 1;
        serial.Set(gate[2], u64::from(index & 1), isX, isI);
        parallel.Set(gate[2], u64::from(index & 1), isX, isI);
    });
    USeg::FromLen(5).Traverse(|cycle| {
        serial.Set(gates[0][0], u64::from(cycle & 1), cycle == 1, cycle == 2);
        parallel.Set(gates[0][0], u64::from(cycle & 1), cycle == 1, cycle == 2);
        serial.Drive();
        parallel.Drive();
        jeeves_assert!(ctx, serial.Triggers() == parallel.Triggers());
        jeeves_assert!(ctx, serial.Triggers().PastBuff() == parallel.Triggers().PastBuff());
        jeeves_assert!(ctx, serial.Triggers().CurrentBuff() == parallel.Triggers().CurrentBuff());
        jeeves_assert!(ctx, serial.Triggers().FutureBuff() == parallel.Triggers().FutureBuff());
        jeeves_assert!(ctx, serial.Triggers().FlagsBuff() == parallel.Triggers().FlagsBuff());
    });
});

jeeves_test!( Rube, ParallelSharedOutputsPreserveSerialOrder, |ctx| {
    let mut layout = Layout::New();
    let inputs = [PortDesc::Bool("a"), PortDesc::Bool("b")];
    let outputs = [PortDesc::Bool("out")];
    let parent = layout.AddModule("parent", ModuleId::None(), &inputs[..], &outputs[..],
                                   KernelKind::Fast(KernelOp::Nand));
    let child = layout.AddModule("child", parent, &inputs[..], &outputs[..],
                                  KernelKind::Fast(KernelOp::Or));
    let a = layout.InPort(parent, 0);
    let b = layout.InPort(parent, 1);
    let out = layout.OutPort(parent, 0);
    layout.Connect(a, layout.InPort(child, 0));
    layout.Connect(b, layout.InPort(child, 1));
    layout.Connect(layout.OutPort(child, 0), out);
    layout.Freeze();
    let mut engine = SimEngine::Create(&layout);
    jeeves_assert!(ctx, !engine.OutputsAreDisjoint());
    engine.WithMode(SimEngineMode::Parallel(8));
    engine.SetBool(a, true);
    engine.SetBool(b, true);
    engine.Drive();
    jeeves_assert!(ctx, engine.GetBool(out));
});

jeeves_test!( Rube, ParallelCoroCompletionAndModeChanges, |ctx| {
    use crate::silo::{Buff, USeg};
    let mut layout = Layout::New();
    let outputs = [PortDesc::U32("a"), PortDesc::U32("b")];
    let ports = Buff::FromDispenser(7, |index| {
        let module = layout.AddCoroModule("finite", ModuleId::None(), &[][..], &outputs[..],
            move || Coro::New(move |yielder, _: CoroPorts| {
                let _ = yielder.Suspend(CoroPorts::Single(u64::from(index) + 1));
                let _ = yielder.Suspend(CoroPorts::Pair(u64::from(index) + 2, 99u64));
            }));
        [layout.OutPort(module, 0), layout.OutPort(module, 1)]
    });
    layout.Freeze();
    let budgets = [0, 1, 2, 3, 8];
    USeg::FromLen(budgets.len() as u32).Traverse(|budget| {
        let mut engine = SimEngine::Create(&layout);
        engine.WithMode(SimEngineMode::Parallel(budgets[budget as usize]));
        engine.Drive();
        ports.USeg().Traverse(|index| {
            jeeves_assert_eq!(ctx, engine.Get(ports[index][0]), u64::from(index) + 1);
            jeeves_assert_eq!(ctx, engine.Get(ports[index][1]), 0);
        });
        engine.WithMode(SimEngineMode::Serial);
        engine.Drive();
        engine.WithMode(SimEngineMode::Parallel(budgets[budget as usize]));
        engine.Drive();
        engine.Drive();
        ports.USeg().Traverse(|index| {
            jeeves_assert_eq!(ctx, engine.Get(ports[index][0]), u64::from(index) + 2);
            jeeves_assert_eq!(ctx, engine.Get(ports[index][1]), 99);
        });
    });
});

//-------------------------------------------------------------------------------------------------
// SWAR Flag Advancement Bit-Exact Parity
jeeves_test!( Rube, SwarFlagAdvancementBitExactParity, |ctx| {
    use crate::silo::Buff;
    // Scalar reference implementation
    fn scalar_advance(f: u8) -> u8 {
        ((f >> 2) & 0b0000_1111) | (f & 0b0011_0000)
    }

    // 1. Verify every possible 8-bit flag value (covering all 2-bit combinations of PAST, CURR, FUTR)
    let all_bytes: [u8; 256] = std::array::from_fn(|i| i as u8);
    let mut flags_buff = Buff::FromArr((&all_bytes[..]).into());
    AdvanceFlagsSwar(flags_buff.MutArr());
    for i in 0..256 {
        let expected = scalar_advance(all_bytes[i]);
        jeeves_assert_eq!(ctx, flags_buff[i as u32], expected);
    }

    // 2. Verify various buffer lengths covering non-multiple-of-8 tails
    for len in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 9, 13, 16, 23, 31, 33, 67] {
        let input: Vec<u8> = (0..len).map(|i| ((i * 37 + 11) % 256) as u8).collect();
        let mut buff = Buff::FromArr(input.as_slice().into());
        AdvanceFlagsSwar(buff.MutArr());
        for i in 0..len {
            let expected = scalar_advance(input[i]);
            jeeves_assert_eq!(ctx, buff[i as u32], expected);
        }
    }
});

//-------------------------------------------------------------------------------------------------
// TriggerWad HasAnyEdge Post-Advance Transition
jeeves_test!( Rube, TriggerWadHasAnyEdgePostAdvanceTransition, |ctx| {
    use crate::silo::Buff;
    let mut triggers = TriggerWad::<u64>::New(
        Buff::FromArr((&[0u64, 0, 0][..]).into()),
        Buff::FromArr((&[0u64, 0, 0][..]).into()),
        Buff::FromArr((&[0u64, 0, 0][..]).into()),
        Buff::FromArr((&[0u8, 0, 0][..]).into()),
        Buff::New(),
        Buff::New(),
    );
    // Before any changes and with all values identical, no edge exists
    jeeves_assert!(ctx, !triggers.HasAnyEdge());

    // Set future value on trigger 1
    triggers.SetFutureVal(1, 42);
    // Before AdvanceAll, _PastVals and _CurrentVals are both 0, so no edge yet
    jeeves_assert!(ctx, !triggers.HasAnyEdge());

    // AdvanceAll moves future to current, past to past: now trigger 1 has past=0, current=42
    triggers.AdvanceAll();
    jeeves_assert!(ctx, triggers.HasAnyEdge());
    jeeves_assert!(ctx, triggers.IsEdge(1));
    jeeves_assert!(ctx, !triggers.IsEdge(0));
    jeeves_assert!(ctx, !triggers.IsEdge(2));

    // AdvanceAll again without new future value: past=42, current=42 (settled)
    triggers.AdvanceAll();
    jeeves_assert!(ctx, !triggers.HasAnyEdge());

    // 4-state flag edge test: set future flag X on trigger 0
    triggers.SetFuture(0, 0, true, false);
    triggers.AdvanceAll();
    jeeves_assert!(ctx, triggers.HasAnyEdge());
    jeeves_assert!(ctx, triggers.IsEdge(0));

    // Next advance stabilizes the flag (past has X, current has X)
    triggers.AdvanceAll();
    jeeves_assert!(ctx, !triggers.HasAnyEdge());
});

//-------------------------------------------------------------------------------------------------
// VCD Parse Values Moved Without Cloning
jeeves_test!( Rube, VcdParseValuesMovedWithoutCloning, |ctx| {
    let vcd_text = r#"
$version Trellis VCD Zero-Copy Test $end
$timescale 1ns $end
$scope module top $end
$var wire 1 ! clk $end
$var wire 1 " rst $end
$var wire 8 # data $end
$upscope $end
$enddefinitions $end
$dumpvars
0!
1"
b00000000 #
$end
#10
1!
0"
#20
0!
b10101010 #
#30
1!
"#;
    let model = ParseVcd(vcd_text).expect("VCD parsing should succeed");
    jeeves_assert_eq!(ctx, model._TimeSteps.Size(), 4);
    jeeves_assert_eq!(ctx, model._TimeSteps[0]._Time, 0);
    jeeves_assert_eq!(ctx, model._TimeSteps[0]._Values.Size(), 3);
    jeeves_assert_eq!(ctx, model._TimeSteps[1]._Time, 10);
    jeeves_assert_eq!(ctx, model._TimeSteps[1]._Values.Size(), 2);
    jeeves_assert_eq!(ctx, model._TimeSteps[2]._Time, 20);
    jeeves_assert_eq!(ctx, model._TimeSteps[2]._Values.Size(), 2);
    jeeves_assert_eq!(ctx, model._TimeSteps[3]._Time, 30);
    jeeves_assert_eq!(ctx, model._TimeSteps[3]._Values.Size(), 1);
});

//-------------------------------------------------------------------------------------------------
// Parallel Drive Warp Skipping Parity
jeeves_test!( Rube, ParallelDriveWarpSkippingParity, |ctx| {
    // Build an adder topology that compiles multiple fast warps
    let mut layout = Layout::New();
    let adder1 = Adder::<16>::WithParent(&mut layout, "top.adder1", ModuleId::None());
    let adder2 = Adder::<16>::WithParent(&mut layout, "top.adder2", ModuleId::None());
    layout.Freeze();

    let mut serial_engine = SimEngine::Create(&layout);
    serial_engine.WithMode(SimEngineMode::Serial);
    let mut parallel_engine = SimEngine::Create(&layout);
    parallel_engine.WithMode(SimEngineMode::Parallel(4));

    // Drive 5 cycles with various input operands
    for cycle in 0..5u32 {
        let a_val = (cycle * 1234 + 567) as u64 & 0xFFFF;
        let b_val = (cycle * 4321 + 890) as u64 & 0xFFFF;
        adder1.SetA(&mut serial_engine, a_val);
        adder1.SetB(&mut serial_engine, b_val);
        adder2.SetA(&mut serial_engine, b_val);
        adder2.SetB(&mut serial_engine, a_val);

        adder1.SetA(&mut parallel_engine, a_val);
        adder1.SetB(&mut parallel_engine, b_val);
        adder2.SetA(&mut parallel_engine, b_val);
        adder2.SetB(&mut parallel_engine, a_val);

        serial_engine.Settle(20);
        parallel_engine.Settle(20);

        let s1_out = adder1.GetSum(&serial_engine);
        let p1_out = adder1.GetSum(&parallel_engine);
        let s2_out = adder2.GetSum(&serial_engine);
        let p2_out = adder2.GetSum(&parallel_engine);

        jeeves_assert_eq!(ctx, s1_out, p1_out);
        jeeves_assert_eq!(ctx, s2_out, p2_out);
        jeeves_assert_eq!(ctx, s1_out, (a_val + b_val) & 0xFFFF);
    }
});

//-------------------------------------------------------------------------------------------------
// CircuitXplr trait implementation on Rube modules and netlist connections
jeeves_test!( Rube, CircuitXplrNetlistAndModuleHierarchy, |ctx| {
    use crate::fenst::xplr::{CircuitXplr, PortDirection, Xplr};

    let mut layout = Layout::New();
    let adder = FullAdder::New(&mut layout, "adder");

    // 1. Root module (adder) implements CircuitXplr
    let circuit = layout.AsCircuit(adder.Id());
    jeeves_assert_eq!(ctx, circuit.Name(), "adder");
    jeeves_assert_eq!(ctx, circuit.ComponentType(), "Module");
    jeeves_assert!(ctx, circuit.Circuit().is_some());

    // Boundary ports: 3 in (a, b, cin), 2 out (sum, carry)
    let ports = circuit.Ports();
    jeeves_assert_eq!(ctx, ports.len(), 5);
    let in_ports: Vec<_> = ports.iter().filter(|p| p.direction == PortDirection::In).collect();
    let out_ports: Vec<_> = ports.iter().filter(|p| p.direction == PortDirection::Out).collect();
    jeeves_assert_eq!(ctx, in_ports.len(), 3);
    jeeves_assert_eq!(ctx, out_ports.len(), 2);
    jeeves_assert!(ctx, in_ports.iter().any(|p| p.name == "a"));
    jeeves_assert!(ctx, in_ports.iter().any(|p| p.name == "b"));
    jeeves_assert!(ctx, in_ports.iter().any(|p| p.name == "cin"));
    jeeves_assert!(ctx, out_ports.iter().any(|p| p.name == "sum"));
    jeeves_assert!(ctx, out_ports.iter().any(|p| p.name == "carry"));

    // Submodules: HA1, HA2, Or
    let subs = circuit.Submodules();
    jeeves_assert_eq!(ctx, subs.len(), 3);
    jeeves_assert!(ctx, subs.iter().any(|m| m.Name() == "HA1"));
    jeeves_assert!(ctx, subs.iter().any(|m| m.Name() == "HA2"));
    jeeves_assert!(ctx, subs.iter().any(|m| m.Name() == "Or"));

    // Wires between root pins and submodules
    let wires = circuit.Wires();
    jeeves_assert!(ctx, wires.len() >= 8);
    // e.g. adder.a -> HA1.a
    jeeves_assert!(ctx, wires.iter().any(|w| w.driver_module == "adder" && w.driver_port == "a" && w.sink_module == "HA1"));
    // e.g. HA1.sum -> HA2.a
    jeeves_assert!(ctx, wires.iter().any(|w| w.driver_module == "HA1" && w.driver_port == "sum" && w.sink_module == "HA2"));
    // e.g. HA2.sum -> adder.sum
    jeeves_assert!(ctx, wires.iter().any(|w| w.driver_module == "HA2" && w.driver_port == "sum" && w.sink_module == "adder"));

    // 2. Leaf gate module (OrGate)
    let or_id = layout.Children(adder.Id())[2];
    let or_circuit = layout.AsCircuit(or_id);
    jeeves_assert_eq!(ctx, or_circuit.Name(), "Or");
    jeeves_assert_eq!(ctx, or_circuit.ComponentType(), "OR");
    jeeves_assert_eq!(ctx, or_circuit.Submodules().len(), 0);
    jeeves_assert_eq!(ctx, or_circuit.Wires().len(), 0);
    jeeves_assert_eq!(ctx, or_circuit.Ports().len(), 3); // 2 in, 1 out
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Rube, RubeModuleCaskPresentation, |ctx| {
    use crate::rube::scene;
    use crate::rube::{FullAdder, Layout, ModuleId};
    use crate::silo::{IArr, USeg};
    use std::sync::atomic::AtomicBool;

    let mut layout  = Layout::New();
    let adder       = FullAdder::New( &mut layout, "adder");
    let before      = scene::Scene( &layout, adder.Id(), &AtomicBool::new( false)).unwrap();
    layout.Freeze();
    let mut root    = ModuleId::None();
    layout.TraverseModules( |module, depth, _| {
        if depth == 0
        {
            root = module.Id();
        }
        return true;
    });
    let mut scene   = scene::Scene( &layout, root, &AtomicBool::new( false)).unwrap();
    jeeves_assert_eq!( ctx, scene.Nodes().Size(), layout.Modules().Size());
    jeeves_assert_eq!( ctx, scene.MaxDepth(), 3);
    jeeves_assert!( ctx, scene.Nodes()[0].Name().starts_with( "adder\nModule | 3 in | 2 out"));
    let nodes       = scene.Nodes();
    let oldNodes    = before.Nodes();
    nodes.USeg().Traverse( |index| {
        jeeves_assert_eq!( ctx, nodes[index].Name(), oldNodes[index].Name());
        jeeves_assert_eq!( ctx, nodes[index].Parent(), oldNodes[index].Parent());
        jeeves_assert_eq!( ctx, nodes[index].Height(), oldNodes[index].Height());
    });
    scene.Layout( &AtomicBool::new( false), |name| [name.len() as f32 * 7.0, 40.0]).unwrap();
    scene.Nodes().Traverse( |node| {
        if node.Parent() == u32::MAX
        {
            return;
        }
        let parent  = &scene.Nodes()[node.Parent()];
        USeg::FromLen( 3).Traverse( |axis| {
            let axis    = axis as usize;
            jeeves_assert!( ctx, node.Origin()[axis] >= parent.Origin()[axis]);
            jeeves_assert!( ctx, node.Origin()[axis] + node.Size()[axis]
                                <= parent.Origin()[axis] + parent.Size()[axis] + 0.001);
        });
    });
});

//-------------------------------------------------------------------------------------------------
jeeves_test!( Rube, RubeCircuitClassicalSchematicWithWiresAndModules, |ctx| {
    use crate::fenst::cask::CaskRenderCommand;
    use crate::fenst::cask2d::Cask2dColorScheme;
    use crate::rube::scene;
    use crate::rube::{FullAdder, Layout};
    use crate::silo::IArr;
    use std::sync::atomic::AtomicBool;

    let mut layout  = Layout::New();
    let adder       = FullAdder::New( &mut layout, "adder");
    let colors      = Cask2dColorScheme::default();

    // 1. Classical 2D Circuit Schematic
    let schematic   = scene::CircuitSchematic( &layout, adder.Id(), colors);

    // Root canvas + 3 submodules (HA1, HA2, Or) = 4 nodes
    jeeves_assert_eq!( ctx, schematic.NodeCount(), 4);
    jeeves_assert_eq!( ctx, schematic.Nodes()[0].Name(), "adder");

    // Classical topological column staging: HA1 (col 0) < HA2 (col 1) < Or (col 2)
    let ha1_node    = schematic.Nodes().iter().find( |n| n.Name().contains( "HA1")).unwrap();
    let ha2_node    = schematic.Nodes().iter().find( |n| n.Name().contains( "HA2")).unwrap();
    let or_node     = schematic.Nodes().iter().find( |n| n.Name().contains( "Or")).unwrap();

    jeeves_assert!( ctx, ha1_node.Bounds().x < ha2_node.Bounds().x, "HA1 must be placed to the left of HA2");
    jeeves_assert!( ctx, ha2_node.Bounds().x < or_node.Bounds().x, "HA2 must be placed to the left of OrGate");

    // Check wires and junction dots
    let mut line_count = 0;
    let mut dot_count = 0;
    for cmd in schematic.Commands()
    {
        match cmd
        {
            CaskRenderCommand::Line { .. } => line_count += 1,
            CaskRenderCommand::Rectangle { corner_radius, bounds, .. }
                if *corner_radius == 3.0 && bounds.width == 6.0 =>
            {
                dot_count += 1;
            }
            _ => {}
        }
    }
    // FullAdder has at least 8 net connections routed via Manhattan lines
    jeeves_assert!( ctx, line_count >= 8, "Expected orthogonal Manhattan wire lines");
    // Wires fan out (e.g. adder inputs), generating junction dots
    jeeves_assert!( ctx, dot_count >= 1, "Expected junction dots at fanout branches");

    // 2. 3D Circuit Hierarchy with Wires
    let circuit_scene = scene::CircuitScene( &layout, adder.Id(), &AtomicBool::new( false)).unwrap();
    jeeves_assert!( ctx, circuit_scene.Nodes().Size() > layout.Modules().Size(), "Circuit scene must include ports and wires in hierarchy");
    let mut found_wire = false;
    let mut found_port = false;
    circuit_scene.Nodes().Traverse( |node| {
        if node.Name().starts_with( "Wire")
        {
            found_wire = true;
        }
        if node.Name().starts_with( "Port:")
        {
            found_port = true;
        }
    });
    jeeves_assert!( ctx, found_wire, "Circuit scene should contain wire nodes");
    jeeves_assert!( ctx, found_port, "Circuit scene should contain port nodes");
});

//-------------------------------------------------------------------------------------------------
// XplrExample registrations for Rube circuits
jeeves_test!( Rube, FullAdderExample, XplrExample, |_ctx| {
    use crate::fenst::Xplr;
    let mut layout = Layout::New();
    let adder = FullAdder::New(&mut layout, "FullAdder");
    Ok(Box::new(layout.IntoCircuitWithPath(adder.Id(), "example://Rube/FullAdderExample")) as Box<dyn Xplr + Send>)
});

jeeves_test!( Rube, Adder8Example, XplrExample, |ctx| {
    use crate::fenst::Xplr;
    let mut layout = Layout::New();
    let adder = Adder::<8>::New(&mut layout, "Adder8");
    layout.Freeze();
    let     mut engine = SimEngine::Create( &layout);
    adder.SetA( &mut engine, 255);
    adder.SetB( &mut engine, 1);
    adder.SetCarryIn( &mut engine, false);
    engine.Settle( 32);
    jeeves_assert_eq!( ctx, adder.GetSum( &engine), 0);
    jeeves_assert!( ctx, engine.GetBool( adder.Carry()));
    let     id = layout.FindModule( "Adder8").ok_or_else( || "Frozen adder is missing".to_string())?;
    return Ok( Box::new( layout.IntoCircuitWithPath( id, "example://Rube/Adder8Example")) as Box<dyn Xplr + Send>);
});

//-------------------------------------------------------------------------------------------------
// Test: DaddaMultiplier4x4
//
// Topology:
//   Structural 4x4 Dadda Multiplier with 16 AND gates (partial products),
//   2-stage reduction tree (Half & Full Adders), and a final Carry Propagate Adder.
// Verification:
//   Simulates with SimEngine across key values (0, 1, 3x5, 7x9, 15x15) and an exhaustive
//   256-case sweep across all 4-bit unsigned multiplicands [0..15] x [0..15].
//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, DaddaMultiplier4x4, XplrExample, |ctx| {
    use crate::fenst::rube_resource::{BuildDadda, DADDA_EXAMPLE_URI};
    use crate::fenst::Xplr;
    use crate::silo::USeg;

    let     (layout, mult) = BuildDadda();

    // 1. Structural Checks: 28 submodule instances (16 AND + 4 HA + 8 FA)
    let     multId = layout.Port( mult.InA( 0)).Owner();
    jeeves_assert_eq!( ctx, layout.Children( multId).Size(), 28);

    let     mut engine = SimEngine::Create( &layout);

    // 2. Corner Cases
    // 0 x 0 = 0
    mult.SetA( &mut engine, 0);
    mult.SetB( &mut engine, 0);
    engine.Settle( 20);
    jeeves_assert_eq!( ctx, mult.GetProduct( &engine), 0);

    // 1 x 1 = 1
    mult.SetA( &mut engine, 1);
    mult.SetB( &mut engine, 1);
    engine.Settle( 20);
    jeeves_assert_eq!( ctx, mult.GetProduct( &engine), 1);

    // 3 x 5 = 15
    mult.SetA( &mut engine, 3);
    mult.SetB( &mut engine, 5);
    engine.Settle( 20);
    jeeves_assert_eq!( ctx, mult.GetProduct( &engine), 15);

    // 7 x 9 = 63
    mult.SetA( &mut engine, 7);
    mult.SetB( &mut engine, 9);
    engine.Settle( 20);
    jeeves_assert_eq!( ctx, mult.GetProduct( &engine), 63);

    // 15 x 15 = 225
    mult.SetA( &mut engine, 15);
    mult.SetB( &mut engine, 15);
    engine.Settle( 20);
    jeeves_assert_eq!( ctx, mult.GetProduct( &engine), 225);

    // 3. Exhaustive Verification: all 256 combinations A in 0..=15, B in 0..=15
    USeg::FromLen( 16).Traverse( |a| {
        USeg::FromLen( 16).Traverse( |b| {
            mult.SetA( &mut engine, a as u8);
            mult.SetB( &mut engine, b as u8);
            engine.Settle( 20);
            let     expected = ( a * b) as u8;
            let     actual = mult.GetProduct( &engine);
            jeeves_assert_eq!( ctx, actual, expected);
        });
    });

    Ok( Box::new( layout.IntoCircuitWithPath( multId, DADDA_EXAMPLE_URI)) as Box< dyn Xplr + Send>)
});

//-------------------------------------------------------------------------------------------------
// Test: ConfiguredWorkerSettings
//
// Verification:
//   Validates SimEngine global and per-engine worker budget configuration,
//   auto-detection of available parallelism, and resolution of Parallel(0) mode.
//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, ConfiguredWorkerSettings, |ctx| {
    // 1. Initial / default state
    let avail = SimEngine::AvailableWorkers();
    jeeves_assert!( ctx, avail >= 1);
    jeeves_assert_eq!( ctx, SimEngine::ConfiguredWorkers(), avail);

    // 2. Custom configuration
    SimEngine::SetConfiguredWorkers( 6);
    jeeves_assert_eq!( ctx, SimEngine::ConfiguredWorkers(), 6);

    let mut layout = Layout::New();
    let _fa = FullAdder::New( &mut layout, "FA");
    layout.Freeze();

    // 3. Engine created with configured mode adopts Parallel(6)
    let engine = SimEngine::CreateWithConfiguredMode( &layout);
    jeeves_assert_eq!( ctx, engine.WorkerCount(), 6);
    jeeves_assert_eq!( ctx, engine.Mode(), SimEngineMode::Parallel( 6));

    // 4. Parallel(0) resolves to ConfiguredWorkers()
    let mut engine2 = SimEngine::Create( &layout);
    jeeves_assert_eq!( ctx, engine2.WorkerCount(), 1);
    engine2.WithMode( SimEngineMode::Parallel( 0));
    jeeves_assert_eq!( ctx, engine2.WorkerCount(), 6);

    // 5. Reset to auto
    SimEngine::SetConfiguredWorkers( 0);
    jeeves_assert_eq!( ctx, SimEngine::ConfiguredWorkers(), avail);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, VerilogExportHalfAdder, |ctx| {
    use crate::rube::{HalfAdder, Layout};

    let mut layout = Layout::New();
    let ha = HalfAdder::New(&mut layout, "HalfAdder");
    let verilog = layout.ToVerilog(ha.Id());

    jeeves_assert!(ctx, verilog.contains("module HalfAdder ("));
    jeeves_assert!(ctx, verilog.contains("input a"));
    jeeves_assert!(ctx, verilog.contains("input b"));
    jeeves_assert!(ctx, verilog.contains("output sum"));
    jeeves_assert!(ctx, verilog.contains("output carry"));
    jeeves_assert!(ctx, verilog.contains("xor Xor(sum, a, b);"));
    jeeves_assert!(ctx, verilog.contains("and And(carry, a, b);"));
    jeeves_assert!(ctx, verilog.contains("endmodule"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, VerilogExportFullAdderHierarchy, |ctx| {
    use crate::rube::{FullAdder, Layout};

    let mut layout = Layout::New();
    let fa = FullAdder::New(&mut layout, "FullAdder");
    let verilog = layout.ToVerilog(fa.Id());

    // Both HalfAdder and FullAdder modules are emitted
    jeeves_assert!(ctx, verilog.contains("module HalfAdder ("));
    jeeves_assert!(ctx, verilog.contains("module FullAdder ("));

    // FullAdder port declarations
    jeeves_assert!(ctx, verilog.contains("input a"));
    jeeves_assert!(ctx, verilog.contains("input b"));
    jeeves_assert!(ctx, verilog.contains("input cin"));
    jeeves_assert!(ctx, verilog.contains("output sum"));
    jeeves_assert!(ctx, verilog.contains("output carry"));

    // Submodule instances with named port bindings
    jeeves_assert!(ctx, verilog.contains("HalfAdder HA1 ("));
    jeeves_assert!(ctx, verilog.contains(".a(a)"));
    jeeves_assert!(ctx, verilog.contains(".b(b)"));
    jeeves_assert!(ctx, verilog.contains("HalfAdder HA2 ("));
    jeeves_assert!(ctx, verilog.contains("or Or("));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, VerilogExportAdder8AndEscapedIdentifiers, |ctx| {
    use crate::rube::{Adder, Layout};
    use crate::rube::verilog::sanitize_identifier;

    let mut layout = Layout::New();
    let adder8 = Adder::<8>::New(&mut layout, "adder8");
    let verilog = layout.ToVerilog(adder8.Id());

    jeeves_assert!(ctx, verilog.contains("module HalfAdder ("));
    jeeves_assert!(ctx, verilog.contains("module FullAdder ("));
    jeeves_assert!(ctx, verilog.contains("module Adder8 ("));
    jeeves_assert!(ctx, verilog.contains("input a0"));
    jeeves_assert!(ctx, verilog.contains("input b0"));
    jeeves_assert!(ctx, verilog.contains("output sum0"));
    jeeves_assert!(ctx, verilog.contains("output carry"));

    // Identifier sanitization & reserved keyword tests
    jeeves_assert_eq!(ctx, sanitize_identifier("valid_name"), "valid_name");
    jeeves_assert_eq!(ctx, sanitize_identifier("module"), "\\module ");
    jeeves_assert_eq!(ctx, sanitize_identifier("wire"), "\\wire ");
    jeeves_assert_eq!(ctx, sanitize_identifier("123bus"), "\\123bus ");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigBuilderBasicLogicAndConstantFolding, |ctx| {
    use crate::rube::aiger::{Aig, AigBuilder};

    let mut builder = AigBuilder::New();
    let a = builder.AddInput("a");
    let b = builder.AddInput("b");
    jeeves_assert_eq!(ctx, a, 2);
    jeeves_assert_eq!(ctx, b, 4);

    // Constant folding verification
    jeeves_assert_eq!(ctx, builder.AddAnd(a, 0), 0);
    jeeves_assert_eq!(ctx, builder.AddAnd(a, 1), a);
    jeeves_assert_eq!(ctx, builder.AddAnd(a, a), a);
    jeeves_assert_eq!(ctx, builder.AddAnd(a, a ^ 1), 0);

    // Logic gate lowering
    let and_gate = builder.AddAnd(a, b);
    let or_gate = builder.AddOr(a, b);
    let xor_gate = builder.AddXor(a, b);
    let not_a = builder.AddNot(a);

    builder.AddOutput(and_gate, "and_out");
    builder.AddOutput(or_gate, "or_out");
    builder.AddOutput(xor_gate, "xor_out");
    builder.AddOutput(not_a, "not_out");

    let l = builder.AddLatch("state_reg", xor_gate, 0);
    jeeves_assert!(ctx, l > 0);
    builder.AddComment("Benchmark logic circuit");

    let aig = builder.Build();
    jeeves_assert_eq!(ctx, aig.InputCount(), 2);
    jeeves_assert_eq!(ctx, aig.OutputCount(), 4);
    jeeves_assert_eq!(ctx, aig.LatchCount(), 1);
    jeeves_assert!(ctx, aig.AndCount() >= 3);

    // ASCII round-trip
    let ascii = aig.ToAscii();
    jeeves_assert!(ctx, ascii.starts_with("aag "));
    let parsed = Aig::FromAscii(&ascii).unwrap();
    jeeves_assert_eq!(ctx, parsed.InputCount(), aig.InputCount());
    jeeves_assert_eq!(ctx, parsed.OutputCount(), aig.OutputCount());
    jeeves_assert_eq!(ctx, parsed.LatchCount(), aig.LatchCount());
    jeeves_assert_eq!(ctx, parsed.AndCount(), aig.AndCount());

    // Binary round-trip
    let binary = aig.ToBinary();
    jeeves_assert!(ctx, binary.Size() > 0);
    let parsed_bin = Aig::FromBinary(binary.Arr().into()).unwrap();
    jeeves_assert_eq!(ctx, parsed_bin.InputCount(), aig.InputCount());
    jeeves_assert_eq!(ctx, parsed_bin.OutputCount(), aig.OutputCount());
    jeeves_assert_eq!(ctx, parsed_bin.LatchCount(), aig.LatchCount());
    jeeves_assert_eq!(ctx, parsed_bin.AndCount(), aig.AndCount());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigLowerFromLayoutHalfAdder, |ctx| {
    use crate::rube::{HalfAdder, Layout};
    use crate::rube::aiger::Aig;

    let mut layout = Layout::New();
    let ha = HalfAdder::New(&mut layout, "HalfAdder");
    let aig = Aig::FromLayout(&layout, ha.Id()).unwrap();

    jeeves_assert_eq!(ctx, aig.InputCount(), 2);
    jeeves_assert_eq!(ctx, aig.OutputCount(), 2);
    jeeves_assert!(ctx, aig.AndCount() >= 2);

    let ascii = aig.ToAscii();
    jeeves_assert!(ctx, ascii.contains("i0 a"));
    jeeves_assert!(ctx, ascii.contains("i1 b"));
    jeeves_assert!(ctx, ascii.contains("o0 sum"));
    jeeves_assert!(ctx, ascii.contains("o1 carry"));

    let parsed = Aig::FromAscii(&ascii).unwrap();
    jeeves_assert_eq!(ctx, parsed.MaxVar(), aig.MaxVar());
    jeeves_assert_eq!(ctx, parsed.AndCount(), aig.AndCount());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigLowerFromLayoutFullAdderAndRoundTrip, |ctx| {
    use crate::rube::{FullAdder, Layout};
    use crate::rube::aiger::Aig;

    let mut layout = Layout::New();
    let fa = FullAdder::New(&mut layout, "FullAdder");
    let aig = Aig::FromLayout(&layout, fa.Id()).unwrap();

    jeeves_assert_eq!(ctx, aig.InputCount(), 3); // a, b, cin
    jeeves_assert_eq!(ctx, aig.OutputCount(), 2); // sum, carry
    jeeves_assert!(ctx, aig.AndCount() >= 5);

    let ascii = aig.ToAscii();
    jeeves_assert!(ctx, ascii.contains("i0 a"));
    jeeves_assert!(ctx, ascii.contains("i1 b"));
    jeeves_assert!(ctx, ascii.contains("i2 cin"));
    jeeves_assert!(ctx, ascii.contains("o0 sum"));
    jeeves_assert!(ctx, ascii.contains("o1 carry"));

    let binary = aig.ToBinary();
    let parsed_bin = Aig::FromBinary(binary.Arr().into()).unwrap();
    jeeves_assert_eq!(ctx, parsed_bin.InputCount(), 3);
    jeeves_assert_eq!(ctx, parsed_bin.OutputCount(), 2);
    jeeves_assert_eq!(ctx, parsed_bin.AndCount(), aig.AndCount());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigMiterAndCecEquivalence, |ctx| {
    use crate::rube::{ Aig, AigBuilder, CecResult, CheckEquivalence, CreateMiter, EvaluateAig, FullAdder, Layout, ParseAiger, ParseAigerBinary };

    // 1. Build FullAdder from Layout
    let     mut layout = Layout::New();
    let     fa = FullAdder::New( &mut layout, "FullAdder");
    let     aig1 = Aig::FromLayout( &layout, fa.Id()).unwrap();

    // 2. Build equivalent FullAdder directly with AigBuilder
    let     mut builder = AigBuilder::New();
    let     inA = builder.AddInput( "a");
    let     inB = builder.AddInput( "b");
    let     inCin = builder.AddInput( "cin");

    let     s1 = builder.AddXor( inA, inB);
    let     sum = builder.AddXor( s1, inCin);
    let     c1 = builder.AddAnd( inA, inB);
    let     c2 = builder.AddAnd( s1, inCin);
    let     cout = builder.AddOr( c1, c2);

    builder.AddOutput( sum, "sum");
    builder.AddOutput( cout, "carry");
    let     aig2 = builder.Build();

    // Verify ASCII and Binary ParseAiger helpers
    let     asciiStr = aig1.ToAscii();
    let     parsedAscii = ParseAiger( &asciiStr).unwrap();
    jeeves_assert_eq!( ctx, parsedAscii.InputCount(), 3);
    jeeves_assert_eq!( ctx, parsedAscii.OutputCount(), 2);

    let     binBytes = aig1.ToBinary();
    let     parsedBin = ParseAigerBinary( binBytes.Arr().into()).unwrap();
    jeeves_assert_eq!( ctx, parsedBin.InputCount(), 3);
    jeeves_assert_eq!( ctx, parsedBin.OutputCount(), 2);

    // Verify Miter construction
    let     miter = CreateMiter( &aig1, &aig2).unwrap();
    jeeves_assert_eq!( ctx, miter.InputCount(), 3);
    jeeves_assert_eq!( ctx, miter.OutputCount(), 1);

    // Formal Combinational Equivalence Checking (CEC)
    let     cecRes = CheckEquivalence( &aig1, &aig2).unwrap();
    jeeves_assert_eq!( ctx, cecRes, CecResult::Equivalent);

    // 3. Build a buggy circuit (mutated logic: carry uses AND instead of OR)
    let     mut bugBuilder = AigBuilder::New();
    let     bA = bugBuilder.AddInput( "a");
    let     bB = bugBuilder.AddInput( "b");
    let     bCin = bugBuilder.AddInput( "cin");

    let     bs1 = bugBuilder.AddXor( bA, bB);
    let     bSum = bugBuilder.AddXor( bs1, bCin);
    let     bc1 = bugBuilder.AddAnd( bA, bB);
    let     bc2 = bugBuilder.AddAnd( bs1, bCin);
    let     bCoutBug = bugBuilder.AddAnd( bc1, bc2); // Bug: AND instead of OR!

    bugBuilder.AddOutput( bSum, "sum");
    bugBuilder.AddOutput( bCoutBug, "carry");
    let     buggyAig = bugBuilder.Build();

    let     bugCecRes = CheckEquivalence( &aig1, &buggyAig).unwrap();
    match bugCecRes
    {
        CecResult::Counterexample( ceInputs ) => {
            jeeves_assert_eq!( ctx, ceInputs.Size(), 3);
            let     out1 = EvaluateAig( &aig1, ceInputs.Arr().into());
            let     out2 = EvaluateAig( &buggyAig, ceInputs.Arr().into());
            // Outputs must disagree on this counterexample!
            jeeves_assert!( ctx, out1[0] != out2[0] || out1[1] != out2[1]);
        }
        CecResult::Equivalent => {
            panic!( "Buggy circuit falsely flagged as equivalent!");
        }
    }
});

jeeves_test!( Rube, AigSparseMiterValidation, |ctx| {
    use crate::rube::aiger::{ AigSatAdapter, CheckEquivalenceWithLimits };
    use crate::silo::{ Arr, IArr };

    let     sparse = ParseAiger( "aag 2 1 0 1 0\n4\n4\n").unwrap();
    let     dense = ParseAiger( "aag 1 1 0 1 0\n2\n2\n").unwrap();
    let     zero = ParseAiger( "aag 1 1 0 1 0\n2\n0\n").unwrap();
    Arr::from( &[ ( &sparse, &zero), ( &zero, &sparse)]).Traverse( |&( a, b)| {
        let     miter = CreateMiter( a, b).unwrap();
        jeeves_assert!( ctx, EvaluateAig( &miter, &[true])[0]);
        let     CecResult::Counterexample( bits) = CheckEquivalence( a, b).unwrap() else {
            panic!( "Identity and zero must differ");
        };
        jeeves_assert_eq!( ctx, bits.Size(), 1);
        jeeves_assert!( ctx, bits[0]);
    });
    jeeves_assert_eq!( ctx, CheckEquivalence( &sparse, &dense).unwrap(), CecResult::Equivalent);
    jeeves_assert_eq!( ctx, CheckEquivalence( &dense, &sparse).unwrap(), CecResult::Equivalent);
    let     reordered = ParseAiger( "aag 9 2 0 2 1\n8\n2\n19\n3\n18 8 2\n").unwrap();
    let     normal = ParseAiger( "aag 3 2 0 2 1\n2\n4\n7\n5\n6 2 4\n").unwrap();
    jeeves_assert_eq!( ctx, CheckEquivalence( &reordered, &normal).unwrap(), CecResult::Equivalent);
    Arr::from( &["aag 2 1 0 1 0\n2\n4\n", "aag 2 1 1 1 0\n2\n4 2\n4\n"]).Traverse( |&source| {
        let     bad = ParseAiger( source).unwrap();
        jeeves_assert!( ctx, CreateMiter( &bad, &zero).is_err());
        jeeves_assert!( ctx, CheckEquivalence( &zero, &bad).is_err());
        jeeves_assert!( ctx, CheckEquivalenceWithLimits( &bad, &zero, &Default::default()).is_err());
        jeeves_assert!( ctx, AigSatAdapter::PrepareOutput( &bad, 0).is_err());
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigSatRejectsInvalidDefinitions, |ctx| {
    use crate::silo::{ Arr, IArr };
    use crate::rube::{ ParseAiger, aiger::AigSatAdapter };

    let     invalidGraphs = [
        "aag 2 1 0 1 0\n2\n4\n",
        "aag 3 1 0 1 1\n2\n6\n6 2 4\n",
        "aag 2 1 0 1 1\n2\n4\n4 4 2\n",
        "aag 3 1 0 1 2\n2\n6\n4 6 2\n6 2 2\n",
        "aag 1 2 0 1 0\n2\n2\n2\n",
        "aag 1 1 0 1 1\n2\n2\n2 2 2\n",
        "aag 1 1 0 1 0\n3\n2\n",
        "aag 2 1 0 1 1\n2\n4\n5 2 2\n",
    ];
    Arr::from( &invalidGraphs).Traverse( |text| {
        let     aig = ParseAiger( text).unwrap();
        jeeves_assert!( ctx, AigSatAdapter::PrepareOutput( &aig, 0).is_err());
    });
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, Adder4FixedWidthEquivalenceAndFaultDetection, |ctx| {
    use crate::rube::{ Aig, AigBuilder, CecResult, CheckEquivalence, EvaluateAig, Layout, adder::Adder };
    use crate::silo::USeg;

    // 1. Build Adder<4> from Layout -> AIG, and an independent 4-bit ripple-carry AIG with cin=0
    let     mut layout = Layout::New();
    let     adder4 = Adder::< 4>::New( &mut layout, "adder4");
    let     layoutAig = Aig::FromLayout( &layout, adder4.Id()).unwrap();

    // Verify all 256 operand pairs (a in 0..16, b in 0..16, cin = false) match (a + b) % 16
    USeg::FromLen( 16).Traverse( |a| {
        USeg::FromLen( 16).Traverse( |b| {
            let     inputs = [
                ( a & 1) != 0, ( a & 2) != 0, ( a & 4) != 0, ( a & 8) != 0,
                ( b & 1) != 0, ( b & 2) != 0, ( b & 4) != 0, ( b & 8) != 0,
                false,
            ];
            let     outs = EvaluateAig( &layoutAig, &inputs);
            let     got = ( outs[0] as u32)
                | ( ( outs[1] as u32) << 1)
                | ( ( outs[2] as u32) << 2)
                | ( ( outs[3] as u32) << 3);
            jeeves_assert_eq!( ctx, got, ( a + b) & 0xF);
        });
    });

    // 2. Build an independent 4-bit ripple-carry AIG (with explicit cin input to match layoutAig's 9 inputs,
    //    plus a faulty copy where bit-1 carry is dropped) and verify CEC.
    let     buildRipple = |faultyCarry: bool| -> Aig {
        let     mut b = AigBuilder::New();
        let     a0 = b.AddInput( "a0");
        let     a1 = b.AddInput( "a1");
        let     a2 = b.AddInput( "a2");
        let     a3 = b.AddInput( "a3");
        let     b0 = b.AddInput( "b0");
        let     b1 = b.AddInput( "b1");
        let     b2 = b.AddInput( "b2");
        let     b3 = b.AddInput( "b3");
        let     cin = b.AddInput( "cin");

        let     fullAdd = |builder: &mut AigBuilder, x: u32, y: u32, c: u32| -> ( u32, u32) {
            let     s1 = builder.AddXor( x, y);
            let     sum = builder.AddXor( s1, c);
            let     c1 = builder.AddAnd( x, y);
            let     c2 = builder.AddAnd( s1, c);
            let     cout = builder.AddOr( c1, c2);
            return ( sum, cout);
        };

        let     ( s0, c0) = fullAdd( &mut b, a0, b0, cin);
        let     ( s1, c1_raw) = fullAdd( &mut b, a1, b1, c0);
        let     c1 = if faultyCarry { 0 } else { c1_raw };
        let     ( s2, c2) = fullAdd( &mut b, a2, b2, c1);
        let     ( s3, c3) = fullAdd( &mut b, a3, b3, c2);
        b.AddOutput( s0, "sum0");
        b.AddOutput( s1, "sum1");
        b.AddOutput( s2, "sum2");
        b.AddOutput( s3, "sum3");
        b.AddOutput( c3, "carry");
        return b.Build();
    };

    let     refAig = buildRipple( false);
    jeeves_assert_eq!( ctx, CheckEquivalence( &layoutAig, &refAig).unwrap(), CecResult::Equivalent);

    let     faultyAig = buildRipple( true);
    match CheckEquivalence( &layoutAig, &faultyAig).unwrap()
    {
        CecResult::Counterexample( ce) =>
        {
            jeeves_assert_eq!( ctx, ce.Size(), 9);
            let     o1 = EvaluateAig( &layoutAig, ce.Arr().into());
            let     o2 = EvaluateAig( &faultyAig, ce.Arr().into());
            jeeves_assert!( ctx, o1[0] != o2[0] || o1[1] != o2[1] || o1[2] != o2[2] || o1[3] != o2[3] || o1[4] != o2[4]);
        }
        CecResult::Equivalent => panic!( "Faulty 4-bit adder must produce a counterexample"),
    }
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, AigSatAdapterAndLargeEquivalence, |ctx| {
    use crate::metron::{ SatLimits, SatResult, SatWorkspace };
    use crate::rube::{
        AigBuilder, CecResult, CheckEquivalence, EvaluateAig,
        ParseAiger, aiger::{ AigSatAdapter, CheckEquivalenceWithLimits },
    };

    // 1. Constant-true miter returns a full-length counterexample vector (1 false per input)
    let     mut bZero = AigBuilder::New();
    let     _z0 = bZero.AddInput( "x0");
    let     _z1 = bZero.AddInput( "x1");
    let     _z2 = bZero.AddInput( "x2");
    bZero.AddOutput( 0, "out");
    let     aigZero = bZero.Build();

    let     mut bOne = AigBuilder::New();
    let     _o0 = bOne.AddInput( "x0");
    let     _o1 = bOne.AddInput( "x1");
    let     _o2 = bOne.AddInput( "x2");
    bOne.AddOutput( 1, "out");
    let     aigOne = bOne.Build();

    match CheckEquivalence( &aigZero, &aigOne).unwrap()
    {
        CecResult::Counterexample( ce) =>
        {
            jeeves_assert_eq!( ctx, ce.Size(), 3);
            let     out0 = EvaluateAig( &aigZero, ce.Arr().into());
            let     out1 = EvaluateAig( &aigOne, ce.Arr().into());
            jeeves_assert!( ctx, out0[0] != out1[0]);
        }
        CecResult::Equivalent => panic!( "Constant 0 vs 1 must return a counterexample"),
    }

    // 2. Sparse input IDs from ASCII AIGER & direct AigSatAdapter satisfiable witness
    let     sparseAscii = "aag 5 2 0 1 1\n2\n6\n10\n10 2 6\n";
    let     sparseAig = ParseAiger( sparseAscii).unwrap();
    let     sparseSat = AigSatAdapter::PrepareOutput( &sparseAig, 0).unwrap();
    let     mut ws = SatWorkspace::New();
    match ws.Solve( sparseSat.Problem(), &SatLimits::default())
    {
        SatResult::Sat( model) =>
        {
            let     inputs = sparseSat.DecodeInputs( model.Arr());
            jeeves_assert_eq!( ctx, inputs.Size(), 2);
            let     eval = EvaluateAig( &sparseAig, inputs.Arr().into());
            jeeves_assert!( ctx, eval[0]);
        }
        other => panic!( "Expected Sat for sparse AIGER AND gate, got {:?}", other),
    }

    // 3. 17-input equivalent circuit forcing formal SAT fallback (a vs (a & b) | (a & !b))
    let     mut b17_1 = AigBuilder::New();
    let     mut b17_2 = AigBuilder::New();
    let     mut in1_0 = 0u32;
    let     mut in2_0 = 0u32;
    let     mut in2_1 = 0u32;
    crate::silo::USeg::FromLen( 17).Traverse( |i| {
        let     name = format!( "in_{}", i);
        let     l1 = b17_1.AddInput( &name);
        let     l2 = b17_2.AddInput( &name);
        if i == 0 { in1_0 = l1; in2_0 = l2; }
        if i == 1 { in2_1 = l2; }
    });
    b17_1.AddOutput( in1_0, "y");
    let     t1 = b17_2.AddAnd( in2_0, in2_1);
    let     t2 = b17_2.AddAnd( in2_0, in2_1 ^ 1);
    let     y2 = b17_2.AddOr( t1, t2);
    b17_2.AddOutput( y2, "y");
    let     aig17_1 = b17_1.Build();
    let     aig17_2 = b17_2.Build();

    jeeves_assert_eq!( ctx, CheckEquivalence( &aig17_1, &aig17_2).unwrap(), CecResult::Equivalent);

    // 4. Bounded equivalence check interrupts cleanly when budget is 0
    let     zeroLimits = SatLimits { _MaxDecisions: 0, _MaxPropagations: 0, ..SatLimits::default() };
    let     interrupted = CheckEquivalenceWithLimits( &aig17_1, &aig17_2, &zeroLimits);
    jeeves_assert!( ctx, interrupted.is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, SdcParserCreateClockAndWaveform, |ctx| {
    use crate::rube::ParseSdc;

    let sdc_text = r#"
# Core clock constraint
create_clock -name clk_main -period 12.5 -waveform {0.0 6.25} [get_ports clk_in]
create_clock -name clk_virt -period 5.0
"#;

    let constraints = ParseSdc(sdc_text).unwrap();
    jeeves_assert_eq!(ctx, constraints.Clocks().Size(), 2);

    let clk1 = constraints.FindClock("clk_main").unwrap();
    jeeves_assert_eq!(ctx, clk1.Period(), 12.5);
    jeeves_assert_eq!(ctx, clk1.WaveformRise(), 0.0);
    jeeves_assert_eq!(ctx, clk1.WaveformFall(), 6.25);
    jeeves_assert_eq!(ctx, clk1.PortName(), "clk_in");

    let clk2 = constraints.FindClock("clk_virt").unwrap();
    jeeves_assert_eq!(ctx, clk2.Period(), 5.0);
    jeeves_assert_eq!(ctx, clk2.WaveformFall(), 2.5);
    jeeves_assert_eq!(ctx, clk2.PortName(), "");
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, SdcParserDelaysAndExceptions, |ctx| {
    use crate::rube::{DelayKind, DelayType, ParseSdc, PathKind};

    let sdc_text = r#"
# IO Delays
set_input_delay -clock clk_main -max 3.2 [get_ports data_in]
set_output_delay -clock clk_main -min 1.5 [get_ports data_out]

# Timing Exceptions
set_false_path -from [get_ports rst_n] -to [get_ports q_out]
set_multicycle_path 3 -from [get_ports slow_in] -to [get_ports slow_out]
"#;

    let constraints = ParseSdc(sdc_text).unwrap();
    jeeves_assert_eq!(ctx, constraints.Delays().Size(), 2);
    jeeves_assert_eq!(ctx, constraints.Paths().Size(), 2);

    let in_delay = constraints.FindInputDelay("data_in").unwrap();
    jeeves_assert_eq!(ctx, in_delay.Kind(), DelayKind::Input);
    jeeves_assert_eq!(ctx, in_delay.ClockName(), "clk_main");
    jeeves_assert_eq!(ctx, in_delay.Delay(), 3.2);
    jeeves_assert_eq!(ctx, in_delay.DelayType(), DelayType::Max);

    let out_delay = constraints.FindOutputDelay("data_out").unwrap();
    jeeves_assert_eq!(ctx, out_delay.Kind(), DelayKind::Output);
    jeeves_assert_eq!(ctx, out_delay.Delay(), 1.5);
    jeeves_assert_eq!(ctx, out_delay.DelayType(), DelayType::Min);

    let p1 = &constraints.Paths()[0];
    jeeves_assert_eq!(ctx, p1.Kind(), PathKind::FalsePath);
    jeeves_assert_eq!(ctx, p1.From(), Some("rst_n"));
    jeeves_assert_eq!(ctx, p1.To(), Some("q_out"));

    let p2 = &constraints.Paths()[1];
    jeeves_assert_eq!(ctx, p2.Kind(), PathKind::MulticyclePath);
    jeeves_assert_eq!(ctx, p2.Cycles(), 3);
    jeeves_assert_eq!(ctx, p2.From(), Some("slow_in"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, SdcValidateAgainstLayoutAndRoundTrip, |ctx| {
    use crate::rube::{HalfAdder, Layout, ParseSdc};

    let mut layout = Layout::New();
    let ha = HalfAdder::New(&mut layout, "HalfAdder");

    let sdc_text = r#"
create_clock -name clk_a -period 10.0 [get_ports a]
set_input_delay -clock clk_a 2.0 [get_ports b]
set_output_delay -clock clk_a 1.0 [get_ports sum]
"#;

    let constraints = ParseSdc(sdc_text).unwrap();
    let valid = constraints.ValidateAgainstLayout(&layout, ha.Id());
    jeeves_assert!(ctx, valid.is_ok());

    // Validation failure on non-existent port
    let invalid_sdc = r#"
set_input_delay -clock clk_a 2.0 [get_ports non_existent_port]
"#;
    let bad_constraints = ParseSdc(invalid_sdc).unwrap();
    let invalid_res = bad_constraints.ValidateAgainstLayout(&layout, ha.Id());
    jeeves_assert!(ctx, invalid_res.is_err());

    // Round-trip verification
    let emitted_sdc = constraints.ToSdc();
    let reparsed = ParseSdc(&emitted_sdc).unwrap();
    jeeves_assert_eq!(ctx, reparsed.Clocks().Size(), constraints.Clocks().Size());
    jeeves_assert_eq!(ctx, reparsed.Delays().Size(), constraints.Delays().Size());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, VerilogShardParseAndBuildLayout, |ctx| {
    use crate::rube::{ ParseVerilogNetlist, SimEngine, ToVerilog };

    let verilogText = r#"
module FullAdder (
    input a,
    input b,
    input cin,
    output sum,
    output cout
);
    wire s1;
    wire c1;
    wire c2;

    xor u1 (s1, a, b);
    xor u2 (sum, s1, cin);
    and u3 (c1, a, b);
    and u4 (c2, s1, cin);
    or  u5 (cout, c1, c2);
endmodule
"#;

    let netlistRes = ParseVerilogNetlist( verilogText);
    jeeves_assert!( ctx, netlistRes.is_ok());
    let netlist = netlistRes.unwrap();
    jeeves_assert_eq!( ctx, netlist.Modules().Len(), 1);

    let topMod = netlist.FindModule( "FullAdder");
    jeeves_assert!( ctx, topMod.is_some());
    let vm = topMod.unwrap();
    jeeves_assert_eq!( ctx, vm.Ports().Len(), 5);
    jeeves_assert_eq!( ctx, vm.Wires().Len(), 3);
    jeeves_assert_eq!( ctx, vm.Instances().Len(), 5);

    let layoutRes = netlist.BuildLayout();
    jeeves_assert!( ctx, layoutRes.is_ok());
    let layout = layoutRes.unwrap();

    let rootId = layout.FindModule( "FullAdder").unwrap();
    jeeves_assert_eq!( ctx, layout.LocalName( rootId), "FullAdder");
    jeeves_assert_eq!( ctx, layout.Children( rootId).Size(), 5);

    // Verify simulation of the parsed structural layout!
    let mut engine = SimEngine::Create( &layout);
    let portA = layout.InPort( rootId, 0);
    let portB = layout.InPort( rootId, 1);
    let portCin = layout.InPort( rootId, 2);
    let portSum = layout.OutPort( rootId, 0);
    let portCout = layout.OutPort( rootId, 1);

    // Test case 1: 0 + 0 + 0 = sum 0, cout 0
    engine.SetBool( portA, false);
    engine.SetBool( portB, false);
    engine.SetBool( portCin, false);
    engine.Settle( 10);
    jeeves_assert_eq!( ctx, engine.GetBool( portSum), false);
    jeeves_assert_eq!( ctx, engine.GetBool( portCout), false);

    // Test case 2: 1 + 0 + 0 = sum 1, cout 0
    engine.SetBool( portA, true);
    engine.SetBool( portB, false);
    engine.SetBool( portCin, false);
    engine.Settle( 10);
    jeeves_assert_eq!( ctx, engine.GetBool( portSum), true);
    jeeves_assert_eq!( ctx, engine.GetBool( portCout), false);

    // Test case 3: 1 + 1 + 0 = sum 0, cout 1
    engine.SetBool( portA, true);
    engine.SetBool( portB, true);
    engine.SetBool( portCin, false);
    engine.Settle( 10);
    jeeves_assert_eq!( ctx, engine.GetBool( portSum), false);
    jeeves_assert_eq!( ctx, engine.GetBool( portCout), true);

    // Test case 4: 1 + 1 + 1 = sum 1, cout 1
    engine.SetBool( portA, true);
    engine.SetBool( portB, true);
    engine.SetBool( portCin, true);
    engine.Settle( 10);
    jeeves_assert_eq!( ctx, engine.GetBool( portSum), true);
    jeeves_assert_eq!( ctx, engine.GetBool( portCout), true);

    // Round-trip export: Layout -> Verilog text
    let exported = ToVerilog( &layout, rootId);
    jeeves_assert!( ctx, exported.contains( "module FullAdder"));
    jeeves_assert!( ctx, exported.contains( "input a"));
    jeeves_assert!( ctx, exported.contains( "output sum"));
    jeeves_assert!( ctx, exported.contains( "output cout"));
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, StaEngineTimingAnalysisAndConstraints, |ctx| {
    use crate::rube::{ FullAdder, Layout, ParseSdc, RunSta };

    let     mut layout = Layout::New();
    let     fa = FullAdder::New( &mut layout, "FullAdder");

    // 1. Nominal timing check: Clock = 5.0ns, positive slack
    let     sdcTextNominal = r#"
create_clock -name clk_main -period 5.0 [get_ports a]
set_input_delay -clock clk_main 0.5 [get_ports a]
set_input_delay -clock clk_main 0.5 [get_ports b]
set_input_delay -clock clk_main 0.5 [get_ports cin]
set_output_delay -clock clk_main 0.5 [get_ports sum]
set_output_delay -clock clk_main 0.5 [get_ports carry]
"#;
    let     sdcNominal = ParseSdc( sdcTextNominal).unwrap();
    let     reportNominal = RunSta( &layout, fa.Id(), &sdcNominal);

    jeeves_assert!( ctx, reportNominal.IsMet());
    jeeves_assert!( ctx, reportNominal.Wns() > 0.0);
    jeeves_assert_eq!( ctx, reportNominal.ViolationsCount(), 0);
    jeeves_assert_eq!( ctx, reportNominal.Paths().Size(), 2);

    let     critPath = reportNominal.CriticalPath().unwrap();
    jeeves_assert!( ctx, critPath.IsMet());
    jeeves_assert!( ctx, critPath.Nodes().Size() >= 3);
    jeeves_assert!( ctx, reportNominal.Summary().contains( "STA Status: MET"));

    // 2. Timing violation check: Clock = 1.0ns, negative slack (WNS < 0)
    let     sdcTextViolation = r#"
create_clock -name clk_fast -period 1.0 [get_ports a]
set_input_delay -clock clk_fast 0.6 [get_ports a]
set_output_delay -clock clk_fast 0.6 [get_ports sum]
set_output_delay -clock clk_fast 0.6 [get_ports carry]
"#;
    let     sdcViolation = ParseSdc( sdcTextViolation).unwrap();
    let     reportViolation = RunSta( &layout, fa.Id(), &sdcViolation);

    jeeves_assert!( ctx, !reportViolation.IsMet());
    jeeves_assert!( ctx, reportViolation.Wns() < 0.0);
    jeeves_assert!( ctx, reportViolation.Tns() < 0.0);
    jeeves_assert!( ctx, reportViolation.ViolationsCount() >= 1);
    jeeves_assert!( ctx, reportViolation.Summary().contains( "STA Status: VIOLATED"));

    // 3. Timing exceptions: Multicycle path relaxes constraint
    let     sdcTextExceptions = r#"
create_clock -name clk_fast -period 1.0 [get_ports a]
set_input_delay -clock clk_fast 0.6 [get_ports a]
set_output_delay -clock clk_fast 0.6 [get_ports sum]
set_output_delay -clock clk_fast 0.6 [get_ports carry]
set_multicycle_path 2 -to [get_ports sum]
set_multicycle_path 2 -to [get_ports carry]
"#;
    let     sdcExceptions = ParseSdc( sdcTextExceptions).unwrap();
    let     reportExceptions = RunSta( &layout, fa.Id(), &sdcExceptions);
    // Multicycle path gives 1 additional cycle (1.0ns), so slack increases!
    jeeves_assert!( ctx, reportExceptions.Wns() > reportViolation.Wns());

    // 4. Timing exceptions: False path filters endpoints
    let     sdcTextFalsePath = r#"
create_clock -name clk_fast -period 1.0 [get_ports a]
set_false_path -to [get_ports sum]
set_false_path -to [get_ports carry]
"#;
    let     sdcFalsePath = ParseSdc( sdcTextFalsePath).unwrap();
    let     reportFalsePath = RunSta( &layout, fa.Id(), &sdcFalsePath);
    jeeves_assert_eq!( ctx, reportFalsePath.Paths().Size(), 0);
    jeeves_assert!( ctx, reportFalsePath.IsMet());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, SdfIngestionAndStaBackAnnotation, |ctx| {
    let     mut layout = Layout::New();
    let     fa = FullAdder::New( &mut layout, "FullAdder");
    layout.Freeze();

    let     sdcText = r#"
create_clock -name clk_main -period 5.0 [get_ports a]
set_input_delay -clock clk_main 0.1 [get_ports a]
set_input_delay -clock clk_main 0.1 [get_ports b]
set_input_delay -clock clk_main 0.1 [get_ports cin]
set_output_delay -clock clk_main 0.1 [get_ports sum]
set_output_delay -clock clk_main 0.1 [get_ports carry]
"#;
    let     sdc = ParseSdc( sdcText).unwrap();

    // Baseline STA without SDF
    let     baseReport = RunSta( &layout, fa.Id(), &sdc);
    jeeves_assert!( ctx, baseReport.IsMet());

    // SDF with cell IOPATH and INTERCONNECT delays
    let     sdfText = r#"
(DELAYFILE
  (SDFVERSION "3.0")
  (DESIGN "FullAdder")
  (TIMESCALE "1ns")
  (CELL
    (CELLTYPE "XOR")
    (INSTANCE *)
    (DELAY
      (ABSOLUTE
        (IOPATH in1 sum (0.10:0.20:0.30) (0.10:0.20:0.30))
        (IOPATH in2 sum (0.10:0.20:0.30) (0.10:0.20:0.30))
        (IOPATH a y (0.10:0.20:0.30) (0.10:0.20:0.30))
        (IOPATH b y (0.10:0.20:0.30) (0.10:0.20:0.30))
      )
    )
  )
  (CELL
    (CELLTYPE "FullAdder")
    (INSTANCE)
    (DELAY
      (ABSOLUTE
        (INTERCONNECT u1.y u2.a (0.01:0.02:0.03))
      )
    )
  )
)
"#;
    let     sdf = ParseSdf( sdfText).unwrap();
    jeeves_assert_eq!( ctx, sdf.Design(), "FullAdder");
    jeeves_assert_eq!( ctx, sdf.Timescale(), "1ns");
    jeeves_assert_eq!( ctx, sdf.Cells().Size(), 2);

    // Run STA with SDF across Min, Typ, and Max corners
    let     minReport = RunStaWithSdf( &layout, fa.Id(), &sdc, &sdf, DelayCorner::Min);
    let     typReport = RunStaWithSdf( &layout, fa.Id(), &sdc, &sdf, DelayCorner::Typ);
    let     maxReport = RunStaWithSdf( &layout, fa.Id(), &sdc, &sdf, DelayCorner::Max);

    // Verify monotonicity: Min corner has smaller/equal delays -> larger slack (WNS_min >= WNS_typ >= WNS_max)
    jeeves_assert!( ctx, minReport.Wns() >= typReport.Wns());
    jeeves_assert!( ctx, typReport.Wns() >= maxReport.Wns());

    // Critical paths exist and are valid
    jeeves_assert!( ctx, minReport.CriticalPath().is_some());
    jeeves_assert!( ctx, typReport.CriticalPath().is_some());
    jeeves_assert!( ctx, maxReport.CriticalPath().is_some());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, VcdStreamingWriterExportAndParse, |ctx| {
    let     mut layout = Layout::New();
    let     fa = FullAdder::New( &mut layout, "FullAdder");
    layout.Freeze();

    let     mut engine = SimEngine::Create( &layout);
    let     buffer = std::io::Cursor::new( Vec::new());
    let     mut vcdStream = VcdStreamingWriter::WithTimescale( buffer, &layout, &engine, "1ps");

    // Write header and initial dumpvars
    let     headerRes = vcdStream.WriteHeader( &layout, &engine);
    jeeves_assert!( ctx, headerRes.is_ok());
    jeeves_assert!( ctx, vcdStream.IsHeaderDone());

    // Cycle 1: a = 1, b = 0, cin = 0 -> sum = 1, carry = 0
    engine.SetBool( fa.In1(), true);
    engine.SetBool( fa.In2(), false);
    engine.SetBool( fa.CIn(), false);
    engine.Drive();
    let     cycle1Res = vcdStream.DumpCycle( &engine);
    jeeves_assert!( ctx, cycle1Res.is_ok());

    // Cycle 2: a = 1, b = 1, cin = 0 -> sum = 0, carry = 1
    engine.SetBool( fa.In2(), true);
    engine.Drive();
    let     cycle2Res = vcdStream.DumpCycle( &engine);
    jeeves_assert!( ctx, cycle2Res.is_ok());

    // Cycle 3: a = 1, b = 1, cin = 1 -> sum = 1, carry = 1
    engine.SetBool( fa.CIn(), true);
    engine.Drive();
    let     cycle3Res = vcdStream.DumpCycle( &engine);
    jeeves_assert!( ctx, cycle3Res.is_ok());

    vcdStream.Flush().unwrap();
    let     bytes = vcdStream.IntoInner().into_inner();
    let     vcdText = String::from_utf8( bytes).unwrap();

    jeeves_assert!( ctx, vcdText.contains( "$version"));
    jeeves_assert!( ctx, vcdText.contains( "$timescale 1ps $end"));
    jeeves_assert!( ctx, vcdText.contains( "$scope module FullAdder $end"));
    jeeves_assert!( ctx, vcdText.contains( "$dumpvars"));

    // Verify round-trip parsing with Trellis VcdGrammar
    let     parsed = ParseVcd( &vcdText);
    jeeves_assert!( ctx, parsed.is_ok());
    let     model = parsed.unwrap();
    jeeves_assert!( ctx, model._Scopes.Size() > 0);
    jeeves_assert!( ctx, model._TimeSteps.Size() >= 3);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, CommandControllerResetAndBackpressure, |ctx| {
    use super::controller::{ CommandController, ControllerDrive, K_NO_TAG };

    let     mut controller = CommandController::WithBudget( 10, true);
    let     offer = |tag| ControllerDrive { command: tag, slot_available: true, ..ControllerDrive::default() };
    let     complete = |tag| ControllerDrive { completion: tag, completion_ok: true, ..ControllerDrive::default() };
    let     blocked = controller.Tick( ControllerDrive { command: 4, ..ControllerDrive::default() }).unwrap();
    jeeves_assert!( ctx, !blocked.command_ready);
    jeeves_assert_eq!( ctx, blocked.accepted, K_NO_TAG);
    jeeves_assert_eq!( ctx, controller.Tick( offer( 4)).unwrap().accepted, 4);
    jeeves_assert_eq!( ctx, controller.Tick( offer( 5)).unwrap().accepted, K_NO_TAG);
    controller.Tick( ControllerDrive { reset: true, ..ControllerDrive::default() }).unwrap();
    jeeves_assert_eq!( ctx, controller.Tick( offer( 5)).unwrap().accepted, 5);
    controller.Tick( complete( 4)).unwrap();
    jeeves_assert_eq!( ctx, controller.Tick( complete( 5)).unwrap().result, K_NO_TAG);
    let     held = controller.Tick( complete( 5)).unwrap();
    jeeves_assert_eq!( ctx, held.result, 5);
    jeeves_assert!( ctx, !held.transferred);
    let     transferred = controller.Tick( ControllerDrive { result_ready: true, ..ControllerDrive::default() }).unwrap();
    jeeves_assert_eq!( ctx, transferred.result, 5);
    jeeves_assert!( ctx, transferred.transferred);
    jeeves_assert_eq!( ctx, controller.Tick( complete( 5)).unwrap().result, K_NO_TAG);
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Rube, OrderedHandoffAndCommandDispatch, |ctx| {
    use crate::heist::CancellationToken;

    let     mut queue = OrderedHandoffQueue::New( 10u32);
    jeeves_assert!( ctx, queue.Active().is_none());
    jeeves_assert!( ctx, queue.Accept( false, 0, 100).is_ok());
    jeeves_assert_eq!( ctx, queue.Accept( false, 1, 200), Err( OrderedHandoffError::SlotBusy));
    jeeves_assert_eq!( ctx, queue.Active(), Some( &100));

    let     spare = queue.TakeRecycled().unwrap();
    jeeves_assert_eq!( ctx, spare, 10);
    queue.CompletePublish();
    jeeves_assert!( ctx, queue.Active().is_none());
    jeeves_assert_eq!( ctx, queue.TakeRecycled(), Some( 100));

    jeeves_assert_eq!( ctx, queue.Accept( true, 1, 250), Err( OrderedHandoffError::SlotBusy));
    jeeves_assert_eq!( ctx, queue.Accept( false, 2, 300), Err( OrderedHandoffError::OutOfOrder { expected: 1, got: 2 }));
    jeeves_assert!( ctx, queue.Accept( false, 1, 10).is_ok());
    jeeves_assert_eq!( ctx, queue.Active(), Some( &10));
    queue.RecycleActive();
    jeeves_assert_eq!( ctx, queue.TakeRecycled(), Some( 10));

    /// Protocol-error fixture used to check command dispatch failure reporting.
    struct TestProtoErr;
    impl ICommandProtocolError for TestProtoErr
    {
        // Construct from protocol
        fn  FromProtocol( _message: &str) -> Self { return Self; }
    }

    jeeves_assert!( ctx, !IsValidCommandTag( u32::MAX));
    jeeves_assert!( ctx, IsValidCommandTag( 7));

    let     cancel = CancellationToken::New();
    let     budget = CommandBudget { max_ticks: 16, wall_budget: std::time::Duration::from_secs( 2) };
    let     report = RunDispatchedCommand::< u32, u32, u32, TestProtoErr>(
        21,
        1,
        7,
        CommandDispatch::RubeCycle,
        budget,
        &cancel,
        |val, _, _| CommandReply::New( 7, true, Ok( val * 2)),
    );
    jeeves_assert!( ctx, matches!( report.outcome, CommandOutcome::Completed( 42)));
    jeeves_assert_eq!( ctx, report.accepted_commands, 1);
    jeeves_assert_eq!( ctx, report.device_submissions, 1);
    jeeves_assert_eq!( ctx, report.published_results, 1);
});

//-------------------------------------------------------------------------------------------------
