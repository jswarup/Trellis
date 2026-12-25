// recording.rs -----------------------------------------------------------------------------------
//! Self-contained Flux recording for a retail shelf layout and its verified trace.

use super::{ ShelfInput, ShelfRun, ShelfSpan, ShelfSample };
use crate::atrium::recording::IRecordedSample;
use crate::flux::{ FluxFile, FluxValue as V };
use crate::silo::Buff;

const SCHEMA: &str = "trellis.shelf-space";

//-------------------------------------------------------------------------------------------------

impl IRecordedSample for ShelfSample
{
    // Preserve the version 1 field order.
    fn  Row( &self) -> V
    {
        let     row = [self.step, self.sold, self.missed, self.accepted_deliveries, self.rejected_deliveries, self.remaining];
        V::Array( Buff::FromDispenser( 6, |j| V::U64( row[j as usize].into())))
    }
}

//-------------------------------------------------------------------------------------------------

impl ShelfRun
{
    /// Encode the shelf layout, demand/delivery events, capacity, and trace into a Flux file.
    pub fn  File( &self) -> Result< FluxFile, String>
    {
        let     input = self.Input();
        let     reserved = V::Array( Buff::FromDispenser( input.reserved.Size(), |i| {
            let     s = input.reserved[i];
            V::Array( crate::Buff![V::U64( s.start_mm.into()), V::U64( s.width_mm.into())])
        }));
        let     demands = V::Array( Buff::FromDispenser( input.demand_events.Size(), |i| {
            V::U64( input.demand_events[i].into())
        }));
        let     deliveries = V::Array( Buff::FromDispenser( input.delivery_events.Size(), |i| {
            V::U64( input.delivery_events[i].into())
        }));
        let     payload = V::Record( crate::Buff![
            ( "Shelf", V::U64( input.shelf_id.into())),
            ( "Revision", V::U64( input.revision)),
            ( "ShelfWidthMm", V::U64( input.shelf_width_mm.into())),
            ( "ProductWidthMm", V::U64( input.product_width_mm.into())),
            ( "Reserved", reserved),
            ( "Demand", demands),
            ( "Deliveries", deliveries),
            ( "Capacity", V::U64( self.Capacity().into())),
            ( "Rows", ShelfSample::Rows( self.Samples())),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, payload)?)
    }

    /// Decode a shelf recording and accept it only after exact replay reproduces every count.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     metadata = file.Metadata();
        if metadata.Get( "Schema")?.Text()? != SCHEMA || metadata.Get( "SchemaVersion")?.UInt()? != 1
        {
            return Err( "Expected a trellis.shelf-space version 1 recording".into());
        }
        let     data = file.Payload();
        let     count = |key| -> Result< u32, String> {
            u32::try_from( data.Get( key)?.UInt()?).map_err( |_| format!( "Invalid shelf field {key}"))
        };
        let     u32_list = |key| -> Result< Buff< u32>, String> {
            let     items = data.Get( key)?.Items().map_err( |_| format!( "Invalid shelf list {key}"))?;
            let mut out = crate::silo::Stash::WithCapacity( items.Size());
            let mut i = 0u32;
            while i < items.Size()
            {
                out.Push( u32::try_from( items[i].UInt()?).map_err( |_| format!( "Invalid value in {key}"))?);
                i += 1;
            }
            Ok( out.IntoBuff())
        };
        let     res_items = data.Get( "Reserved")?.Items().map_err( |_| "Invalid shelf Reserved list")?;
        let mut reserved = crate::silo::Stash::WithCapacity( res_items.Size());
        let mut i = 0u32;
        while i < res_items.Size()
        {
            let     pair = res_items[i].Items().map_err( |_| "Invalid reserved span pair")?;
            if pair.Size() != 2
            {
                return Err( "Expected [start_mm, width_mm] for reserved span".into());
            }
            let     start_mm = u32::try_from( pair[0].UInt()?).map_err( |_| "Invalid span start")?;
            let     width_mm = u32::try_from( pair[1].UInt()?).map_err( |_| "Invalid span width")?;
            reserved.Push( ShelfSpan { start_mm, width_mm });
            i += 1;
        }
        let     run = Self::Run( ShelfInput {
            shelf_id:         count( "Shelf")?,
            revision:         data.Get( "Revision")?.UInt()?,
            shelf_width_mm:   count( "ShelfWidthMm")?,
            product_width_mm: count( "ProductWidthMm")?,
            reserved:         reserved.IntoBuff(),
            demand_events:    u32_list( "Demand")?,
            delivery_events:  u32_list( "Deliveries")?,
        })?;
        if count( "Capacity")? != run.Capacity()
        {
            return Err( "Recorded shelf capacity disagrees with replay".into());
        }
        ShelfSample::VerifyRows( run.Samples(), data.Get( "Rows")?, SCHEMA)?;
        Ok( run)
    }
}

//-------------------------------------------------------------------------------------------------
