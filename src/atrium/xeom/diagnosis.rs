// diagnosis.rs -----------------------------------------------------------------------------------
//! Analytic CAD clearance and axis-alignment diagnosis built on `xeom` primitives.

use super::{
    Cylinder3, Finite, GeomError, IInnerProductSpace, ISurface3, Line3, LineRelation, Plane3, Tolerance,
};

// Analytic wall-gap and axis-alignment checks for CAD/CAE validation without meshing.

//-------------------------------------------------------------------------------------------------

/// Result of checking minimum signed clearance between a planar wall and a cylindrical bore.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallGapReport
{
    pub signed_gap: f64,
    pub passes:     bool,
}

/// Measure the signed gap to a bore parallel to the wall within the sketch angular tolerance.
/// A tilted bore needs a finite interval in CheckWallToCylinderGapInRange.
pub fn  CheckWallToCylinderGap( wall: &Plane3, bore: &Cylinder3, minWall: f64)
    -> Result< WallGapReport, GeomError>
{
    let     alignment = wall.Frame().Z().Dot( &bore.Frame().Z()).abs();
    if alignment > Tolerance::SKETCH.AngularSin()
    {
        return Err( GeomError::OutsideDomain);
    }
    CheckWallToCylinderGapInRange( wall, bore, 0.0, 0.0, minWall)
}

/// The closest point on each circular section lies one projected radius toward the wall.
/// The centre distance is affine in the axial coordinate, so one endpoint gives the minimum.
pub fn  CheckWallToCylinderGapInRange( wall: &Plane3, bore: &Cylinder3, vMin: f64, vMax: f64, minWall: f64)
    -> Result< WallGapReport, GeomError>
{
    if !minWall.is_finite() || minWall < 0.0
    {
        return Err( GeomError::InvalidTolerance);
    }
    if !vMin.is_finite() || !vMax.is_finite() || vMin > vMax
    {
        return Err( GeomError::InvalidTrim);
    }
    let     axis = bore.Frame();
    let     normal = wall.Frame().Z();
    let     slope = normal.Dot( &axis.Z());
    let     v = if slope < 0.0 { vMax } else { vMin };
    let     radius = bore.Radius() * normal.Dot( &axis.X()).hypot( normal.Dot( &axis.Y()));
    let     centre = wall.SignedDistance( axis.Origin())?;
    let     gap = Finite( slope.mul_add( v, centre) - radius)?;
    Ok( WallGapReport { signed_gap: gap, passes: gap >= minWall })
}

/// Classify the geometric relation and minimum separation between two 3D axes.
pub fn CheckAxisAlignment(
    axis_a: &Line3,
    axis_b: &Line3,
    tol: Tolerance,
) -> Result<LineRelation, GeomError>
{
    return axis_a.ClosestTo(*axis_b, tol);
}

//-------------------------------------------------------------------------------------------------
