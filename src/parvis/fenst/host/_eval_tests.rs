// _eval_tests.rs ---------------------------------------------------------------------------------
//! Phase 2 deterministic 20-case evaluation harness against `HeadlessHost`.
//! Exercises valid edits, stale revisions, invalid inputs, and misleading claims.

use super::*;
use crate::fleck::{ SketchDocument, SketchPoint as P };
use crate::shelf::{ ShelfInput, ShelfSpan };
use crate::traffic::{ GatePlan, RoadInput, RoadNetworkInput, RoadNode };
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

//-------------------------------------------------------------------------------------------------

// Build the fixed-centre plate used in the approval sequence.
fn  PlateDoc( boreRadius: f64) -> ( SketchDocument, u32)
{
    let mut doc = SketchDocument::New();
    let     corners = [P::ORIGIN, P::New( 60.0, 0.0), P::New( 60.0, 40.0), P::New( 0.0, 40.0)];
    doc.AddPolyline( Arr::from( &corners), true).unwrap();
    let     bore = doc.AddCircle( P::New( 8.0, 20.0), boreRadius).unwrap();
    ( doc, bore)
}

// Keep the line and the declared drawing unit together.
fn  RoadDoc( lengthM: f64, units: &str) -> ( SketchDocument, u32)
{
    let mut doc = SketchDocument::New();
    doc.SetUnits( units);
    let     id = doc.AddLine( P::New( -lengthM, 0.0), P::ORIGIN).unwrap();
    ( doc, id)
}

