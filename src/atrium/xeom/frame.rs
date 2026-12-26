// frame.rs ---------------------------------------------------------------------------------------
use std::ops::{ Add, Sub };

use super::{ Finite, GeomError, ICrossProduct, IInnerProductSpace, Vector3 };

// Model points and rigid, right-handed placements. Only points receive translations.

//-------------------------------------------------------------------------------------------------

/// A location in a caller-selected physical coordinate system.
#[derive( Clone, Copy, Debug, Default, PartialEq)]
pub struct Point3
{
    pub x:   f64,
    pub y:   f64,
    pub z:   f64,
}

impl Point3
{
    pub const ORIGIN: Self = Self::New( 0.0, 0.0, 0.0);

    // Construct a position. Geometry constructors validate the coordinates.
    pub const fn    New( x: f64, y: f64, z: f64) -> Self
    {
        Self { x, y, z }
    }

    // Measure separation without squaring large coordinates.
    pub fn  Distance( self, other: Self) -> f64
    {
        return Length( self - other);
    }

    // Reject invalid coordinates at geometry boundaries.
    pub(super) fn   Checked( self) -> Result< Self, GeomError>
    {
        Finite( self.x)?;
        Finite( self.y)?;
        Finite( self.z)?;
        return Ok( self);
    }
}

impl From< [f64; 3]> for Point3
{
    // Read model coordinates in XYZ order.
    fn  from( p: [f64; 3]) -> Self
    {
        Self::New( p[0], p[1], p[2])
    }
}

impl From< Point3> for [f64; 3]
{
    // Export model coordinates in XYZ order.
    fn  from( p: Point3) -> Self
    {
        [p.x, p.y, p.z]
    }
}

impl Add< Vector3> for Point3
{
    type Output = Self;

    // Translate a location by a displacement.
    fn  add( self, v: Vector3) -> Self
    {
        Self::New( self.x + v.X(), self.y + v.Y(), self.z + v.Z())
    }
}

impl Sub for Point3
{
    type Output = Vector3;

    // Return the displacement from the other point to this one.
    fn  sub( self, other: Self) -> Vector3
    {
        Vector3::New3( self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

// Compute the Euclidean length with scaling at extreme magnitudes.
pub(super) fn   Length( v: Vector3) -> f64
{
    return v.X().hypot( v.Y()).hypot( v.Z());
}

// Scale before normalization so a finite direction of any magnitude is usable.
pub(super) fn   Unit( v: Vector3) -> Result< Vector3, GeomError>
{
    let     scale = Finite( v.X())?.abs().max( Finite( v.Y())?.abs()).max( Finite( v.Z())?.abs());
    if scale == 0.0 {
        return Err( GeomError::ZeroDirection);
    }
    let     scaled = v / scale;
    return Ok( scaled / Length( scaled));
}

//-------------------------------------------------------------------------------------------------

/// A rigid local-to-parent placement with three orthonormal axes.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Frame3
{
    _Origin:   Point3,
    _X:        Vector3,
    _Y:        Vector3,
    _Z:        Vector3,
}

impl Frame3
{
    pub const WORLD: Self = Self {
        _Origin:   Point3::ORIGIN,
        _X:        Vector3::New3( 1.0, 0.0, 0.0),
        _Y:        Vector3::New3( 0.0, 1.0, 0.0),
        _Z:        Vector3::New3( 0.0, 0.0, 1.0),
    };

    // Keep X, then use the component of yHint perpendicular to X to establish the plane.
    pub fn  New( origin: Point3, xAxis: Vector3, yHint: Vector3) -> Result< Self, GeomError>
    {
        let     x = Unit( xAxis)?;
        let     cross = x.Cross( &Unit( yHint)?);
        if Length( cross) <= 64.0 * f64::EPSILON {
            return Err( GeomError::ParallelAxes);
        }
        let     y = Unit( cross.Cross( &x))?;
        return Ok( Self { _Origin: origin.Checked()?, _X: x, _Y: y, _Z: x.Cross( &y) });
    }

    // Validate a recorded rigid basis without rounding its components again on every replay.
    pub(crate) fn  Restore( origin: Point3, x: Vector3, y: Vector3, z: Vector3) -> Result< Self, GeomError>
    {
        let     frame = Self::New( origin, x, y)?;
        let     close = |a: Vector3, b: Vector3| Length( a - b) <= 16.0 * f64::EPSILON;
        if !close( x, frame.X()) || !close( y, frame.Y()) || !close( z, frame.Z())
        {
            return Err( GeomError::InvalidFrame);
        }
        Ok( Self { _Origin: origin, _X: x, _Y: y, _Z: z })
    }

    // Choose a well-separated reference axis to span a plane with the supplied normal.
    pub fn  FromNormal( origin: Point3, normal: Vector3) -> Result< Self, GeomError>
    {
        let     z = Unit( normal)?;
        let     hint = if z.X().abs() < 0.75 { Self::WORLD._X } else { Self::WORLD._Y };
        let     y = z.Cross( &hint);
        return Self::New( origin, y.Cross( &z), y);
    }

    pub fn  Origin( self) -> Point3 { self._Origin }

    pub fn  X( self) -> Vector3 { self._X }

    pub fn  Y( self) -> Vector3 { self._Y }

    pub fn  Z( self) -> Vector3 { self._Z }

    // Rotate a local displacement into parent coordinates.
    pub fn  ToWorldVector( self, v: Vector3) -> Vector3
    {
        return self._X * v.X() + self._Y * v.Y() + self._Z * v.Z();
    }

    // Express a parent displacement in this frame.
    pub fn  ToLocalVector( self, v: Vector3) -> Vector3
    {
        return Vector3::New3( v.Dot( &self._X), v.Dot( &self._Y), v.Dot( &self._Z));
    }

    // Place a local point in parent coordinates.
    pub fn  ToWorld( self, p: Point3) -> Point3
    {
        return self._Origin + self.ToWorldVector( p - Point3::ORIGIN);
    }

    // Undo the translation before applying the inverse rotation.
    pub fn  ToLocal( self, p: Point3) -> Point3
    {
        return Point3::ORIGIN + self.ToLocalVector( p - self._Origin);
    }

    // Place a child frame relative to this parent, preserving a rigid basis.
    pub fn  Compose( self, child: Self) -> Result< Self, GeomError>
    {
        return Self::New( self.ToWorld( child._Origin), self.ToWorldVector( child._X), self.ToWorldVector( child._Y));
    }
}

//-------------------------------------------------------------------------------------------------
