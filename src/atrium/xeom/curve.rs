// curve.rs ---------------------------------------------------------------------------------------
use std::f64::consts::TAU;

use super::frame::Unit;
use super::{ Finite, Frame3, GeomError, IInnerProductSpace, Point3, Radius, Vector3 };

// Analytic curves and directed intervals for later use by oriented edges.

//-------------------------------------------------------------------------------------------------

/// A position and first derivative with respect to the caller's parameter.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct CurveSample
{
    pub point:   Point3,
    pub dt:      Vector3,
}

/// Evaluate the point and tangent together, preserving the parameter's speed and sense.
pub trait ICurve3
{
    // Evaluate in the curve's native parameter.
    fn  Eval( &self, t: f64) -> Result< CurveSample, GeomError>;
}

//-------------------------------------------------------------------------------------------------

/// An infinite oriented line parameterized by signed distance from its origin.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Line3
{
    _Origin:      Point3,
    _Direction:   Vector3,
}

impl Line3
{
    // Normalize the direction once so parameters are lengths.
    pub fn  New( origin: Point3, direction: Vector3) -> Result< Self, GeomError>
    {
        return Ok( Self { _Origin: origin.Checked()?, _Direction: Unit( direction)? });
    }

    pub fn  Origin( self) -> Point3 { self._Origin }

    pub fn  Direction( self) -> Vector3 { self._Direction }

    // Return the parameter of the orthogonal projection onto the unbounded line.
    pub fn  Project( self, point: Point3) -> Result< f64, GeomError>
    {
        return Finite( ( point - self._Origin).Dot( &self._Direction));
    }
}

impl ICurve3 for Line3
{
    // Advance by signed distance along the unit direction.
    fn  Eval( &self, t: f64) -> Result< CurveSample, GeomError>
    {
        let     point = ( self._Origin + self._Direction * Finite( t)?).Checked()?;
        return Ok( CurveSample { point, dt: self._Direction });
    }
}

//-------------------------------------------------------------------------------------------------

/// An ellipse in a frame's XY plane. Equal radii describe a circle.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Ellipse3
{
    _Frame:     Frame3,
    _RadiusX:   f64,
    _RadiusY:   f64,
}

impl Ellipse3
{
    // Measure each radius along the corresponding local axis.
    pub fn  New( frame: Frame3, radiusX: f64, radiusY: f64) -> Result< Self, GeomError>
    {
        return Ok( Self { _Frame: frame, _RadiusX: Radius( radiusX)?, _RadiusY: Radius( radiusY)? });
    }

    // Construct a circle with parameter zero along the local X axis.
    pub fn  Circle( frame: Frame3, radius: f64) -> Result< Self, GeomError>
    {
        return Self::New( frame, radius, radius);
    }

    pub fn  Frame( self) -> Frame3 { self._Frame }

    pub fn  Radii( self) -> [f64; 2] { [self._RadiusX, self._RadiusY] }

    // Recover the principal angle of an on-curve point. This is a radial map, not a closest-point solve.
    pub fn  AngleOf( self, point: Point3) -> Result< f64, GeomError>
    {
        let     local = self._Frame.ToLocal( point).Checked()?;
        let     scale = ProjectionScale( self._Frame, local.z, self._RadiusX.min( self._RadiusY));
        AzimuthWithScale( Finite( local.x / self._RadiusX)?, Finite( local.y / self._RadiusY)?,
                          scale / self._RadiusX.min( self._RadiusY))
    }
}

impl ICurve3 for Ellipse3
{
    // Evaluate the periodic parameter in radians, allowing unwrapped intervals.
    fn  Eval( &self, t: f64) -> Result< CurveSample, GeomError>
    {
        let     ( sin, cos) = Finite( t)?.sin_cos();
        let     x = self._Frame.X() * self._RadiusX;
        let     y = self._Frame.Y() * self._RadiusY;
        let     point = ( self._Frame.Origin() + ( x * cos + y * sin)).Checked()?;
        return Ok( CurveSample { point, dt: y * cos - x * sin });
    }
}

// Relative tolerance used to reject near-axis points whose azimuth is numerically ambiguous.
pub(super) const AZIMUTH_AMBIGUITY_REL: f64 = 1e-13;

// Account for the precision lost subtracting a large translated origin or projecting along an axis.
pub(super) fn   ProjectionScale( frame: Frame3, axial: f64, radius: f64) -> f64
{
    let     origin = frame.Origin();
    radius.max( axial.abs()).max( origin.x.abs()).max( origin.y.abs()).max( origin.z.abs())
}

// Select a canonical angle in [0, 2π) for periodic curves and surfaces using a scale-aware tolerance.
pub(super) fn   AzimuthWithScale( x: f64, y: f64, scale: f64) -> Result< f64, GeomError>
{
    let     radial = Finite( x.hypot( y))?;
    let     limit = Finite( scale)?.max( 0.0) * AZIMUTH_AMBIGUITY_REL;
    if radial <= limit {
        return Err( GeomError::AmbiguousProjection);
    }
    let     angle = y.atan2( x).rem_euclid( TAU);
    return Ok( if angle == TAU { 0.0 } else { angle });
}

//-------------------------------------------------------------------------------------------------

/// A borrowed curve interval. Local parameters 0 and 1 map to start and end, in either order.
#[derive( Clone, Copy)]
pub struct Trim3< 'a>
{
    _Curve:   &'a dyn ICurve3,
    _Start:   f64,
    _End:     f64,
}

impl< 'a> Trim3< 'a>
{
    // Require two different evaluable endpoints. A full period may close in space.
    pub fn  New( curve: &'a dyn ICurve3, start: f64, end: f64) -> Result< Self, GeomError>
    {
        if Finite( end - start)? == 0.0 {
            return Err( GeomError::InvalidTrim);
        }
        curve.Eval( start)?;
        curve.Eval( end)?;
        return Ok( Self { _Curve: curve, _Start: start, _End: end });
    }

    pub fn  Start( self) -> f64 { self._Start }

    pub fn  End( self) -> f64 { self._End }

    // Reverse traversal without modifying the underlying curve.
    pub fn  Reversed( self) -> Self
    {
        return Self { _Curve: self._Curve, _Start: self._End, _End: self._Start };
    }
}

impl ICurve3 for Trim3< '_>
{
    // Map the normalized interval to the base curve and differentiate the map.
    fn  Eval( &self, t: f64) -> Result< CurveSample, GeomError>
    {
        if !(0.0..=1.0).contains( &Finite( t)?) {
            return Err( GeomError::OutsideDomain);
        }
        let     span = self._End - self._Start;
        let     param = if t == 1.0 { self._End } else { span.mul_add( t, self._Start) };
        let     sample = self._Curve.Eval( param)?;
        let     dt = sample.dt * span;
        Finite( dt.X())?;
        Finite( dt.Y())?;
        Finite( dt.Z())?;
        return Ok( CurveSample { point: sample.point, dt });
    }
}

//-------------------------------------------------------------------------------------------------
