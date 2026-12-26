// trajectory.rs ----------------------------------------------------------------------------------
//! Reference offline molecular trajectory container with stable atom IDs and pair-distance queries.

use crate::silo::{ Arr, Buff, Stash };

// Validates frame ordering, atom identity stability, and finite coordinates.
// Provides no predictive chemistry model; geometry comes from offline reference outputs.

//-------------------------------------------------------------------------------------------------

/// One atom's position in a single trajectory frame, in the trajectory's declared length unit.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct AtomCoord
{
    pub atom_id:   u32,
    pub position:  [f64; 3],
}

/// One timestamped frame holding sorted, unique atom coordinates.
#[derive( Clone, Debug, PartialEq)]
pub struct TrajectoryFrame
{
    pub frame_index:  u32,
    pub time_ps:      f64,
    pub atoms:        Buff< AtomCoord>,
}

/// Owns a validated sequence of frames with stable atom identities and explicit length units.
#[derive( Clone, Debug, PartialEq)]
pub struct Trajectory
{
    _Units:   String,
    _Frames:  Buff< TrajectoryFrame>,
}

impl Trajectory
{
    pub fn  Units( &self) -> &str { &self._Units }

    pub fn  Frames( &self) -> Arr< '_, TrajectoryFrame> { self._Frames.Arr() }

    /// Validate units, strictly increasing timestamps, finite positions, and consistent atom IDs.
    pub fn  New( units: impl Into< String>, frames: Buff< TrajectoryFrame>) -> Result< Self, String>
    {
        let     units = units.into();
        if units.trim().is_empty()
        {
            return Err( "Trajectory length units must not be empty".into());
        }
        if frames.IsEmpty()
        {
            return Err( "Trajectory must contain at least one frame".into());
        }
        let     expected_atoms = frames[0].atoms.Size();
        if expected_atoms == 0
        {
            return Err( "Trajectory frames must contain at least one atom".into());
        }
        let mut prev_time = f64::NEG_INFINITY;
        let mut f = 0u32;
        while f < frames.Size()
        {
            let     frame = &frames[f];
            if !frame.time_ps.is_finite() || frame.time_ps <= prev_time
            {
                return Err( format!( "Trajectory frame {} has non-finite or non-increasing timestamp", frame.frame_index));
            }
            if frame.atoms.Size() != expected_atoms
            {
                return Err( format!( "Trajectory frame {} changed atom count", frame.frame_index));
            }
            let mut a = 0u32;
            while a < expected_atoms
            {
                let     atom = frame.atoms[a];
                if !atom.position.iter().all( |x| x.is_finite())
                {
                    return Err( format!( "Non-finite position for atom {} in frame {}", atom.atom_id, frame.frame_index));
                }
                if a > 0 && frame.atoms[a - 1].atom_id >= atom.atom_id
                {
                    return Err( format!( "Atom IDs must be strictly ascending in frame {}", frame.frame_index));
                }
                if f > 0 && atom.atom_id != frames[0].atoms[a].atom_id
                {
                    return Err( format!( "Atom identity mismatch at slot {a} in frame {}", frame.frame_index));
                }
                a += 1;
            }
            prev_time = frame.time_ps;
            f += 1;
        }
        Ok( Self { _Units: units, _Frames: frames })
    }

    // Atom order was verified at construction. Resolve each requested ID exactly once.
    fn  AtomSlot( &self, atomId: u32) -> Result< u32, String>
    {
        let     atoms = &self._Frames[0].atoms;
        atoms.USeg().BinarySearch( |i| atoms[i].atom_id.cmp( &atomId))
            .map_err( |_| format!( "Atom {atomId} not found in trajectory"))
    }

    /// Compute distances in the declared length unit. Reject an unrepresentable difference.
    pub fn  PairDistanceSeries( &self, atomA: u32, atomB: u32) -> Result< Buff< ( f64, f64)>, String>
    {
        let     first = self.AtomSlot( atomA)?;
        let     second = self.AtomSlot( atomB)?;
        let mut pairs = Stash::WithCapacity( self._Frames.Size());
        let mut i = 0;
        while i < self._Frames.Size()
        {
            let     frame = &self._Frames[i];
            let     a = frame.atoms[first].position;
            let     b = frame.atoms[second].position;
            let     distance = ( b[0] - a[0]).hypot( b[1] - a[1]).hypot( b[2] - a[2]);
            if !distance.is_finite()
            {
                return Err( format!( "Distance for atoms {atomA} and {atomB} exceeds f64 in frame {}", frame.frame_index));
            }
            pairs.Push( ( frame.time_ps, distance));
            i += 1;
        }
        Ok( pairs.IntoBuff())
    }
}

//-------------------------------------------------------------------------------------------------
