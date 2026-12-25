// wall_check.rs ----------------------------------------------------------------------------------
//! Outer wall checks shared by the viewer and the in-process headless host.

use super::{ Extrusion, ExtrusionFace, SketchPoint };
use crate::silo::{ Buff, IArr, Stash };
use crate::xeom::Point3;

// Measurements are independent of the active camera, display triangles and selected rule.

//-------------------------------------------------------------------------------------------------

/// Sampled curves can inform inspection but cannot verify the limit.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallStatus
{
    Thin,
    MeetsMinimum,
    Sampled,
}

impl WallStatus
{
    // Stable identifiers for programmatic consumers, independent of viewer wording.
    pub fn  Code( self) -> &'static str
    {
        match self {
            Self::Thin => "wall.too_thin",
            Self::MeetsMinimum => "wall.meets_minimum",
            Self::Sampled => "wall.sampled",
        }
    }
}

/// Evidence at mid-depth. A radius limit applies only to this wall at the current bore centre.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct WallCheck
{
    pub status:         WallStatus,
    pub bore:           ExtrusionFace,
    pub wall:           ExtrusionFace,
    pub bore_point:     Point3,
    pub wall_point:     Point3,
    pub measured:       f64,
    pub shortfall:      f64,
    pub radius:         f64,
    pub radius_limit:   Option< f64>,
}

/// One rule applied to every circular hole in one model revision.
/// An empty set means there were no circular holes to check.
#[derive( Clone, Debug, PartialEq)]
pub struct WallReport
{
    pub model_id:   u64,
    pub revision:   u64,
    pub units:      String,
    pub minimum:    f64,
    pub checks:     Buff< WallCheck>,
}

//-------------------------------------------------------------------------------------------------

impl WallReport
{
    // A wall can border more than one bore. Only bind an unambiguous selection.
    pub fn  ForFace( &self, face: ExtrusionFace) -> Option< WallCheck>
    {
        let mut found = None;
        self.checks.Span( |check| {
            if check.bore == face || check.wall == face {
                if found.is_some() {
                    found = None;
                    return false;
                }
                found = Some( *check);
            }
            true
        });
        found
    }
}

//-------------------------------------------------------------------------------------------------

impl Extrusion
{
    // Use the distances in sketch space before translating the witnesses to world coordinates.
    pub fn  CheckWalls( &self, modelId: u64, minimum: f64) -> Result< WallReport, String>
    {
        if !minimum.is_finite() || minimum < 0.0 || self.Units().trim().is_empty() {
            return Err( "A wall check needs model units and a finite nonnegative minimum".into());
        }
        let     world = |p: SketchPoint| self.Frame().ToWorld( Point3::New( p._X, p._Y, self.Depth() * 0.5));
        let mut checks = Stash::New();
        self.Loops().Traverse( |boundary| {
            let ( Some( pair), Some( circle), Some( measured)) =
                ( boundary.evidence, boundary.circle, boundary.wall_gap) else { return; };
            let     status = if pair.sampled {
                WallStatus::Sampled
            } else if measured < minimum {
                WallStatus::Thin
            } else {
                WallStatus::MeetsMinimum
            };
            let     limit = pair.axis_distance - minimum;
            checks.Push( WallCheck {
                status,
                bore:           ExtrusionFace::Wall { source: boundary.source, edge: 0 },
                wall:           pair.wall,
                bore_point:     world( pair.bore_point),
                wall_point:     world( pair.wall_point),
                measured,
                shortfall:      ( minimum - measured).max( 0.0),
                radius:         circle._Radius,
                radius_limit:   ( status == WallStatus::Thin && limit > crate::xeom::Tolerance::SKETCH.Linear())
                                    .then_some( limit),
            });
        });
        Ok( WallReport { model_id: modelId, revision: self.Revision(), units: self.Units().into(),
                         minimum, checks: checks.IntoBuff() })
    }
}

//-------------------------------------------------------------------------------------------------
