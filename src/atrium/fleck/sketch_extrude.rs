// sketch_extrude.rs ------------------------------------------------------------------------------------------------
//! Solid 3D extrusion engine converting planar 2D sketch profiles into watertight 3D boundary representation meshes.

use crate::fleck::geometry::GeometryAsset;
use crate::fleck::extrusion::{ Extrusion, Profile };
use crate::fleck::sketch::{
    LineSegment, SketchDocument, SketchPlane, SketchPoint, SketchPrimitive,
};
use crate::fleck::sketch_tessellate::SketchTessellate;
use crate::silo::{ Arr, Buff, IArr, IArrMut, Stash, USeg };

// Solid mesh generation by extruding closed sketch profiles along the workplane normal.

const JOIN: f64 = crate::xeom::Tolerance::SKETCH.Linear();
const JOIN_SQ: f64 = JOIN * JOIN;

//-------------------------------------------------------------------------------------------------

/// Groups mesh-building operations for extruding closed sketch profiles.
pub struct SketchExtrude;

impl SketchExtrude
{
    /// Build solid regions from visible closed contours using even-odd nesting.
    pub fn  ExtrudeDocument( doc: &SketchDocument, depth: f64) -> Result< GeometryAsset, String>
    {
        Self::ExtrudeWithTolerance( doc, depth, 0.25)
    }

    /// Control chord deviation in sketch units. Analytic circle measurements keep their radii.
    pub fn  ExtrudeWithTolerance( doc: &SketchDocument, depth: f64, deviation: f64) -> Result< GeometryAsset, String>
    {
        if !deviation.is_finite() || deviation <= 0.0 {
            return Err( "Expected a positive finite chord deviation".into());
        }
        let     profiles = Self::Profiles( doc, deviation, JOIN_SQ, JOIN_SQ);
        Extrusion::Build( profiles.Arr(), doc.Plane(), depth, doc.Units(), doc.Revision())
    }

