// mod.rs -----------------------------------------------------------------------------------------
//! Double-precision analytic geometry in model coordinates. Angles are in radians.
//! The caller owns units, placements and trim choices. Geometry carries no mesh or adjacency.

mod bounds;
mod curve;
pub mod diagnosis;
mod frame;
mod intersect;
mod surface;

#[cfg( feature = "tests")]
mod _tests;

pub use crate::fleck::vex::{ ICrossProduct, IInnerProductSpace, Vex3d as Vector3 };
pub use bounds::Bounds3;
pub use curve::{ CurveSample, Ellipse3, ICurve3, Line3, Trim3 };
pub use diagnosis::{
    CheckAxisAlignment, CheckWallToCylinderGap, CheckWallToCylinderGapInRange, WallGapReport,
};
pub use frame::{ Frame3, Point3 };
pub use intersect::{ LineHit, LineIntersection, LineRelation, PlaneIntersection };
pub use surface::{ Cylinder3, ISurface3, Plane3, Sphere3, SurfaceSample, Uv };

// Shared construction failures and query tolerances for Xeom primitives.

//-------------------------------------------------------------------------------------------------

/// A failed construction or evaluation is distinct from a valid empty intersection.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum GeomError
{
    NonFinite,
    UnresolvedHits,
    ZeroDirection,
    ParallelAxes,
    InvalidFrame,
    InvalidTolerance,
    InvalidRadius,
    InvalidTrim,
    OutsideDomain,
    AmbiguousProjection,
    EmptyInput,
}

/// Absolute length tolerance in model units and the sine of the parallelism angle.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Tolerance
{
    _Linear:      f64,
    _AngularSin:  f64,
}

impl Tolerance
{
    /// Endpoint coincidence for sketch geometry, independent of display chord deviation.
    pub const SKETCH: Self = Self { _Linear: 1e-9, _AngularSin: 1e-12 };

    // Check the two independent thresholds. Zero requests an exact comparison.
    pub fn  New( linear: f64, angularSin: f64) -> Result< Self, GeomError>
    {
        if !linear.is_finite() || linear < 0.0 || !(0.0..1.0).contains( &angularSin) {
            return Err( GeomError::InvalidTolerance);
        }
        return Ok( Self { _Linear: linear, _AngularSin: angularSin });
    }

    pub const fn  Linear( self) -> f64 { self._Linear }

    pub fn  AngularSin( self) -> f64 { self._AngularSin }
}

// Reject non-finite scalar inputs and arithmetic overflow.
fn  Finite( value: f64) -> Result< f64, GeomError>
{
    if !value.is_finite() {
        return Err( GeomError::NonFinite);
    }
    return Ok( value);
}

// Validate a circle, ellipse or surface radius.
fn  Radius( value: f64) -> Result< f64, GeomError>
{
    if Finite( value)? <= 0.0 {
        return Err( GeomError::InvalidRadius);
    }
    return Ok( value);
}

//-------------------------------------------------------------------------------------------------
