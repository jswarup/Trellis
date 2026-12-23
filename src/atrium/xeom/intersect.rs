// intersect.rs ------------------------------------------------------------------------------------
use super::frame::Length;
use super::{
    Cylinder3, Finite, GeomError, ICrossProduct, ICurve3, IInnerProductSpace, ISurface3, Line3,
    Plane3, Point3, Sphere3, Tolerance, Vector3,
};

// Intersections of unbounded primitives in one physical frame. No topology is allocated.

//-------------------------------------------------------------------------------------------------

/// A line parameter in model units and the corresponding position.
#[derive( Clone, Copy, Debug, PartialEq)]
pub struct LineHit
{
    pub t:       f64,
    pub point:   Point3,
}

/// Contact classified within the caller's tolerance. Two crossings are ordered by increasing t.
#[derive( Clone, Copy, Debug, PartialEq)]
pub enum LineIntersection
{
    Empty,
    Coincident,
    Crossing( LineHit),
    Tangent( LineHit),
    Pair( LineHit, LineHit),
}

/// Closest approach of two infinite lines, retaining the parameters on both operands.
#[derive( Clone, Copy, Debug, PartialEq)]
pub enum LineRelation
{
    Coincident,
    Parallel { distance: f64 },
    Crossing { first: LineHit, second: LineHit },
    Skew { first: LineHit, second: LineHit, distance: f64 },
}

/// Intersection of two planes, including the two parallel cases.
#[derive( Clone, Copy, Debug, PartialEq)]
pub enum PlaneIntersection
{
    Empty,
    Coincident,
    Line( Line3),
}

impl Plane3
{
    // Move within the first plane perpendicular to the intersection until reaching the second.
    pub fn  IntersectPlane( self, other: Self, tol: Tolerance) -> Result< PlaneIntersection, GeomError>
    {
        let     first = self.Frame();
        let     cross = first.Z().Cross( &other.Frame().Z());
        let     sin = Length( cross);
        let     gap = other.SignedDistance( first.Origin())?;
        if sin <= tol.AngularSin() {
            if gap.abs() <= tol.Linear() {
                return Ok( PlaneIntersection::Coincident);
            }
            return Ok( PlaneIntersection::Empty);
        }
        let     along = cross / sin;
        let     point = first.Origin() + along.Cross( &first.Z()) * ( -gap / sin);
        return Ok( PlaneIntersection::Line( Line3::New( point, along)?));
    }
}

impl Line3
{
    // Retain both the parameter and point so a caller can apply its own trim.
    fn  Hit( self, t: f64) -> Result< LineHit, GeomError>
    {
        return Ok( LineHit { t, point: self.Eval( t)?.point });
    }

    // Solve for the common perpendicular. A near crossing preserves both witnesses for trimming.
    pub fn  ClosestTo( self, other: Self, tol: Tolerance) -> Result< LineRelation, GeomError>
    {
        let     a       = self.Direction();
        let     b       = other.Direction();
        let     offset  = other.Origin() - self.Origin();
        let     cross   = a.Cross( &b);
        let     sin     = Length( cross);
        if sin <= tol.AngularSin() {
            let     distance = Finite( Length( offset.Cross( &a)))?;
            if distance <= tol.Linear() {
                return Ok( LineRelation::Coincident);
            }
            return Ok( LineRelation::Parallel { distance });
        }
        let     normal   = cross / sin;
        let     first    = self.Hit( offset.Cross( &b).Dot( &normal) / sin)?;
        let     second   = other.Hit( offset.Cross( &a).Dot( &normal) / sin)?;
        let     distance = Finite( first.point.Distance( second.point))?;
        if distance <= tol.Linear() {
            return Ok( LineRelation::Crossing { first, second });
        }
        return Ok( LineRelation::Skew { first, second, distance });
    }

    // Compare direction and separation independently for a nearly parallel line.
    pub fn  IntersectPlane( self, plane: Plane3, tol: Tolerance) -> Result< LineIntersection, GeomError>
    {
        let     rate = self.Direction().Dot( &plane.Frame().Z());
        let     gap = plane.SignedDistance( self.Origin())?;
        if rate.abs() <= tol.AngularSin() {
            return Ok( Parallel( gap, tol));
        }
        return Ok( LineIntersection::Crossing( self.Hit( -gap / rate)?));
    }

    // Use distance from the sphere center to the line to avoid subtracting squared lengths.
    pub fn  IntersectSphere( self, sphere: Sphere3, tol: Tolerance) -> Result< LineIntersection, GeomError>
    {
        let     center = sphere.Frame().Origin();
        let     offset = center - self.Origin();
        let     distance = Length( offset.Cross( &self.Direction()));
        return self.Chord( self.Project( center)?, distance, sphere.Radius(), 1.0, tol);
    }

    // Reduce to a circle in the plane perpendicular to the cylinder axis.
    pub fn  IntersectCylinder( self, cylinder: Cylinder3, tol: Tolerance) -> Result< LineIntersection, GeomError>
    {
        let     frame = cylinder.Frame();
        let     p = frame.ToLocal( self.Origin()).Checked()?;
        let     d = frame.ToLocalVector( self.Direction());
        let     speed = d.X().hypot( d.Y());
        if speed <= tol.AngularSin() {
            return Ok( Parallel( cylinder.SignedDistance( self.Origin())?, tol));
        }
        let     unit = Vector3::New3( d.X() / speed, d.Y() / speed, 0.0);
        let     mid = -( p.x * unit.X() + p.y * unit.Y()) / speed;
        let     distance = ( p.x * unit.Y() - p.y * unit.X()).abs();
        return self.Chord( mid, distance, cylinder.Radius(), speed, tol);
    }

    // Factor the half-chord length to preserve precision near tangency.
    fn  Chord( self, mid: f64, distance: f64, radius: f64, speed: f64, tol: Tolerance)
        -> Result< LineIntersection, GeomError>
    {
        let     gap = Finite( distance)? - radius;
        if gap > tol.Linear() {
            return Ok( LineIntersection::Empty);
        }
        if gap.abs() <= tol.Linear() {
            return Ok( LineIntersection::Tangent( self.Hit( mid)?));
        }
        let     half = ( -gap).sqrt() * radius.sqrt() * ( 1.0 + distance / radius).sqrt() / speed;
        let     first = self.Hit( mid - half)?;
        let     second = self.Hit( mid + half)?;
        if first.t == second.t || first.point == second.point {
            return Err( GeomError::UnresolvedHits);
        }
        return Ok( LineIntersection::Pair( first, second));
    }
}

// Resolve a line treated as parallel using its signed separation at the origin.
fn  Parallel( gap: f64, tol: Tolerance) -> LineIntersection
{
    if gap.abs() <= tol.Linear() {
        return LineIntersection::Coincident;
    }
    return LineIntersection::Empty;
}

//-------------------------------------------------------------------------------------------------
