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
