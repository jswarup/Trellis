// recording.rs -----------------------------------------------------------------------------------
//! Flux rows shared by simulations with a step-zero snapshot and one sample per completed step.

use crate::flux::FluxValue;
use crate::silo::{ Arr, Buff };

// Each domain defines the meaning and order of its fields. Only the trace envelope is shared.

//-------------------------------------------------------------------------------------------------

/// Encode one complete step for storage or exact comparison against a borrowed recording.
pub(super) trait IRecordedSample: Sized
{
    fn  Row( &self) -> FluxValue;

    // Build the whole output only for a writer.
    fn  Rows( samples: Arr< '_, Self>) -> FluxValue
    {
        FluxValue::Array( Buff::FromDispenser( samples.Size(), |i| samples[i].Row()))
    }

    // Compare one row at a time. Stop at the first disagreement, including the initial state.
    fn  VerifyRows( samples: Arr< '_, Self>, recorded: &FluxValue, schema: &str) -> Result< (), String>
    {
        let     rows = recorded.Items().map_err( |_| format!( "{schema} requires an array of rows"))?;
        let     count = samples.Size();
        if rows.Size() != count
        {
            return Err( format!( "{schema} expected {count} rows, found {}", rows.Size()));
        }
        let mut i = 0;
        while i < count
        {
            if rows[i] != samples[i].Row()
            {
                return Err( format!( "{schema} counts disagree with replay at step {i}"));
            }
            i += 1;
        }
        Ok(())
    }
}

//-------------------------------------------------------------------------------------------------
