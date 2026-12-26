// trajectory_recording.rs ------------------------------------------------------------------------
//! Self-contained Flux recording for an offline molecular trajectory reference.

use super::trajectory::{ AtomCoord, Trajectory, TrajectoryFrame };
use crate::flux::{ FluxFile, FluxValue as V };
use crate::silo::{ Buff, Stash };

const SCHEMA: &str = "trellis.trajectory";

//-------------------------------------------------------------------------------------------------

impl Trajectory
{
    /// Encode units, frame timestamps, and sorted atom coordinates into a Flux file.
    pub fn  File( &self) -> Result< FluxFile, String>
    {
        let     frames = V::Array( Buff::FromDispenser( self.Frames().Size(), |i| {
            let     frame = &self.Frames()[i];
            let     atoms = V::Array( Buff::FromDispenser( frame.atoms.Size(), |j| {
                let     a = frame.atoms[j];
                V::Array( crate::Buff![
                    V::U64( a.atom_id.into()),
                    V::F64( a.position[0]),
                    V::F64( a.position[1]),
                    V::F64( a.position[2]),
                ])
            }));
            V::Record( crate::Buff![
                ( "Index", V::U64( frame.frame_index.into())),
                ( "TimePs", V::F64( frame.time_ps)),
                ( "Atoms", atoms),
            ])
        }));
        let     payload = V::Record( crate::Buff![
            ( "Units", V::String( self.Units().into())),
            ( "Frames", frames),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, payload)?)
    }

    /// Decode and strictly revalidate a trajectory recording.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     metadata = file.Metadata();
        if metadata.Get( "Schema")?.Text()? != SCHEMA || metadata.Get( "SchemaVersion")?.UInt()? != 1
        {
            return Err( "Expected a trellis.trajectory version 1 recording".into());
        }
        let     data = file.Payload();
        let     units = data.Get( "Units")?.Text()?;
        let     frame_items = data.Get( "Frames")?.Items().map_err( |_| "Invalid Frames list")?;
        let mut frames = Stash::WithCapacity( frame_items.Size());
        let mut i = 0u32;
        while i < frame_items.Size()
        {
            let     fv = &frame_items[i];
            let     frame_index = u32::try_from( fv.Get( "Index")?.UInt()?)
                .map_err( |_| "Invalid frame index")?;
            let     time_ps = fv.Get( "TimePs")?.Real()?;
            let     atom_items = fv.Get( "Atoms")?.Items().map_err( |_| "Invalid Atoms list")?;
            let mut atoms = Stash::WithCapacity( atom_items.Size());
            let mut j = 0u32;
            while j < atom_items.Size()
            {
                let     row = atom_items[j].Items().map_err( |_| "Invalid atom row")?;
                if row.Size() != 4
                {
                    return Err( "Expected [atom_id, x, y, z] per atom".into());
                }
                let     atom_id = u32::try_from( row[0].UInt()?).map_err( |_| "Invalid atom ID")?;
                atoms.Push( AtomCoord {
                    atom_id,
                    position: [row[1].Real()?, row[2].Real()?, row[3].Real()?],
                });
                j += 1;
            }
            frames.Push( TrajectoryFrame { frame_index, time_ps, atoms: atoms.IntoBuff() });
            i += 1;
        }
        Self::New( units, frames.IntoBuff())
    }
}

//-------------------------------------------------------------------------------------------------
