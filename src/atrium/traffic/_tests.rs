// _tests.rs --------------------------------------------------------------------------------------
//! Hand-calculated gate traces, capacity bounds and replay.

use super::*;
use crate::fleck::SketchPoint as P;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

// Keep all geometry in the selected sketch's units.

//-------------------------------------------------------------------------------------------------

// A horizontal approach with its downstream end at the origin.
fn  Approach( length: f64, units: &str) -> RoadInput
{
    let mut doc = SketchDocument::New();
    doc.SetUnits( units);
    let     id = doc.AddLine( P::New( -length, 0.0), P::ORIGIN).unwrap();
    RoadInput::FromSketch( &doc, id, GatePlan::default()).unwrap()
}

jeeves_test!( Traffic, RoadFlowReference, |ctx| {
    let     short = RoadRun::Run( Approach( 20.0, "m")).unwrap();
    let     long = RoadRun::Run( Approach( 25.0, "m")).unwrap();
    let     mm = RoadRun::Run( Approach( 20_000.0, "mm")).unwrap();
    jeeves_assert_eq!( ctx, short.Capacity(), 4);
    jeeves_assert_eq!( ctx, long.Capacity(), 5);
    jeeves_assert_eq!( ctx, short.Samples().Size(), 5);
    short.Samples().USeg().Traverse( |i| {
        let     row = short.Samples()[i];
        jeeves_assert_eq!( ctx, row, mm.Samples()[i]);
        jeeves_assert_eq!( ctx, row.second, i);
        jeeves_assert_eq!( ctx, row.arrived, 2 * i);
        jeeves_assert_eq!( ctx, row.gates[0], GateCounts { outside: i.saturating_sub( 3), on_road: i.min( 3), departed: i });
        jeeves_assert_eq!( ctx, long.Samples()[i].gates[0], GateCounts { outside: 0, on_road: i, departed: i });
        jeeves_assert_eq!( ctx, row.gates[1], GateCounts { outside: 0, on_road: 0, departed: 2 * i });
    });
    jeeves_assert!( ctx, short.Replay().is_ok());
    jeeves_assert!( ctx, long.Replay().is_ok());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Traffic, RoadFlowLimits, |ctx| {
    let mut exact = Approach( 300.0, "mm");
    exact.plan.metres_per_vehicle = 0.1;
    jeeves_assert_eq!( ctx, RoadRun::Run( exact.clone()).unwrap().Capacity(), 3);
    exact.line._Start._X = -299.0;
    jeeves_assert_eq!( ctx, RoadRun::Run( exact.clone()).unwrap().Capacity(), 2);
    exact.road_id = u32::MAX;
    jeeves_assert!( ctx, RoadRun::Run( exact).is_err());

    let mut input = Approach( 4.9, "m");
    input.plan.seconds = RoadRun::MAX_SECONDS;
    let     full = RoadRun::Run( input.clone()).unwrap();
    jeeves_assert_eq!( ctx, full.Capacity(), 0);
    jeeves_assert_eq!( ctx, full.Samples()[input.plan.seconds].gates[1].outside, input.plan.seconds * 2);
    input.plan.seconds += 1;
    jeeves_assert!( ctx, RoadRun::Run( input.clone()).is_err());
    input.plan.seconds = 2;
    input.plan.arrivals_per_second = u32::MAX;
    jeeves_assert!( ctx, RoadRun::Run( input.clone()).is_err());
    input.plan = GatePlan::default();
    input.plan.metres_per_vehicle = f64::NAN;
    jeeves_assert!( ctx, RoadRun::Run( input).is_err());
    jeeves_assert!( ctx, RoadRun::Run( Approach( 20.0, "unknown")).is_err());

    let mut doc = SketchDocument::New();
    let     id = doc.AddCircle( P::ORIGIN, 1.0).unwrap();
    jeeves_assert!( ctx, RoadInput::FromSketch( &doc, id, GatePlan::default()).is_err());
    let     line = doc.AddLine( P::ORIGIN, P::New( 1.0, 0.0)).unwrap();
    doc.RemoveEntity( line).unwrap();
    jeeves_assert!( ctx, RoadInput::FromSketch( &doc, line, GatePlan::default()).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Traffic, RoadFlowRecording, |ctx| {
    use crate::flux::{ FluxFile, FluxFileFormat, FluxValue };

    let mut input = Approach( 25.0, "m");
    input.plan.gates_per_second = [0, 1];
    let     run = RoadRun::Run( input).unwrap();
    let     file = run.File().unwrap();
    let     bytes = file.Encode( FluxFileFormat::Binary).unwrap();
    let     decoded = FluxFile::Decode( bytes.Arr()).unwrap();
    jeeves_assert_eq!( ctx, RoadRun::FromFile( &decoded).unwrap(), run);
    let     text = file.Encode( FluxFileFormat::Text).unwrap();
    jeeves_assert_eq!( ctx, RoadRun::FromFile( &FluxFile::Decode( text.Arr()).unwrap()).unwrap(), run);
    let mut payload = file.Payload().clone();
    let     FluxValue::Object( fields) = &mut payload else { unreachable!() };
    fields.USeg().Traverse( |i| {
        if fields[i].0 == "Rows" {
            fields[i].1 = FluxValue::Null;
        }
    });
    let     changed = FluxFile::FromParts( file.Metadata().clone(), payload).unwrap();
    jeeves_assert!( ctx, RoadRun::FromFile( &changed).is_err());
});

//-------------------------------------------------------------------------------------------------

jeeves_test!( Traffic, RoadFlowDiscard, |ctx| {
    let mut rows = Stash::New();
    rows.Push( RoadSample::default());
    let mut slot = RoadStep { _Plan: GatePlan::default(), _Capacity: 4, _Rows: rows, _Stage: Stage::Idle };
    slot.Submit().unwrap();
    jeeves_assert_eq!( ctx, slot.Poll(), PollStatus::CompletedOk);
    slot.Discard();
    jeeves_assert!( ctx, slot.Publish().is_err());
    jeeves_assert_eq!( ctx, slot._Rows.Size(), 1);
    slot.Submit().unwrap();
    jeeves_assert_eq!( ctx, slot.Poll(), PollStatus::CompletedOk);
    slot.Publish().unwrap();
    jeeves_assert_eq!( ctx, slot._Rows[1].arrived, 2);
});

//-------------------------------------------------------------------------------------------------

// Helper to fetch a road's sample by ID from a canonical NetworkSample.
fn  NodeOf( sample: &NetworkSample, id: u32) -> NodeSample
{
    let mut found = NodeSample::default();
    sample.nodes.Traverse( |n| {
        if n.road_id == id
        {
            found = *n;
        }
    });
    found
}

jeeves_test!( Traffic, NetworkMergeAtOneGate, |ctx| {
    let     a = RoadNode { id: 1, capacity: 4, travel_seconds: 0, external_arrival_per_step: 1,
                           exit_capacity: 0, initial_on_road: 0, initial_outside: 0 };
    let     b = RoadNode { id: 2, capacity: 4, travel_seconds: 0, external_arrival_per_step: 1,
                           exit_capacity: 0, initial_on_road: 0, initial_outside: 0 };
    let     gate = RoadNode { id: 3, capacity: 1, travel_seconds: 0, external_arrival_per_step: 0,
                              exit_capacity: 1, initial_on_road: 0, initial_outside: 0 };
    let     l1 = TurnLink { from_road: 1, to_road: 3, capacity_per_step: 1, priority: 0 };
    let     l2 = TurnLink { from_road: 2, to_road: 3, capacity_per_step: 1, priority: 1 };

    let     run1 = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![a, b, gate], links: crate::Buff![l1, l2], signals: Buff::New(), steps: 4,
    }).unwrap();
    // Swapping stored road and link order must produce identical traces.
    let     run2 = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![gate, b, a], links: crate::Buff![l2, l1], signals: Buff::New(), steps: 4,
    }).unwrap();
    jeeves_assert_eq!( ctx, run1.Samples().Size(), run2.Samples().Size());
    run1.Samples().USeg().Traverse( |i| {
        jeeves_assert_eq!( ctx, run1.Samples()[i], run2.Samples()[i]);
    });
    // Departures free downstream space on the next step, matching single-road backpressure semantics.
    // Higher-priority road 1 always enters gate road 3 before road 2.
    let     end = &run1.Samples()[4];
    jeeves_assert_eq!( ctx, end.arrived, 8);
    jeeves_assert_eq!( ctx, NodeOf( end, 1).on_road, 2);
    jeeves_assert_eq!( ctx, NodeOf( end, 2).on_road, 4);
    jeeves_assert_eq!( ctx, NodeOf( end, 3).departed, 2);
    jeeves_assert!( ctx, run1.Replay().is_ok());
});

