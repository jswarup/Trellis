// diagnosis.rs -----------------------------------------------------------------------------------
//! Analytic CAD clearance and axis-alignment diagnosis built on `xeom` primitives.

use super::{
    Cylinder3, GeomError, IInnerProductSpace, ISurface3, Line3, LineRelation, Plane3, Tolerance, Uv,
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

/// Measure signed wall thickness between `wall` and the closest point on `bore` along `-wall.Normal()`.
pub fn CheckWallToCylinderGap(
    wall: &Plane3,
    bore: &Cylinder3,
    min_wall: f64,
) -> Result<WallGapReport, GeomError>
{
    if !min_wall.is_finite() || min_wall < 0.0 {
        return Err(GeomError::InvalidTolerance);
    }
    let dir = -wall.Frame().Z();
    let bore_x = bore.Frame().X();
    let bore_y = bore.Frame().Y();
    let angle = dir.Dot(&bore_y).atan2(dir.Dot(&bore_x));
    let sample = bore.Eval(Uv { u: angle, v: 0.0 })?;
    let signed_gap = wall.SignedDistance(sample.point)?;
    return Ok(WallGapReport {
        signed_gap,
        passes: signed_gap >= min_wall,
    });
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
