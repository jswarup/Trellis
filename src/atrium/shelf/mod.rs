// mod.rs -----------------------------------------------------------------------------------------
//! Retail shelf-space layout validation, demand/replenishment simulation, and replay.

use crate::silo::{ Arr, Buff, Stash };

mod recording;

#[cfg( feature = "tests")]
mod _tests;

// All lengths are in millimetres. Opening stock plus accepted deliveries equals sold plus remaining.

//-------------------------------------------------------------------------------------------------

/// A reserved span on a shelf (for example, a sign or divider) in millimetres.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShelfSpan
{
    pub start_mm:  u32,
    pub width_mm:  u32,
}

/// Complete layout and demand specification for one shelf experiment.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct ShelfInput
{
    pub shelf_id:          u32,
    pub revision:          u64,
    pub shelf_width_mm:    u32,
    pub product_width_mm:  u32,
    pub reserved:          Buff< ShelfSpan>,
    pub demand_events:     Buff< u32>,
    pub delivery_events:   Buff< u32>,
}

/// An uninterrupted interval of usable shelf, including any leftover width at the right.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShelfBay
{
    pub start_mm:  u32,
    pub width_mm:  u32,
    pub capacity:  u32,
}

/// Stock counts after one demand/delivery event pair.
#[derive( Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShelfSample
{
    pub step:                 u32,
    pub sold:                 u32,
    pub missed:               u32,
    pub accepted_deliveries:  u32,
    pub rejected_deliveries:  u32,
    pub remaining:            u32,
}

/// Owns the immutable layout specification, derived capacity, and verified trace.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct ShelfRun
{
    _Input:     ShelfInput,
    _Bays:      Buff< ShelfBay>,
    _Capacity:  u32,
    _Samples:   Buff< ShelfSample>,
}

impl ShelfRun
{
    pub fn  Input( &self) -> &ShelfInput { &self._Input }

    pub fn  Bays( &self) -> Arr< '_, ShelfBay> { self._Bays.Arr() }

    pub fn  Capacity( &self) -> u32 { self._Capacity }

    pub fn  Samples( &self) -> Arr< '_, ShelfSample> { self._Samples.Arr() }

    // A product must fit entirely between reservations. Retain even the gaps too narrow to use.
    fn  Layout( input: &ShelfInput) -> Result< ( Buff< ShelfBay>, u32), String>
    {
        if input.shelf_width_mm == 0 || input.product_width_mm == 0
        {
            return Err( "Shelf and product widths must be positive millimetres".into());
        }
        let mut spans = input.reserved.clone();
        spans.MutArr().QSort( |a, b| a.start_mm < b.start_mm);
        let mut bays = Stash::WithCapacity( spans.Size().saturating_add( 1));
        let mut capacity = 0;
        let mut gap = |start: u32, end: u32| {
            if start < end
            {
                let     width = end - start;
                let     slots = width / input.product_width_mm;
                bays.Push( ShelfBay { start_mm: start, width_mm: width, capacity: slots });
                capacity += slots;
            }
        };
        let mut cursor = 0;
        let mut i = 0;
        while i < spans.Size()
        {
            let     span = spans[i];
            if span.width_mm == 0 || span.start_mm < cursor
            {
                return Err( format!( "Invalid or overlapping reservation at {} mm", span.start_mm));
            }
            let     end = span.start_mm.checked_add( span.width_mm)
                .filter( |&end| end <= input.shelf_width_mm)
                .ok_or_else( || format!( "Reservation at {} mm exceeds shelf width", span.start_mm))?;
            gap( cursor, span.start_mm);
            cursor = end;
            i += 1;
        }
        gap( cursor, input.shelf_width_mm);
        Ok( ( bays.IntoBuff(), capacity))
    }

    /// Compute capacity, simulate starting full through demand and delivery events, and verify stock conservation.
    pub fn  Run( input: ShelfInput) -> Result< Self, String>
    {
        let     ( bays, capacity) = Self::Layout( &input)?;
        let     steps = input.demand_events.Size().max( input.delivery_events.Size());
        let     rows = steps.checked_add( 1).ok_or( "Too many shelf events")?;
        let mut samples = Stash::WithCapacity( rows);
        let mut state = ShelfSample { remaining: capacity, ..ShelfSample::default() };
        samples.Push( state);
        let mut step = 1;
        while step <= steps
        {
            let     add = |total: u32, count: u32, field: &str| {
                total.checked_add( count).ok_or_else( || format!( "Shelf {} {field} exceeds u32 at step {step}", input.shelf_id))
            };
            let     demand = input.demand_events.Arr().Get( step - 1).copied().unwrap_or( 0);
            let     sold = state.remaining.min( demand);
            state.remaining -= sold;
            state.sold = add( state.sold, sold, "sales")?;
            state.missed = add( state.missed, demand - sold, "missed demand")?;

            let     delivery = input.delivery_events.Arr().Get( step - 1).copied().unwrap_or( 0);
            let     accepted = delivery.min( capacity - state.remaining);
            state.remaining += accepted;
            state.accepted_deliveries = add( state.accepted_deliveries, accepted, "accepted deliveries")?;
            state.rejected_deliveries = add( state.rejected_deliveries, delivery - accepted, "rejected deliveries")?;
            if u64::from( capacity) + u64::from( state.accepted_deliveries) != u64::from( state.sold) + u64::from( state.remaining)
            {
                return Err( format!( "Shelf stock conservation failed at step {step}"));
            }
            state.step = step;
            samples.Push( state);
            step += 1;
        }
        Ok( Self { _Input: input, _Bays: bays, _Capacity: capacity, _Samples: samples.IntoBuff() })
    }

    /// Recompute from the immutable layout snapshot and verify every sample matches exactly.
    pub fn  Replay( &self) -> Result< (), String>
    {
        let     replayed = Self::Run( self._Input.clone())?;
        if replayed != *self
        {
            return Err( "Shelf simulation replay differs from recorded trace".into());
        }
        Ok(())
    }
}

//-------------------------------------------------------------------------------------------------