jeeves_test!( Traffic, NetworkForkWithBypass, |ctx| {
    let     in_road = RoadNode { id: 10, capacity: 6, travel_seconds: 0, external_arrival_per_step: 2,
                                 exit_capacity: 0, initial_on_road: 0, initial_outside: 0 };
    let     main = RoadNode { id: 11, capacity: 1, travel_seconds: 0, external_arrival_per_step: 0,
                              exit_capacity: 1, initial_on_road: 0, initial_outside: 0 };
    let     bypass = RoadNode { id: 12, capacity: 2, travel_seconds: 0, external_arrival_per_step: 0,
                                exit_capacity: 1, initial_on_road: 0, initial_outside: 0 };
    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![in_road, main, bypass],
        links: crate::Buff![
            TurnLink { from_road: 10, to_road: 11, capacity_per_step: 1, priority: 0 },
            TurnLink { from_road: 10, to_road: 12, capacity_per_step: 1, priority: 1 },
        ],
        signals: Buff::New(),
        steps: 4,
    }).unwrap();
    let     end = &run.Samples()[4];
    jeeves_assert_eq!( ctx, end.arrived, 8);
    jeeves_assert_eq!( ctx, NodeOf( end, 10).on_road, 2);
    jeeves_assert_eq!( ctx, NodeOf( end, 11).departed, 2);
    jeeves_assert_eq!( ctx, NodeOf( end, 12).departed, 3);
    jeeves_assert_eq!( ctx, NodeOf( end, 11).on_road + NodeOf( end, 12).on_road, 1);
});

