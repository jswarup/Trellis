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
    _Capacity:  u32,
    _Samples:   Buff< ShelfSample>,
}

impl ShelfRun
{
    pub fn  Input( &self) -> &ShelfInput { &self._Input }

    pub fn  Capacity( &self) -> u32 { self._Capacity }

    pub fn  Samples( &self) -> Arr< '_, ShelfSample> { self._Samples.Arr() }

    // Validate reserved spans (no zero width, overflow, out-of-bounds, or overlap) and return usable width.
    fn  UsableWidth( input: &ShelfInput) -> Result< u32, String>
    {
        if input.shelf_width_mm == 0 || input.product_width_mm == 0
        {
            return Err( "Shelf and product widths must be positive millimetres".into());
        }
        let mut spans = input.reserved.clone();
        spans.MutArr().QSort( |a, b| ( a.start_mm, a.width_mm) < ( b.start_mm, b.width_mm));
        let mut prev_end = 0u32;
        let mut reserved_total = 0u32;
        let mut i = 0u32;
        while i < spans.Size()
        {
            let     span = spans[i];
            if span.width_mm == 0
            {
                return Err( "Reserved shelf span width must be positive".into());
            }
            let     end = span.start_mm.checked_add( span.width_mm)
                .ok_or_else( || String::from( "Reserved shelf span overflows shelf bounds"))?;
            if end > input.shelf_width_mm
            {
                return Err( format!( "Reserved span ending at {end} mm exceeds shelf width {} mm", input.shelf_width_mm));
            }
            if i > 0 && span.start_mm < prev_end
            {
                return Err( "Reserved shelf spans overlap".into());
            }
            prev_end = end;
            reserved_total += span.width_mm;
            i += 1;
        }
        Ok( input.shelf_width_mm - reserved_total)
    }

    /// Compute capacity, simulate starting full through demand and delivery events, and verify stock conservation.
    pub fn  Run( input: ShelfInput) -> Result< Self, String>
    {
        let     usable = Self::UsableWidth( &input)?;
        let     capacity = usable / input.product_width_mm;
        let     steps = input.demand_events.Size().max( input.delivery_events.Size());
        let mut remaining = capacity;
        let mut sold_total = 0u32;
        let mut missed_total = 0u32;
        let mut accepted_total = 0u32;
        let mut rejected_total = 0u32;

        let mut samples = Stash::WithCapacity( steps + 1);
        samples.Push( ShelfSample { step: 0, remaining, ..ShelfSample::default() });
        let mut step = 1u32;
        while step <= steps
        {
            let     demand = input.demand_events.Arr().Get( step - 1).copied().unwrap_or( 0);
            let     sold_now = remaining.min( demand);
            remaining -= sold_now;
            sold_total = sold_total.saturating_add( sold_now);
            missed_total = missed_total.saturating_add( demand - sold_now);

            let     delivery = input.delivery_events.Arr().Get( step - 1).copied().unwrap_or( 0);
            let     free = capacity - remaining;
            let     accepted_now = delivery.min( free);
            remaining += accepted_now;
            accepted_total = accepted_total.saturating_add( accepted_now);
            rejected_total = rejected_total.saturating_add( delivery - accepted_now);

            // Conservation invariant: opening + accepted == sold + remaining.
            if u64::from( capacity) + u64::from( accepted_total) != u64::from( sold_total) + u64::from( remaining)
            {
                return Err( format!( "Shelf stock conservation failed at step {step}"));
            }
            samples.Push( ShelfSample {
                step,
                sold:                sold_total,
                missed:              missed_total,
                accepted_deliveries: accepted_total,
                rejected_deliveries: rejected_total,
                remaining,
            });
            step += 1;
        }
        Ok( Self { _Input: input, _Capacity: capacity, _Samples: samples.IntoBuff() })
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
