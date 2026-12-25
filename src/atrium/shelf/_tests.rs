// _tests.rs --------------------------------------------------------------------------------------
//! Phase 5 retail shelf-space layout, demand, replenishment, and validation tests.

use super::*;
use crate::{ jeeves_assert, jeeves_assert_eq, jeeves_test };

//-------------------------------------------------------------------------------------------------

jeeves_test!( Shelf, ShelfLayoutDemandAndReplenishment, |ctx| {
    let     full = ShelfRun::Run( ShelfInput {
        shelf_id:         1,
        revision:         1,
        shelf_width_mm:   1200,
        product_width_mm: 100,
        reserved:         Buff::New(),
        demand_events:    crate::Buff![11, 0],
        delivery_events:  crate::Buff![0, 12],
    }).unwrap();
    jeeves_assert_eq!( ctx, full.Capacity(), 12);
    jeeves_assert_eq!( ctx, full.Samples()[1].sold, 11);
    jeeves_assert_eq!( ctx, full.Samples()[1].missed, 0);
    jeeves_assert_eq!( ctx, full.Samples()[1].remaining, 1);
    // Only 11 free spaces remain, so 1 of the 12 delivered items is rejected.
    jeeves_assert_eq!( ctx, full.Samples()[2].accepted_deliveries, 11);
    jeeves_assert_eq!( ctx, full.Samples()[2].rejected_deliveries, 1);
    jeeves_assert_eq!( ctx, full.Samples()[2].remaining, 12);
    jeeves_assert!( ctx, full.Replay().is_ok());

    let     signed = ShelfRun::Run( ShelfInput {
        shelf_id:         2,
        revision:         1,
        shelf_width_mm:   1200,
        product_width_mm: 100,
        reserved:         crate::Buff![ShelfSpan { start_mm: 500, width_mm: 200 }],
        demand_events:    crate::Buff![11, 0],
        delivery_events:  crate::Buff![0, 10],
    }).unwrap();
    jeeves_assert_eq!( ctx, signed.Capacity(), 10);
    jeeves_assert_eq!( ctx, signed.Samples()[1].sold, 10);
    jeeves_assert_eq!( ctx, signed.Samples()[1].missed, 1);
    jeeves_assert_eq!( ctx, signed.Samples()[1].remaining, 0);
    jeeves_assert_eq!( ctx, signed.Samples()[2].accepted_deliveries, 10);
    jeeves_assert_eq!( ctx, signed.Samples()[2].rejected_deliveries, 0);
    jeeves_assert_eq!( ctx, signed.Samples()[2].remaining, 10);
    jeeves_assert!( ctx, signed.Replay().is_ok());
});

jeeves_test!( Shelf, ShelfRejectsInvalidLayouts, |ctx| {
    let     base = ShelfInput {
        shelf_id:         3,
        revision:         1,
        shelf_width_mm:   1200,
        product_width_mm: 100,
        reserved:         Buff::New(),
        demand_events:    Buff::New(),
        delivery_events:  Buff::New(),
    };
    let mut zero = base.clone();
    zero.product_width_mm = 0;
    jeeves_assert!( ctx, ShelfRun::Run( zero).is_err());

    let mut overflow = base.clone();
    overflow.reserved = crate::Buff![ShelfSpan { start_mm: 1100, width_mm: 200 }];
    jeeves_assert!( ctx, ShelfRun::Run( overflow).is_err());

    let mut overlap = base;
    overlap.reserved = crate::Buff![
        ShelfSpan { start_mm: 100, width_mm: 200 },
        ShelfSpan { start_mm: 250, width_mm: 100 },
    ];
    jeeves_assert!( ctx, ShelfRun::Run( overlap).is_err());
});

//-------------------------------------------------------------------------------------------------