jeeves_test!( Traffic, NetworkBlockedExitLoop, |ctx| {
    let     r1 = RoadNode { id: 1, capacity: 2, travel_seconds: 0, external_arrival_per_step: 0,
                            exit_capacity: 0, initial_on_road: 2, initial_outside: 0 };
    let     r2 = RoadNode { id: 2, capacity: 2, travel_seconds: 0, external_arrival_per_step: 0,
                            exit_capacity: 0, initial_on_road: 1, initial_outside: 0 };
    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![r1, r2],
        links: crate::Buff![
            TurnLink { from_road: 1, to_road: 2, capacity_per_step: 1, priority: 0 },
            TurnLink { from_road: 2, to_road: 1, capacity_per_step: 1, priority: 0 },
        ],
        signals: Buff::New(),
        steps: 10,
    }).unwrap();
    // Total vehicles stay exactly 3 forever and terminate cleanly at horizon.
    jeeves_assert_eq!( ctx, run.InitialVehicles(), 3);
    let     end = &run.Samples()[10];
    jeeves_assert_eq!( ctx, NodeOf( end, 1).on_road + NodeOf( end, 2).on_road, 3);
    jeeves_assert_eq!( ctx, NodeOf( end, 1).departed + NodeOf( end, 2).departed, 0);
});

jeeves_test!( Traffic, NetworkCrossingNoJunction, |ctx| {
    let     ns = RoadNode { id: 1, capacity: 4, travel_seconds: 0, external_arrival_per_step: 2,
                            exit_capacity: 1, initial_on_road: 0, initial_outside: 0 };
    let     ew = RoadNode { id: 2, capacity: 4, travel_seconds: 0, external_arrival_per_step: 1,
                            exit_capacity: 2, initial_on_road: 0, initial_outside: 0 };
    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![ns, ew], links: Buff::New(), signals: Buff::New(), steps: 4,
    }).unwrap();
    let     end = &run.Samples()[4];
    jeeves_assert_eq!( ctx, NodeOf( end, 1).departed, 4);
    jeeves_assert_eq!( ctx, NodeOf( end, 1).on_road, 3);
    jeeves_assert_eq!( ctx, NodeOf( end, 1).outside, 1);
    jeeves_assert_eq!( ctx, NodeOf( end, 2).departed, 4);
    jeeves_assert_eq!( ctx, NodeOf( end, 2).on_road, 0);
});

jeeves_test!( Traffic, NetworkTravelTimeAndSignal, |ctx| {
    // 2-second travel delay and a signal green only on step 1 and 3 of every 2-step period.
    let     road = RoadNode { id: 1, capacity: 6, travel_seconds: 2, external_arrival_per_step: 1,
                              exit_capacity: 2, initial_on_road: 0, initial_outside: 0 };
    let     sig = SignalPhase { road_id: 1, period: 2, green_steps: 1, offset: 0 };
    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![road], links: Buff::New(), signals: crate::Buff![sig], steps: 5,
    }).unwrap();
    // Arrival at step 1 matures after step 2 -> eligible at step 3 (green -> departs).
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[1], 1).departed, 0);
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[2], 1).departed, 0);
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[3], 1).departed, 1);
    // Step 4 is red -> second arrival waits. Step 5 is green -> both remaining ready cars depart.
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[4], 1).departed, 1);
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[5], 1).departed, 3);
    jeeves_assert!( ctx, run.Replay().is_ok());
});

