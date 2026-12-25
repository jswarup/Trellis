// recording.rs -----------------------------------------------------------------------------------
//! Self-contained Flux recording for a road and its two gate traces.

use super::{ GatePlan, RoadInput, RoadRun, RoadSample };
use crate::atrium::recording::IRecordedSample;
use crate::fleck::{ LineSegment, SketchPoint };
use crate::flux::{ FluxFile, FluxFileFormat, FluxReadLimits, FluxValue as V };
use std::io::Write;
use std::path::Path;
use crate::silo::Buff;

// The schema fixes the initial condition and the order of admission and service.

const SCHEMA: &str = "trellis.road-gate";

//-------------------------------------------------------------------------------------------------

impl IRecordedSample for RoadSample
{
    // Preserve the version 1 field order.
    fn  Row( &self) -> V
    {
        let     [a, b] = self.gates;
        let     row = [self.second, self.arrived, a.outside, a.on_road, a.departed,
                       b.outside, b.on_road, b.departed];
        V::Array( Buff::FromDispenser( 8, |j| V::U64( row[j as usize].into())))
    }
}

//-------------------------------------------------------------------------------------------------

impl RoadRun
{
    // Capture the model coordinates, units and assumptions independently of any sketch file.
    pub fn  File( &self) -> Result< FluxFile, String>
    {
        let     input = self.Input();
        let     plan = input.plan;
        let     line = input.line;
        let     payload = V::Record( crate::Buff![
            ( "Road", V::U64( input.road_id.into())),
            ( "Revision", V::U64( input.revision)),
            ( "Units", V::String( input.units.clone())),
            ( "StartX", V::F64( line._Start._X)), ( "StartY", V::F64( line._Start._Y)),
            ( "EndX", V::F64( line._End._X)), ( "EndY", V::F64( line._End._Y)),
            ( "StepSeconds", V::U64( Self::STEP_SECONDS.into())),
            ( "Seconds", V::U64( plan.seconds.into())),
            ( "ArrivalsPerSecond", V::U64( plan.arrivals_per_second.into())),
            ( "GateA", V::U64( plan.gates_per_second[0].into())),
            ( "GateB", V::U64( plan.gates_per_second[1].into())),
            ( "MetresPerVehicle", V::F64( plan.metres_per_vehicle)),
            ( "Capacity", V::U64( self.Capacity().into())),
            ( "Rows", RoadSample::Rows( self.Samples())),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, payload)?)
    }

    /// Create a separate recording without overwriting an existing sketch or run.
    pub fn  SaveNew( &self, path: &Path) -> Result< (), String>
    {
        let     format = FluxFileFormat::FromPath( path)?;
        let     bytes = self.File()?.Encode( format)?;
        let mut file = std::fs::File::create_new( path).map_err( |e| format!( "Cannot create {} ({e})", path.display()))?;
        file.write_all( bytes.Arr().into()).and_then( |()| file.sync_all())
            .map_err( |e| format!( "Incomplete recording at {} ({e})", path.display()))
    }

    /// Even the longest trace has only 601 rows of eight counts.
    pub fn  Open( path: &Path) -> Result< Self, String>
    {
        let     limits = FluxReadLimits::Strict().WithMaxFileBytes( 1024 * 1024)
            .WithMaxTotalValues( 8192).WithMaxDepth( 8);
        let     file = FluxFile::ReadWithLimits( path, limits)?;
        Self::FromFile( &file)
    }

    // Decode bounded input first. A trace is accepted only after exact replay.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     metadata = file.Metadata();
        if metadata.Get( "Schema")?.Text()? != SCHEMA || metadata.Get( "SchemaVersion")?.UInt()? != 1 {
            return Err( "Expected a trellis.road-gate version 1 recording".into());
        }
        let     data = file.Payload();
        let     count = |key| -> Result< u32, String> {
            u32::try_from( data.Get( key)?.UInt()?).map_err( |_| format!( "Invalid road field {key}"))
        };
        if count( "StepSeconds")? != Self::STEP_SECONDS {
            return Err( "Expected one-second road steps".into());
        }
        let     run = Self::Run( RoadInput {
            road_id:    count( "Road")?,
            revision:   data.Get( "Revision")?.UInt()?,
            units:      data.Get( "Units")?.Text()?.into(),
            line:       LineSegment::New(
                SketchPoint::New( data.Get( "StartX")?.Real()?, data.Get( "StartY")?.Real()?),
                SketchPoint::New( data.Get( "EndX")?.Real()?, data.Get( "EndY")?.Real()?)),
            plan:       GatePlan {
                seconds:             count( "Seconds")?,
                arrivals_per_second: count( "ArrivalsPerSecond")?,
                gates_per_second:    [count( "GateA")?, count( "GateB")?],
                metres_per_vehicle:  data.Get( "MetresPerVehicle")?.Real()?,
            },
        })?;
        if count( "Capacity")? != run.Capacity() {
            return Err( "Recorded road capacity disagrees with replay".into());
        }
        RoadSample::VerifyRows( run.Samples(), data.Get( "Rows")?, SCHEMA)?;
        Ok( run)
    }
}

//-------------------------------------------------------------------------------------------------
