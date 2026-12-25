// surface.rs -------------------------------------------------------------------------------------
use std::f64::consts::FRAC_PI_2;

use super::curve::{ AZIMUTH_AMBIGUITY_REL, AzimuthWithScale, ProjectionScale };
use super::frame::Length;
use super::{ Finite, Frame3, GeomError, Point3, Radius, Vector3 };

// Untrimmed analytic surfaces. The natural normal follows du cross dv at regular points.

//-------------------------------------------------------------------------------------------------

/// Two parameters in a surface's own coordinates.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Uv
{
    pub u:   f64,
    pub v:   f64,
}

/// A surface point, first partial derivatives and the outward or positive unit normal.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSample
{
    pub point:    Point3,
    pub du:       Vector3,
    pub dv:       Vector3,
    pub normal:   Vector3,
}

/// Evaluate a surface, find a closest point's parameters and measure signed distance.
pub trait ISurface3
{
    // Evaluate in native coordinates, retaining derivatives for downstream calculations.
    fn  Eval( &self, uv: Uv) -> Result< SurfaceSample, GeomError>;

    // Return principal parameters or an error when several closest points exist.
    fn  Project( &self, point: Point3) -> Result< Uv, GeomError>;

    // Return positive distance on the normal side, including outside a closed surface.
    fn  SignedDistance( &self, point: Point3) -> Result< f64, GeomError>;
}

//-------------------------------------------------------------------------------------------------

/// The XY plane of a rigid frame, with distances along X and Y as parameters.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Plane3
{
    _Frame:   Frame3,
}

impl Plane3
{
    // Use the frame's positive Z axis as the plane normal.
    pub fn  New( frame: Frame3) -> Self
    {
        return Self { _Frame: frame };
    }

    pub fn  Frame( self) -> Frame3 { self._Frame }
}

impl ISurface3 for Plane3
{
    // Lift a planar coordinate into model space.
    fn  Eval( &self, uv: Uv) -> Result< SurfaceSample, GeomError>
    {
        let     f = self._Frame;
        let     point = f.ToWorld( Point3::New( uv.u, uv.v, 0.0)).Checked()?;
        return Ok( SurfaceSample { point, du: f.X(), dv: f.Y(), normal: f.Z() });
    }

    // Drop the perpendicular component.
    fn  Project( &self, point: Point3) -> Result< Uv, GeomError>
    {
        let     p = self._Frame.ToLocal( point).Checked()?;
        return Ok( Uv { u: p.x, v: p.y });
    }

    // Measure along the frame normal.
    fn  SignedDistance( &self, point: Point3) -> Result< f64, GeomError>
    {
        return Finite( self._Frame.ToLocal( point).z);
    }
}

//-------------------------------------------------------------------------------------------------

/// An infinite circular cylinder around local Z. U is azimuth and V is axial distance.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Cylinder3
{
    _Frame:    Frame3,
    _Radius:   f64,
}

impl Cylinder3
{
    // Place the cylinder's zero-height circle in the frame's XY plane.
    pub fn  New( frame: Frame3, radius: f64) -> Result< Self, GeomError>
    {
        return Ok( Self { _Frame: frame, _Radius: Radius( radius)? });
    }

    pub fn  Frame( self) -> Frame3 { self._Frame }

    pub fn  Radius( self) -> f64 { self._Radius }
}

impl ISurface3 for Cylinder3
{
    // Combine circular motion and axial translation.
    fn  Eval( &self, uv: Uv) -> Result< SurfaceSample, GeomError>
    {
        let     f = self._Frame;
        let     ( radial, tangent) = Polar( f, uv.u)?;
        let     point = ( f.Origin() + ( radial * self._Radius + f.Z() * Finite( uv.v)?)).Checked()?;
        return Ok( SurfaceSample { point, du: tangent * self._Radius, dv: f.Z(), normal: radial });
    }

    // All azimuths are equally close on the axis.
    fn  Project( &self, point: Point3) -> Result< Uv, GeomError>
    {
        let     p = self._Frame.ToLocal( point).Checked()?;
        let     scale = ProjectionScale( self._Frame, p.z, self._Radius);
        return Ok( Uv { u: AzimuthWithScale( p.x, p.y, scale)?, v: p.z });
    }

    // Subtract the radius from the perpendicular distance to the axis.
    fn  SignedDistance( &self, point: Point3) -> Result< f64, GeomError>
    {
        let     p = self._Frame.ToLocal( point).Checked()?;
        return Finite( p.x.hypot( p.y) - self._Radius);
    }
}

//-------------------------------------------------------------------------------------------------

/// A sphere about the frame origin. U is longitude and V is latitude in radians.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Sphere3
{
    _Frame:    Frame3,
    _Radius:   f64,
}

impl Sphere3
{
    // Define the equator and zero meridian with a frame.
    pub fn  New( frame: Frame3, radius: f64) -> Result< Self, GeomError>
    {
        return Ok( Self { _Frame: frame, _Radius: Radius( radius)? });
    }

    pub fn  Frame( self) -> Frame3 { self._Frame }

    pub fn  Radius( self) -> f64 { self._Radius }
}

impl ISurface3 for Sphere3
{
    // Keep the normal well-defined even where the longitude derivative vanishes.
    fn  Eval( &self, uv: Uv) -> Result< SurfaceSample, GeomError>
    {
        if Finite( uv.v)?.abs() > FRAC_PI_2 {
            return Err( GeomError::OutsideDomain);
        }
        let     f = self._Frame;
        let     ( radial, tangent) = Polar( f, uv.u)?;
        let     sin = uv.v.sin();
        let     cos = if uv.v.abs() == FRAC_PI_2 { 0.0 } else { uv.v.cos() };
        let     normal = radial * cos + f.Z() * sin;
        let     point = ( f.Origin() + normal * self._Radius).Checked()?;
        let     du = tangent * ( self._Radius * cos);
        let     dv = ( f.Z() * cos - radial * sin) * self._Radius;
        return Ok( SurfaceSample { point, du, dv, normal });
    }

    // The poles have a unique closest point. Choose zero longitude there.
    fn  Project( &self, point: Point3) -> Result< Uv, GeomError>
    {
        let     p = self._Frame.ToLocal( point).Checked()?;
        let     radial = Finite( p.x.hypot( p.y))?;
        let     scale = ProjectionScale( self._Frame, p.z, self._Radius);
        let     limit = Finite( scale)?.max( 0.0) * AZIMUTH_AMBIGUITY_REL;
        if radial <= limit && p.z.abs() <= limit {
            return Err( GeomError::AmbiguousProjection);
        }
        let     u = if radial <= limit { 0.0 } else { AzimuthWithScale( p.x, p.y, scale)? };
        return Ok( Uv { u, v: p.z.atan2( radial) });
    }

    // Measure radial separation without relying on projection at the center.
    fn  SignedDistance( &self, point: Point3) -> Result< f64, GeomError>
    {
        return Finite( Length( point.Checked()? - self._Frame.Origin()) - self._Radius);
    }
}

// Rotate the frame's XY basis by the azimuth.
fn  Polar( frame: Frame3, angle: f64) -> Result< ( Vector3, Vector3), GeomError>
{
    let     ( sin, cos) = Finite( angle)?.sin_cos();
    return Ok( ( frame.X() * cos + frame.Y() * sin, frame.Y() * cos - frame.X() * sin));
}

//-------------------------------------------------------------------------------------------------
