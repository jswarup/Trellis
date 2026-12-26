// recording.rs -----------------------------------------------------------------------------------
//! Self-contained Flux recording for a synthetic aggregate time series with uncertainty bands.

use super::{ AggregateSeries, SeriesBand };
use crate::flux::{ FluxFile, FluxValue as V };
use crate::silo::{ Buff, Stash };

const SCHEMA: &str = "trellis.aggregate-series";

//-------------------------------------------------------------------------------------------------

impl AggregateSeries
{
    /// Encode provenance metadata and uncertainty bands into a Flux file.
    pub fn  File( &self) -> Result< FluxFile, String>
    {
        let     points = V::Array( Buff::FromDispenser( self.Points().Size(), |i| {
            let     p = self.Points()[i];
            V::Array( crate::Buff![V::F64( p.time), V::F64( p.mean), V::F64( p.low), V::F64( p.high)])
        }));
        let     payload = V::Record( crate::Buff![
            ( "Id", V::String( self.Id().into())),
            ( "Question", V::String( self.Question().into())),
            ( "Source", V::String( self.Source().into())),
            ( "Units", V::String( self.Units().into())),
            ( "Points", points),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, payload)?)
    }

    /// Decode and strictly revalidate an aggregate series recording.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     metadata = file.Metadata();
        if metadata.Get( "Schema")?.Text()? != SCHEMA || metadata.Get( "SchemaVersion")?.UInt()? != 1
        {
            return Err( "Expected a trellis.aggregate-series version 1 recording".into());
        }
        let     data = file.Payload();
        let     rows = data.Get( "Points")?.Items().map_err( |_| "Invalid Points list")?;
        let mut points = Stash::WithCapacity( rows.Size());
        let mut i = 0u32;
        while i < rows.Size()
        {
            let     r = rows[i].Items().map_err( |_| "Invalid series point row")?;
            if r.Size() != 4
            {
                return Err( "Expected [time, mean, low, high] per series point".into());
            }
            points.Push( SeriesBand {
                time: r[0].Real()?,
                mean: r[1].Real()?,
                low:  r[2].Real()?,
                high: r[3].Real()?,
            });
            i += 1;
        }
        Self::New(
            data.Get( "Id")?.Text()?,
            data.Get( "Question")?.Text()?,
            data.Get( "Source")?.Text()?,
            data.Get( "Units")?.Text()?,
            points.IntoBuff(),
        )
    }
}

//-------------------------------------------------------------------------------------------------