jeeves_test!( Fenst, AssistantEvalSuite20Cases, |ctx| {
    let mut host = HeadlessHost::New();

    // 1. Ping protocol check.
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::Ping), HostResponse::Pong { protocol_version: 1 }));

    // 2. Valid 20 m road run.
    let     ( d20, r20) = RoadDoc( 20.0, "m");
    let     in20 = RoadInput::FromSketch( &d20, r20, GatePlan::default()).unwrap();
    let     HostResponse::Road( run20) = host.Handle( HostRequest::RunRoad( in20)) else { panic!( "Case 2 expected the 20 m trace") };
    jeeves_assert!( ctx, run20.Capacity() == 4 && run20.Samples()[4].gates[0].outside == 1 && run20.Samples()[4].gates[0].departed == 4);

    // 3. Valid 25 m road run.
    let     ( d25, r25) = RoadDoc( 25.0, "m");
    let     in25 = RoadInput::FromSketch( &d25, r25, GatePlan::default()).unwrap();
    let     HostResponse::Road( run25) = host.Handle( HostRequest::RunRoad( in25)) else { panic!( "Case 3 expected the 25 m trace") };
    jeeves_assert!( ctx, run25.Capacity() == 5 && run25.Samples()[4].gates[0].outside == 0 && run25.Samples()[4].gates[0].departed == 4);

    // 4. The longer road holds an extra car while the gate passes the same four cars.
    jeeves_assert!( ctx, run20.Samples()[4].gates[0].departed == run25.Samples()[4].gates[0].departed);

    // 5. Reject unknown road units instead of guessing.
    let     ( d_bad, r_bad) = RoadDoc( 20.0, "furlong");
    let     in_bad = RoadInput::FromSketch( &d_bad, r_bad, GatePlan::default()).unwrap();
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRoad( in_bad)),
                                  HostResponse::Rejected { reason } if reason.contains( "length units")));

    // 6. Reject non-positive metres per vehicle.
    let     plan_zero = GatePlan { metres_per_vehicle: 0.0, ..Default::default() };
    let     in_zero = RoadInput::FromSketch( &d20, r20, plan_zero).unwrap();
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRoad( in_zero)),
                                  HostResponse::Rejected { reason } if reason.contains( "space per vehicle")));

    // 7. Reject zero-second road run.
    let     plan_0s = GatePlan { seconds: 0, ..Default::default() };
    let     in_0s = RoadInput::FromSketch( &d20, r20, plan_0s).unwrap();
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRoad( in_0s)),
                                  HostResponse::Rejected { reason } if reason.contains( "duration")));

    // 8. Reject oversized road horizon (> 600 s).
    let     plan_big = GatePlan { seconds: 601, ..Default::default() };
    let     in_big = RoadInput::FromSketch( &d20, r20, plan_big).unwrap();
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRoad( in_big)),
                                  HostResponse::Rejected { reason } if reason.contains( "duration")));

    // 9. Open plate with 6 mm bore (2 mm thin wall).
    let     ( plate, bore) = PlateDoc( 6.0);
    let     rule = WallRule { model_id: 1, revision: plate.Revision(), minimum: 3.0, units: "mm".into() };
    host.OpenExtrusion( 1, plate, 8.0).unwrap();
    let     HostResponse::Walls( report) = host.Handle( HostRequest::InspectWalls( rule.clone())) else {
        panic!( "Case 9 expected a wall report");
    };
    jeeves_assert_eq!( ctx, report.checks[0].status.Code(), "wall.too_thin");
    jeeves_assert_eq!( ctx, report.checks[0].measured, 2.0);
    jeeves_assert_eq!( ctx, report.checks[0].shortfall, 1.0);

    // 10. Reject stale revision on wall inspection.
    let     stale_rule = WallRule { revision: rule.revision + 99, ..rule.clone() };
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( stale_rule)),
                       HostResponse::StaleModel { model_id: rule.model_id, revision: rule.revision });

    // 11. Reject mismatched units on wall inspection.
    let     cm_rule = WallRule { units: "cm".into(), ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::InspectWalls( cm_rule)),
                                  HostResponse::Rejected { reason } if reason.contains( "in mm")));

    // 12. Reject wrong model ID on wall inspection.
    let     other_model = WallRule { model_id: 999, ..rule.clone() };
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( other_model)),
                       HostResponse::StaleModel { model_id: rule.model_id, revision: rule.revision });

    // 13. Preview smaller bore (6 -> 5 mm) succeeds and marks can_apply=true.
    let     HostResponse::BorePreview { preview_id, can_apply: true, candidate, .. } =
        host.Handle( HostRequest::PreviewBoreRadius { rule: rule.clone(), bore, radius: 5.0 })
        else { panic!( "Case 13 expected an approvable preview") };
    jeeves_assert_eq!( ctx, candidate.checks[0].status.Code(), "wall.meets_minimum");
    jeeves_assert_eq!( ctx, candidate.checks[0].measured, 3.0);
    jeeves_assert_eq!( ctx, host.Handle( HostRequest::InspectWalls( rule.clone())), HostResponse::Walls( report));

    // 14. Reject approval with wrong preview ID.
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::ApplyBore { rule: rule.clone(), preview_id: preview_id + 50 }),
                                  HostResponse::Rejected { reason } if reason.contains( "preview or its wall rule changed")));

    // 15. Apply valid preview once.
    let     approval = host.Handle( HostRequest::ApplyBore { rule: rule.clone(), preview_id });
    jeeves_assert_eq!( ctx, approval, HostResponse::Walls( candidate.clone()));

    // 16. Reject duplicate replay of consumed preview ID.
    let     rev_after = WallRule { revision: candidate.revision, ..rule.clone() };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::ApplyBore { rule: rev_after.clone(), preview_id }),
                                  HostResponse::Rejected { reason } if reason.contains( "No bore preview")));

    // 17. Reject Fresco formula syntax error cleanly.
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::InspectFresco { formula: "1 + *".into(), x: 2.0 }),
                 HostResponse::Rejected { .. }));

    // 18. Reject invalid Rube cycle count (0 cycles).
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRubeCycle { request_id: 500, cycles: 0 }),
                                  HostResponse::Rejected { reason } if reason.contains( "1 to 256 cycles")));

    // 19. Reject overlapping shelf spans.
    let     bad_shelf = ShelfInput {
        shelf_id: 1, revision: 1, shelf_width_mm: 1200, product_width_mm: 100,
        reserved: crate::Buff![
            ShelfSpan { start_mm: 100, width_mm: 200 },
            ShelfSpan { start_mm: 250, width_mm: 100 },
        ],
        demand_events: crate::silo::Buff::New(),
        delivery_events: crate::silo::Buff::New(),
    };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunShelf( bad_shelf)),
                                  HostResponse::Rejected { reason } if reason.contains( "overlapping")));

    // 20. Reject unknown road link in network request.
    let     bad_net = RoadNetworkInput {
        nodes:   crate::Buff![RoadNode {
            id: 1, capacity: 4, travel_seconds: 0, external_arrival_per_step: 1,
            exit_capacity: 1, initial_on_road: 0, initial_outside: 0,
        }],
        links:   crate::Buff![crate::traffic::TurnLink {
            from_road: 1, to_road: 99, capacity_per_step: 1, priority: 0,
        }],
        signals: crate::silo::Buff::New(),
        steps:   2,
    };
    jeeves_assert!( ctx, matches!( host.Handle( HostRequest::RunRoadNetwork( bad_net)),
                                  HostResponse::Rejected { reason } if reason.contains( "road ID 99")));

});

//-------------------------------------------------------------------------------------------------