    /// A standalone polygon has no backing sketch. Its source and revision are both zero.
    pub fn  ExtrudeProfile( profile: Arr< '_, SketchPoint>, plane: &SketchPlane, depth: f64)
        -> Result< GeometryAsset, String>
    {
        let     profile = Profile::New( 0, Self::CleanLoop( profile, JOIN_SQ));
        Extrusion::Build( Arr::from( &[profile]), plane, depth, "", 0)
    }

    /// Preserve the point-only interface used by sweep and revolve.
    pub fn  ExtractClosedProfiles( doc: &SketchDocument) -> Stash< Buff< SketchPoint>>
    {
        // Retain the existing squared endpoint and closing thresholds for sweep and revolve.
        let mut contours = Self::Profiles( doc, 0.25, 1e-6, 1e-9);
        let mut result = Stash::WithCapacity( contours.Size());
        contours.MutArr().TraverseMut( |profile| result.Push( std::mem::take( &mut profile.points)));
        result
    }

    // Preserve entity IDs alongside sampled curves until the topology builder takes over
    fn  Profiles( doc: &SketchDocument, deviation: f64, joinSq: f64, closeSq: f64) -> Stash< Profile>
    {
        let mut profiles = Stash::New();
        let mut segments = Stash::New();
        let     zoom = ( 0.25 / deviation).clamp( 1e-6, 1e6);
        doc.Entities().Traverse( |entity| {
            if !doc.IsExportable( entity) {
                return;
            }
            let     id = entity.Id();
            match entity.Primitive() {
                SketchPrimitive::Circle( circle) => {
                    let     pts = SketchTessellate::TessellateCircle( circle, 0.25, zoom);
                    let mut profile = Profile::New( id, Self::CleanLoop( pts.Arr(), closeSq));
                    profile.circle = Some( *circle);
                    profiles.Push( profile);
                }
                SketchPrimitive::Ellipse( ellipse) if ellipse.IsClosed() => {
                    let     pts = SketchTessellate::TessellateEllipse( ellipse, 0.25, zoom);
                    let mut profile = Profile::New( id, Self::CleanLoop( pts.Arr(), closeSq));
                    profile.faceted = true;
                    profiles.Push( profile);
                }
                SketchPrimitive::Polyline( p) if p._IsClosed && p._PointCount >= 3 => {
                    let     points = doc.PolylinePoints( p._PointOffset, p._PointCount);
                    profiles.Push( Profile::New( id, Self::CleanLoop( points.Arr(), closeSq)));
                }
                SketchPrimitive::Line( line) => segments.Push( ( id, *line, false)),
                SketchPrimitive::Arc( arc) => {
                    let     pts = SketchTessellate::TessellateArc( arc, 0.25, zoom);
                    USeg::FromLen( pts.Size().saturating_sub( 1)).Traverse( |i| {
                        segments.Push( ( id, LineSegment::New( pts[i], pts[i + 1]), true));
                    });
                }
                _ => {}
            }
        });
        Self::TraceCyclesFromSegments( segments.Arr(), joinSq, &mut profiles);
        profiles
    }

    // Remove only an explicit closing vertex
    fn  CleanLoop( pts: Arr< '_, SketchPoint>, closeSq: f64) -> Buff< SketchPoint>
    {
        let     n = pts.Size();
        let     closed = n > 1 && pts[0].DistanceSqTo( pts[n - 1]) < closeSq;
        Buff::FromArr( pts.Slice( 0, n - u32::from( closed)))
    }

    // Follow endpoint matches in either direction. Keep the source of each oriented edge.
    fn  TraceCyclesFromSegments( segments: Arr< '_, ( u32, LineSegment, bool)>, joinSq: f64,
                                 profiles: &mut Stash< Profile>)
    {
        let mut used = Buff::FromDispenser( segments.Size(), |_| false);
        segments.USeg().Traverse( |start| {
            if used[start] {
                return;
            }
            let     ( id, line, arc) = segments[start];
            let mut points = Stash::New();
            let mut sources = Stash::New();
            let mut key = id;
            let mut faceted = arc;
            let mut tip = line._End;
            points.Push( line._Start);
            sources.Push( id);
            used[start] = true;
            while tip.DistanceSqTo( line._Start) >= joinSq {
                let     exhausted = segments.USeg().Span( |i| {
                    if used[i] {
                        return true;
                    }
                    let     ( source, segment, sampled) = segments[i];
                    let     next = if segment._Start.DistanceSqTo( tip) < joinSq {
                        segment._End
                    } else if segment._End.DistanceSqTo( tip) < joinSq {
                        segment._Start
                    } else {
                        return true;
                    };
                    used[i] = true;
                    key = key.min( source);
                    faceted |= sampled;
                    points.Push( tip);
                    sources.Push( source);
                    tip = next;
                    false
                });
                if exhausted {
                    return;
                }
            }
            if points.Size() >= 3 {
                profiles.Push( Profile { source: key, points: points.IntoBuff(), circle: None,
                                         segments: sources.IntoBuff(), faceted });
            }
        });
    }

    // Subtract a common origin before the cross products to retain small translated areas
    pub fn  SignedArea( pts: Arr< '_, SketchPoint>) -> f64
    {
        if pts.Size() < 3 {
            return 0.0;
        }
        let     origin = pts[0];
        let mut twice = 0.0;
        USeg::WithLen( 1, pts.Size() - 2).Traverse( |i| {
            let     a = pts[i];
            let     b = pts[i + 1];
            twice += ( a._X - origin._X) * ( b._Y - origin._Y) - ( a._Y - origin._Y) * ( b._X - origin._X);
        });
        twice * 0.5
    }

    // Triangulate polygon
    pub fn TriangulatePolygon(pts: Arr<'_, SketchPoint>) -> Buff<[u32; 3]>
    {
        let n = pts.Len();
        if n < 3 {
            return Buff::New();
        }
        if n == 3 {
            let mut b = Stash::WithCapacity(1);
            b.Push([0, 1, 2]);
            return b.IntoBuff();
        }

        // Circular doubly-linked index list preallocated once (zero allocations during clipping)
        let mut prev_list: Stash<u32> = Stash::WithCapacity(n);
        let mut next_list: Stash<u32> = Stash::WithCapacity(n);
        let mut i = 0u32;
        while i < n {
            prev_list.Push(if i == 0 { n - 1 } else { i - 1 });
            next_list.Push(if i + 1 == n { 0 } else { i + 1 });
            i += 1;
        }

        let mut triangles: Stash<[u32; 3]> = Stash::WithCapacity(n - 2);
        let mut count = n;
        let mut misses = 0;
        let mut curr = 0u32;

        // A full circuit without a clip cannot make further progress.
        while count > 3 && misses < count {
            let prev = *prev_list.Arr().Get(curr).unwrap();
            let next = *next_list.Arr().Get(curr).unwrap();

            if Self::IsEar(curr, prev, next, pts, next_list.Arr(), count) {
                triangles.Push([prev, curr, next]);
                prev_list[next] = prev;
                next_list[prev] = next;
                count -= 1;
                misses = 0;
            } else {
                misses += 1;
            }
            curr = next;
        }

        if count == 3 {
            let prev = *prev_list.Arr().Get(curr).unwrap();
            let next = *next_list.Arr().Get(curr).unwrap();
            triangles.Push([prev, curr, next]);
        } else if triangles.IsEmpty() {
            // Triangle fan fallback for self-intersecting or complex shapes
            let mut k = 1u32;
            while k + 1 < n {
                triangles.Push([0, k, k + 1]);
                k += 1;
            }
        }

        triangles.IntoBuff()
    }

    // Test whether a polygon corner is a valid ear for triangulation
    fn IsEar(i: u32, prev: u32, next: u32, pts: Arr<'_, SketchPoint>, next_list: Arr<'_, u32>,
             count: u32)
             -> bool
    {
        let a = *pts.Get(prev).unwrap();
        let b = *pts.Get(i).unwrap();
        let c = *pts.Get(next).unwrap();

        // Convexity check: 2D cross product of (b - a) and (c - b)
        let cross = (b._X - a._X) * (c._Y - b._Y) - (b._Y - a._Y) * (c._X - b._X);
        if cross <= 1e-9 {
            return false;
        }

        // Point-in-triangle check for all other remaining vertices
        let mut p_idx = *next_list.Get(next).unwrap();
        let mut checked = 0u32;
        while checked + 3 < count {
            if p_idx != i && p_idx != prev && p_idx != next {
                let p = *pts.Get(p_idx).unwrap();
                // A bridge visits each endpoint twice and both visits share the same vertex.
                if p != a && p != b && p != c && Self::PointInTriangle( p, a, b, c) {
                    return false;
                }
            }
            p_idx = *next_list.Get(p_idx).unwrap();
            checked += 1;
        }
        true
    }

    // Point in triangle
    fn PointInTriangle(p: SketchPoint, a: SketchPoint, b: SketchPoint, c: SketchPoint) -> bool
    {
        let cp1 = (b._X - a._X) * (p._Y - a._Y) - (b._Y - a._Y) * (p._X - a._X);
        let cp2 = (c._X - b._X) * (p._Y - b._Y) - (c._Y - b._Y) * (p._X - b._X);
        let cp3 = (a._X - c._X) * (p._Y - c._Y) - (a._Y - c._Y) * (p._X - c._X);

        (cp1 >= -1e-9 && cp2 >= -1e-9 && cp3 >= -1e-9)
        || (cp1 <= 1e-9 && cp2 <= 1e-9 && cp3 <= 1e-9)
    }

    // Compute bounds f64
    pub(super) fn ComputeBoundsF64(positions: Arr<'_, [f64; 3]>) -> ([f64; 3], [f64; 3])
    {
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        positions.Traverse(|p| {
                     min[0] = min[0].min(p[0]);
                     min[1] = min[1].min(p[1]);
                     min[2] = min[2].min(p[2]);
                     max[0] = max[0].max(p[0]);
                     max[1] = max[1].max(p[1]);
                     max[2] = max[2].max(p[2]);
                 });
        (min, max)
    }
}

//-------------------------------------------------------------------------------------------------
