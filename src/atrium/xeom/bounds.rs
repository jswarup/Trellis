// bounds.rs --------------------------------------------------------------------------------------
use crate::silo::{ Arr, IArr };

use super::{ GeomError, Point3, Vector3 };

// Axis-aligned model-space bounds for broad-phase queries in a common frame.

//-------------------------------------------------------------------------------------------------

/// A nonempty closed box. A shared point, edge or face is a valid intersection.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct Bounds3
{
    _Min:   Point3,
    _Max:   Point3,
}

impl Bounds3
{
    // Order two opposite corners independently on each axis.
    pub fn  New( a: Point3, b: Point3) -> Result< Self, GeomError>
    {
        a.Checked()?;
        b.Checked()?;
        return Ok( Self { _Min: Lower( a, b), _Max: Upper( a, b) });
    }

    // Reduce a borrowed point set without retaining the input or allocating storage.
    pub fn  FromPoints( points: Arr< '_, Point3>) -> Result< Self, GeomError>
    {
        let     first = *points.First().ok_or( GeomError::EmptyInput)?;
        let     mut bounds = Self::New( first, first)?;
        let     mut valid = true;
        points.Traverse( |p| {
            valid &= p.Checked().is_ok();
            bounds._Min = Lower( bounds._Min, *p);
            bounds._Max = Upper( bounds._Max, *p);
        });
        if !valid {
            return Err( GeomError::NonFinite);
        }
        return Ok( bounds);
    }

    pub fn  Min( self) -> Point3 { self._Min }

    pub fn  Max( self) -> Point3 { self._Max }

    pub fn  Extent( self) -> Vector3 { self._Max - self._Min }

    // Enclose both boxes in their common frame.
    pub fn  Union( self, other: Self) -> Self
    {
        return Self { _Min: Lower( self._Min, other._Min), _Max: Upper( self._Max, other._Max) };
    }

    // Preserve contact with zero thickness separately from disjoint boxes.
    pub fn  Intersection( self, other: Self) -> Option< Self>
    {
        let     low = Upper( self._Min, other._Min);
        let     high = Lower( self._Max, other._Max);
        if low.x > high.x || low.y > high.y || low.z > high.z {
            return None;
        }
        return Some( Self { _Min: low, _Max: high });
    }
}

// Select the smaller coordinate on each axis.
fn  Lower( a: Point3, b: Point3) -> Point3
{
    return Point3::New( a.x.min( b.x), a.y.min( b.y), a.z.min( b.z));
}

// Select the larger coordinate on each axis.
fn  Upper( a: Point3, b: Point3) -> Point3
{
    return Point3::New( a.x.max( b.x), a.y.max( b.y), a.z.max( b.z));
}

//-------------------------------------------------------------------------------------------------
