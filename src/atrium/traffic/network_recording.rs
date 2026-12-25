// network_recording.rs ---------------------------------------------------------------------------
//! Self-contained Flux recording for a multi-route road network and its verified trace.

use super::network::{ RoadNetworkInput, RoadNetworkRun, RoadNode, SignalPhase, TurnLink, NetworkSample };
use crate::atrium::recording::IRecordedSample;
use crate::flux::{ FluxFile, FluxValue as V };
use crate::silo::{ Buff, Stash };

const SCHEMA: &str = "trellis.road-network";

//-------------------------------------------------------------------------------------------------

impl IRecordedSample for NetworkSample
{
    // Preserve the version 1 field order.
    fn  Row( &self) -> V
    {
        let     nodes = V::Array( Buff::FromDispenser( self.nodes.Size(), |j| {
            let     n = self.nodes[j];
            V::Array( crate::Buff![
                V::U64( n.road_id.into()),
                V::U64( n.outside.into()),
                V::U64( n.on_road.into()),
                V::U64( n.departed.into()),
            ])
        }));
        V::Array( crate::Buff![V::U64( self.step.into()), V::U64( self.arrived), nodes])
    }
}

//-------------------------------------------------------------------------------------------------

impl RoadNetworkRun
{
    /// Encode the complete network topology, signals, horizon, and trace into a Flux file.
    pub fn  File( &self) -> Result< FluxFile, String>
    {
        let     input = self.Input();
        let     nodes = V::Array( Buff::FromDispenser( input.nodes.Size(), |i| {
            let     n = input.nodes[i];
            V::Array( crate::Buff![
                V::U64( n.id.into()),
                V::U64( n.capacity.into()),
                V::U64( n.travel_seconds.into()),
                V::U64( n.external_arrival_per_step.into()),
                V::U64( n.exit_capacity.into()),
                V::U64( n.initial_on_road.into()),
                V::U64( n.initial_outside.into()),
            ])
        }));
        let     links = V::Array( Buff::FromDispenser( input.links.Size(), |i| {
            let     l = input.links[i];
            V::Array( crate::Buff![
                V::U64( l.from_road.into()),
                V::U64( l.to_road.into()),
                V::U64( l.capacity_per_step.into()),
                V::U64( l.priority.into()),
            ])
        }));
        let     signals = V::Array( Buff::FromDispenser( input.signals.Size(), |i| {
            let     s = input.signals[i];
            V::Array( crate::Buff![
                V::U64( s.road_id.into()),
                V::U64( s.period.into()),
                V::U64( s.green_steps.into()),
                V::U64( s.offset.into()),
            ])
        }));
        let     payload = V::Record( crate::Buff![
            ( "Steps", V::U64( input.steps.into())),
            ( "Initial", V::U64( self.InitialVehicles())),
            ( "Nodes", nodes),
            ( "Links", links),
            ( "Signals", signals),
            ( "Rows", NetworkSample::Rows( self.Samples())),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, payload)?)
    }

    /// Decode a network recording and accept it only after exact replay reproduces every count.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     metadata = file.Metadata();
        if metadata.Get( "Schema")?.Text()? != SCHEMA || metadata.Get( "SchemaVersion")?.UInt()? != 1
        {
            return Err( "Expected a trellis.road-network version 1 recording".into());
        }
        let     data = file.Payload();
        let     read_u32 = |v: &V, label: &str| -> Result< u32, String> {
            u32::try_from( v.UInt()?).map_err( |_| format!( "Invalid network field {label}"))
        };
        let     steps = read_u32( data.Get( "Steps")?, "Steps")?;
        let     node_items = data.Get( "Nodes")?.Items().map_err( |_| "Invalid Nodes list")?;
        let mut nodes = Stash::WithCapacity( node_items.Size());
        let mut i = 0u32;
        while i < node_items.Size()
        {
            let     r = node_items[i].Items().map_err( |_| "Invalid node row")?;
            if r.Size() != 7
            {
                return Err( "Expected 7 values per road node".into());
            }
            nodes.Push( RoadNode {
                id:                        read_u32( &r[0], "id")?,
                capacity:                  read_u32( &r[1], "capacity")?,
                travel_seconds:            read_u32( &r[2], "travel_seconds")?,
                external_arrival_per_step: read_u32( &r[3], "external_arrival_per_step")?,
                exit_capacity:             read_u32( &r[4], "exit_capacity")?,
                initial_on_road:           read_u32( &r[5], "initial_on_road")?,
                initial_outside:           read_u32( &r[6], "initial_outside")?,
            });
            i += 1;
        }
        let     link_items = data.Get( "Links")?.Items().map_err( |_| "Invalid Links list")?;
        let mut links = Stash::WithCapacity( link_items.Size());
        let mut j = 0u32;
        while j < link_items.Size()
        {
            let     r = link_items[j].Items().map_err( |_| "Invalid link row")?;
            if r.Size() != 4
            {
                return Err( "Expected 4 values per turn link".into());
            }
            links.Push( TurnLink {
                from_road:         read_u32( &r[0], "from_road")?,
                to_road:           read_u32( &r[1], "to_road")?,
                capacity_per_step: read_u32( &r[2], "capacity_per_step")?,
                priority:          read_u32( &r[3], "priority")?,
            });
            j += 1;
        }
        let     sig_items = data.Get( "Signals")?.Items().map_err( |_| "Invalid Signals list")?;
        let mut signals = Stash::WithCapacity( sig_items.Size());
        let mut k = 0u32;
        while k < sig_items.Size()
        {
            let     r = sig_items[k].Items().map_err( |_| "Invalid signal row")?;
            if r.Size() != 4
            {
                return Err( "Expected 4 values per signal".into());
            }
            signals.Push( SignalPhase {
                road_id:     read_u32( &r[0], "road_id")?,
                period:      read_u32( &r[1], "period")?,
                green_steps: read_u32( &r[2], "green_steps")?,
                offset:      read_u32( &r[3], "offset")?,
            });
            k += 1;
        }
        let     run = Self::Run( RoadNetworkInput {
            nodes:   nodes.IntoBuff(),
            links:   links.IntoBuff(),
            signals: signals.IntoBuff(),
            steps,
        })?;
        if data.Get( "Initial")?.UInt()? != run.InitialVehicles()
        {
            return Err( "Recorded initial vehicle count disagrees with replay".into());
        }
        NetworkSample::VerifyRows( run.Samples(), data.Get( "Rows")?, SCHEMA)?;
        Ok( run)
    }
}

//-------------------------------------------------------------------------------------------------