jeeves_test!( Traffic, NetworkDelayAndCounterLimits, |ctx| {
    let     road = RoadNode { id: 3, capacity: 10, travel_seconds: u32::MAX, external_arrival_per_step: 1,
                              exit_capacity: 1, initial_on_road: 0, initial_outside: 0 };
    let     single = |node| RoadNetworkRun::Run( RoadNetworkInput {
        nodes: crate::Buff![node], links: Buff::New(), signals: Buff::New(), steps: 3,
    });
    let     run = single( road).unwrap();
    jeeves_assert_eq!( ctx, run.Samples()[3].nodes[0].on_road, 3);
    jeeves_assert_eq!( ctx, run.Samples()[3].nodes[0].departed, 0);
    jeeves_assert_eq!( ctx, RoadNetworkRun::FromFile( &run.File().unwrap()).unwrap(), run);

    let     phase = SignalPhase { road_id: 3, period: 3, green_steps: 1, offset: u32::MAX };
    jeeves_assert!( ctx, phase.IsGreen( 1) && !phase.IsGreen( 2) && !phase.IsGreen( 3));
    let     full = RoadNode { capacity: 0, initial_outside: u32::MAX, ..road };
    jeeves_assert!( ctx, single( full).unwrap_err().contains( "outside count"));
    let     fast = RoadNode { capacity: u32::MAX, exit_capacity: u32::MAX, travel_seconds: 0,
                              external_arrival_per_step: u32::MAX, ..road };
    jeeves_assert!( ctx, single( fast).unwrap_err().contains( "departures"));
});

jeeves_test!( Traffic, NetworkTransferDelayAndAdmission, |ctx| {
    let     a = RoadNode { id: 1, capacity: 4, travel_seconds: 0, external_arrival_per_step: 0,
                           exit_capacity: 0, initial_on_road: 1, initial_outside: 0 };
    let     b = RoadNode { id: 2, travel_seconds: 2, exit_capacity: 2, initial_on_road: 0, ..a };
    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes:   crate::Buff![b, a],
        links:   crate::Buff![TurnLink { from_road: 1, to_road: 2, capacity_per_step: 1, priority: 0 }],
        signals: Buff::New(),
        steps:   4,
    }).unwrap();
    // Transfer at the end of step one, two complete travel steps, then departure on step four.
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[1], 2).on_road, 1);
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[3], 2).departed, 0);
    jeeves_assert_eq!( ctx, NodeOf( &run.Samples()[4], 2).departed, 1);
});

jeeves_test!( Traffic, NetworkRecordingRoundTrip, |ctx| {
    use crate::flux::{ FluxFile, FluxFileFormat, FluxValue };

    let     run = RoadNetworkRun::Run( RoadNetworkInput {
        nodes:   crate::Buff![
            RoadNode { id: 1, capacity: 4, travel_seconds: 1, external_arrival_per_step: 1,
                       exit_capacity: 1, initial_on_road: 0, initial_outside: 0 },
        ],
        links:   Buff::New(),
        signals: crate::Buff![SignalPhase { road_id: 1, period: 2, green_steps: 1, offset: 0 }],
        steps:   4,
    }).unwrap();
    let     file = run.File().unwrap();
    let     bytes = file.Encode( FluxFileFormat::Binary).unwrap();
    let     decoded = FluxFile::Decode( bytes.Arr()).unwrap();
    jeeves_assert_eq!( ctx, RoadNetworkRun::FromFile( &decoded).unwrap(), run);

    let mut payload = file.Payload().clone();
    let     FluxValue::Object( fields) = &mut payload else { unreachable!() };
    fields.USeg().Traverse( |i| {
        if fields[i].0 == "Rows"
        {
            let FluxValue::Array( rows) = &mut fields[i].1 else { unreachable!() };
            rows[1] = FluxValue::Null;
            rows[3] = FluxValue::Null;
        }
    });
    let     tampered = FluxFile::FromParts( file.Metadata().clone(), payload).unwrap();
    jeeves_assert!( ctx, RoadNetworkRun::FromFile( &tampered).unwrap_err().contains( "step 1"));
});

//-------------------------------------------------------------------------------------------------
