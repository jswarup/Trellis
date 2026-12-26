// extrusion.rs -----------------------------------------------------------------------------------
//! Model-space topology for an extrusion and the association between its faces and display triangles.

use super::geometry::GeometryAsset;
use super::sketch::{ Circle, SketchPlane, SketchPoint };
use super::sketch_extrude::SketchExtrude;
use crate::silo::{ Arr, Buff, IArr, Stash, USeg };
use crate::xeom::{ Frame3, Point3 };

// Indices into the lower ring also identify the corresponding vertices in the upper ring.

const EPS: f64 = crate::xeom::Tolerance::SKETCH.Linear();

//-------------------------------------------------------------------------------------------------

/// One closed source contour. A chain carries the originating entity for each segment.
pub(super) struct Profile
{
    pub source:     u32,
    pub points:     Buff< SketchPoint>,
    pub circle:     Option< Circle>,
    pub segments:   Buff< u32>,
    pub faceted:    bool,
}

impl Profile
{
    // Construct a single-entity polygon
    pub fn  New( source: u32, points: Buff< SketchPoint>) -> Self
    {
        Self { source, points, circle: None, segments: Buff::New(), faceted: false }
    }

    // A circle is one wall even when its rendering uses many chords
    fn  Wall( &self, edge: u32) -> ExtrusionFace
    {
        if !self.segments.IsEmpty() {
            return ExtrusionFace::Wall { source: self.segments[edge], edge: 0 };
        }
        let     edge = if self.circle.is_some() || self.faceted { 0 } else { edge };
        ExtrusionFace::Wall { source: self.source, edge }
    }

    // Keep a curve's identity independent of the number of segments used to draw it.
    fn  AppendEdges( &self, first: u32, edges: &mut Stash< ExtrusionEdge>) -> USeg
    {
        let     base = edges.Size();
        let mut begin = 0;
        while begin < self.points.Size() {
            let     wall = self.Wall( begin);
            let mut end = begin + 1;
            while end < self.points.Size() && self.Wall( end) == wall {
                end += 1;
            }
            let     curve = self.circle.map( |circle| TrimmedCurve::Circle {
                center: circle._Center,
                radius: circle._Radius,
                start:  0.0,
                sweep:  std::f64::consts::TAU,
            });
            edges.Push( ExtrusionEdge {
                wall,
                samples: USeg::WithLen( first + begin, end - begin),
                end:     first + end % self.points.Size(),
                curved:  self.circle.is_some() || self.faceted,
                curve,
            });
            begin = end;
        }
        USeg::WithLen( base, edges.Size() - base)
    }

    // Retain the closest point and its source wall while the segment IDs are available.
    fn  Gap( &self, bore: Circle) -> WallEvidence
    {
        let     center = bore._Center;
        let mut edge = 0;
        let     ( distance, point) = if let Some( outer) = self.circle {
            let     offset = outer._Center.DistanceTo( center);
            let     point = if offset == 0.0 {
                SketchPoint::New( center._X + outer._Radius, center._Y)
            } else {
                outer._Center.Lerp( center, outer._Radius / offset)
            };
            ( outer._Radius - offset, point)
        } else {
            let mut nearest = SketchPoint::ORIGIN;
            let mut best = f64::INFINITY;
            self.points.Arr().USeg().Traverse( |i| {
                let     p = Closest( center, self.points[i], self.points[( i + 1) % self.points.Size()]);
                let     distance = p.DistanceTo( center);
                if distance < best {
                    best = distance;
                    nearest = p;
                    edge = i;
                }
            });
            ( best, nearest)
        };
        WallEvidence {
            wall: self.Wall( edge), wall_point: point, bore_point: center.Lerp( point, bore._Radius / distance),
            axis_distance: distance, sampled: self.faceted,
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// A source-relative face key. A cap belongs to the outer contour and includes its holes.
/// Line and arc walls use the sketch entity ID. Polyline walls also use the edge ordinal.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtrusionFace
{
    Start( u32),
    End( u32),
    Wall { source: u32, edge: u32 },
}

/// Analytic trimmed curve metadata retained on a swept extrusion edge.
#[derive( Clone, Copy, Debug, PartialEq)]
pub enum TrimmedCurve
{
    Circle { center: SketchPoint, radius: f64, start: f64, sweep: f64 },
    Ellipse { center: SketchPoint, semi_major: f64, semi_minor: f64, rotation: f64, start: f64, sweep: f64 },
}

impl TrimmedCurve
{
    /// Evaluate the trimmed curve at normalized parameter `t` in `[0, 1]` using `xeom`.
    pub fn  Eval( &self, frame: Frame3, t: f64) -> Result< crate::xeom::CurveSample, crate::xeom::GeomError>
    {
        use crate::xeom::{ Ellipse3, ICurve3, Trim3, Vector3 };

        match *self
        {
            Self::Circle { center, radius, start, sweep } => {
                let     origin = frame.ToWorld( Point3::New( center._X, center._Y, 0.0));
                let     local = Frame3::New( origin, frame.X(), frame.Y())?;
                let     ellipse = Ellipse3::Circle( local, radius)?;
                Trim3::New( &ellipse, start, start + sweep)?.Eval( t)
            }
            Self::Ellipse { center, semi_major, semi_minor, rotation, start, sweep } => {
                let     ( sin, cos) = rotation.sin_cos();
                let     x_axis = frame.X() * cos + frame.Y() * sin;
                let     y_axis: Vector3 = frame.Y() * cos - frame.X() * sin;
                let     origin = frame.ToWorld( Point3::New( center._X, center._Y, 0.0));
                let     local = Frame3::New( origin, x_axis, y_axis)?;
                let     ellipse = Ellipse3::New( local, semi_major, semi_minor)?;
                Trim3::New( &ellipse, start, start + sweep)?.Eval( t)
            }
        }
    }
}

/// A section edge sweeps out one wall. The sample range excludes the end vertex,
/// which wraps back to the first vertex for a closed curve.
#[derive( Clone, Copy, Debug)]
pub struct ExtrusionEdge
{
    pub wall:       ExtrusionFace,
    pub samples:    USeg,
    pub end:        u32,
    pub curved:     bool,
    pub curve:      Option< TrimmedCurve>,
}

impl ExtrusionEdge
{
    /// Split an edge at an interior sample vertex while inheriting the same face key and curve metadata.
    pub fn  SplitAt( &self, splitVertex: u32) -> Option< ( Self, Self)>
    {
        let     first = self.samples.First();
        let     limit = first + self.samples.Len();
        if splitVertex <= first || splitVertex >= limit
        {
            return None;
        }
        let     left = Self {
            wall:    self.wall,
            samples: USeg::WithLen( first, splitVertex - first),
            end:     splitVertex,
            curved:  self.curved,
            curve:   self.curve,
        };
        let     right = Self {
            wall:    self.wall,
            samples: USeg::WithLen( splitVertex, limit - splitVertex),
            end:     self.end,
            curved:  self.curved,
            curve:   self.curve,
        };
        Some( ( left, right))
    }
}

/// A closest pair in sketch coordinates. Equal minima use the first enclosing edge.
#[derive( Clone, Copy, Debug)]
pub struct WallEvidence
{
    pub wall:           ExtrusionFace,
    pub wall_point:     SketchPoint,
    pub bore_point:     SketchPoint,
    pub axis_distance:  f64,
    pub sampled:        bool,
}

/// A contour occupies a consecutive range of model vertices. Parent is the enclosing
/// loop index or u32::MAX. The shell index identifies its material outer loop.
/// Circle geometry stays in sketch coordinates.
#[derive( Clone, Copy, Debug)]
pub struct ExtrusionLoop
{
    pub source:     u32,
    pub first:      u32,
    pub count:      u32,
    pub parent:     u32,
    pub shell:      u32,
    pub edges:      USeg,
    pub hole:       bool,
    pub circle:     Option< Circle>,
    pub wall_gap:   Option< f64>,
    pub evidence:   Option< WallEvidence>,
}

/// Owns the section in sketch units, its oriented placement and a face key per triangle.
/// The source sketch remains editable independently of the generated model.
#[derive( Clone)]
pub struct Extrusion
{
    _Frame:     Frame3,
    _Depth:     f64,
    _Units:     String,
    _Revision:  u64,
    _Volume:    f64,
    _Faceted:   bool,
    _Points:    Buff< SketchPoint>,
    _Loops:     Buff< ExtrusionLoop>,
    _Edges:     Buff< ExtrusionEdge>,
    _Faces:     Buff< ExtrusionFace>,
}

impl Extrusion
{
    pub fn  Frame( &self) -> Frame3 { self._Frame }

    pub fn  Depth( &self) -> f64 { self._Depth }

    pub fn  Units( &self) -> &str { &self._Units }

    pub fn  Revision( &self) -> u64 { self._Revision }

    pub fn  Volume( &self) -> f64 { self._Volume }

    pub fn  IsFaceted( &self) -> bool { self._Faceted }

    pub fn  Loops( &self) -> Arr< '_, ExtrusionLoop> { self._Loops.Arr() }

    pub fn  Edges( &self) -> Arr< '_, ExtrusionEdge> { self._Edges.Arr() }

    /// Look up the first swept edge carrying the requested source wall key.
    pub fn  EdgeForWall( &self, wall: ExtrusionFace) -> Option< ExtrusionEdge>
    {
        let mut found = None;
        self._Edges.Arr().USeg().Span( |i| {
            if self._Edges[i].wall == wall
            {
                found = Some( self._Edges[i]);
                return false;
            }
            true
        });
        found
    }

    pub fn  Section( &self) -> Arr< '_, SketchPoint> { self._Points.Arr() }

    // Map a triangle ordinal to its parent face, independent of viewport transformations
    pub fn  Face( &self, triangle: u32) -> Option< ExtrusionFace>
    {
        self._Faces.Arr().Get( triangle).copied()
    }

    // Rebind a source face after rebuilding with another chord count
    pub fn  TraverseFace( &self, face: ExtrusionFace, mut visit: impl FnMut( u32)) -> u32
    {
        let mut count = 0;
        self._Faces.Arr().USeg().Traverse( |i| {
            if self._Faces[i] == face {
                visit( i);
                count += 1;
            }
        });
        count
    }

    // Recover a vertex directly from the workplane in double precision
    pub fn  Vertex( &self, index: u32) -> Option< Point3>
    {
        let     n = self._Points.Size();
        let     ( at, z) = if index < n { ( index, 0.0) } else { ( index - n, self._Depth) };
        let     p = self._Points.Arr().Get( at)?;
        Some( self._Frame.ToWorld( Point3::New( p._X, p._Y, z)))
    }

    // Stage every contour and the complete mesh before publishing the asset
    pub(super) fn  Build( profiles: Arr< '_, Profile>, plane: &SketchPlane, depth: f64, units: &str,
                          revision: u64) -> Result< GeometryAsset, String>
    {
        let     frame = Frame3::try_from( *plane).map_err( |e| format!( "Invalid extrusion plane: {e:?}"))?;
        Self::BuildInFrame( profiles, frame, depth, units, revision)
    }

    // Fresh sketches and restored recipes share all contour, volume and mesh checks.
    pub(super) fn  BuildInFrame( profiles: Arr< '_, Profile>, frame: Frame3, depth: f64, units: &str,
                                 revision: u64) -> Result< GeometryAsset, String>
    {
        if !depth.is_finite() || depth.abs() < 1e-6 {
            return Err( "Extrusion depth must be a non-zero finite number.".into());
        }
        if profiles.IsEmpty() {
            return Err( "No closed profile loops found in sketch to extrude.".into());
        }
        let mut points = Stash::New();
        let mut loops = Stash::New();
        let mut edges = Stash::New();
        let mut area = 0.0;
        let mut index = 0;
        while index < profiles.Size() {
            let     profile = &profiles[index];
            let     contour = Classify( profiles, index, points.Size(), &mut edges)?;
            let     size = Area( profile);
            area += if contour.hole { -size } else { size };
            loops.Push( contour);
            profile.points.Arr().Traverse( |p| points.Push( *p));
            index += 1;
        }
        let     volume = depth.abs() * area;
        if !volume.is_finite() || volume <= 0.0 || points.Size() > u32::MAX / 2 {
            return Err( "Invalid extrusion dimensions".into());
        }
        let mut model = Self {
            _Frame: frame, _Depth: depth, _Units: units.into(), _Revision: revision, _Volume: volume,
            _Faceted: profiles.Any( |p| p.faceted), _Points: points.IntoBuff(),
            _Loops: loops.IntoBuff(), _Edges: edges.IntoBuff(), _Faces: Buff::New(),
        };
        let     n = model._Points.Size();
        let mut mesh = Mesh::default();
        let mut i = 0;
        while i < model._Loops.Size() {
            let     boundary = model._Loops[i];
            if !boundary.hole {
                mesh.Caps( &model, i)?;
            }
            mesh.Walls( &model, boundary);
            i += 1;
        }
        model._Faces = mesh._Faces.IntoBuff();
        let     positions = Buff::FromDispenser( 2 * n, |i| <[f64; 3]>::from( model.Vertex( i).unwrap()));
        let     colors = Buff::FromDispenser( 2 * n, |i| {
            if i < n { [0.70, 0.74, 0.82, 1.0] } else { [0.82, 0.86, 0.92, 1.0] }
        });
        let     bounds = SketchExtrude::ComputeBoundsF64( positions.Arr());
        let     asset = GeometryAsset::FromMeshF64( positions.Arr(), colors.Arr(), mesh._Triangles.IntoBuff(),
                                                    mesh._Edges.IntoBuff(), Buff::New(), bounds)?;
        Ok( asset.WithExtrusion( model))
    }
}

//-------------------------------------------------------------------------------------------------

// Return true when all edges, including the closing edge, satisfy the predicate
fn  EachEdge( pts: Arr< '_, SketchPoint>, mut accept: impl FnMut( SketchPoint, SketchPoint) -> bool) -> bool
{
    pts.USeg().Span( |i| accept( pts[i], pts[( i + 1) % pts.Size()]))
}

// Use a local origin for the signed twice-area of a triangle
fn  Cross( a: SketchPoint, b: SketchPoint, p: SketchPoint) -> f64
{
    ( b._X - a._X) * ( p._Y - a._Y) - ( b._Y - a._Y) * ( p._X - a._X)
}

// Closest distance to the bounded edge, including either endpoint
fn  Distance( p: SketchPoint, a: SketchPoint, b: SketchPoint) -> f64
{
    p.DistanceTo( Closest( p, a, b))
}

// Clamp the perpendicular projection to the actual edge.
fn  Closest( p: SketchPoint, a: SketchPoint, b: SketchPoint) -> SketchPoint
{
    let     length = a.DistanceSqTo( b);
    if length == 0.0 {
        return a;
    }
    let     dot = ( p._X - a._X) * ( b._X - a._X) + ( p._Y - a._Y) * ( b._Y - a._Y);
    a.Lerp( b, ( dot / length).clamp( 0.0, 1.0))
}

// Treat touching and overlapping boundaries as ambiguous
fn  Intersect( a: SketchPoint, b: SketchPoint, c: SketchPoint, d: SketchPoint) -> bool
{
    if a._X.max( b._X) + EPS < c._X.min( d._X) || c._X.max( d._X) + EPS < a._X.min( b._X)
        || a._Y.max( b._Y) + EPS < c._Y.min( d._Y) || c._Y.max( d._Y) + EPS < a._Y.min( b._Y) {
        return false;
    }
    ( Cross( a, b, c) * Cross( a, b, d) < 0.0 && Cross( c, d, a) * Cross( c, d, b) < 0.0)
        || Distance( a, c, d) <= EPS || Distance( b, c, d) <= EPS
        || Distance( c, a, b) <= EPS || Distance( d, a, b) <= EPS
}

// Odd ray crossings locate material inside one simple polygon
pub(super) fn  Inside( pts: Arr< '_, SketchPoint>, p: SketchPoint) -> bool
{
    let mut inside = false;
    EachEdge( pts, |a, b| {
        if ( a._Y > p._Y) != ( b._Y > p._Y) && ( Cross( a, b, p) > 0.0) == ( b._Y > a._Y) {
            inside = !inside;
        }
        true
    });
    inside
}

// Preserve the area of circles independently of the display chord count
fn  Area( profile: &Profile) -> f64
{
    profile.circle.map_or_else( || SketchExtrude::SignedArea( profile.points.Arr()).abs(), |c| c.Area())
}

// Reject self intersections and reversed edges before attempting to cap a loop
fn  Simple( pts: Arr< '_, SketchPoint>) -> bool
{
    let     n = pts.Size();
    n >= 3 && pts.USeg().Span( |i| {
        let     a = pts[i];
        let     b = pts[( i + 1) % n];
        let     c = pts[( i + 2) % n];
        a.IsFinite() && a.DistanceTo( b) > EPS && Distance( a, b, c) > EPS && Distance( c, a, b) > EPS
            && USeg::WithLen( i + 1, n - i - 1).Span( |j| {
                j == i + 1 || ( i == 0 && j == n - 1) || !Intersect( a, b, pts[j], pts[( j + 1) % n])
            })
    })
}

// Compare analytic circles as well as their sampled boundaries. A chord must never
// turn a tangency or an overlap into apparent clearance.
fn  Clear( a: &Profile, b: &Profile) -> bool
{
    if let ( Some( c), Some( d)) = ( a.circle, b.circle) {
        let     separation = c._Center.DistanceTo( d._Center);
        if separation <= c._Radius + d._Radius + EPS
            && separation + EPS >= ( c._Radius - d._Radius).abs() {
            return false;
        }
    } else if let Some( circle) = a.circle.or( b.circle) {
        let     other = if a.circle.is_some() { b } else { a };
        if !EachEdge( other.points.Arr(), |p, q| {
            Distance( circle._Center, p, q) > circle._Radius + EPS
                || p.DistanceTo( circle._Center).max( q.DistanceTo( circle._Center)) < circle._Radius - EPS
        }) {
            return false;
        }
    }
    EachEdge( a.points.Arr(), |p, q| EachEdge( b.points.Arr(), |u, v| !Intersect( p, q, u, v)))
}

// The smallest enclosing contour owns this loop. Every other nesting level is a void.
fn  Classify( profiles: Arr< '_, Profile>, index: u32, first: u32, edges: &mut Stash< ExtrusionEdge>)
    -> Result< ExtrusionLoop, String>
{
    let     profile = &profiles[index];
    let     pts = profile.points.Arr();
    let     source = profile.source;
    let     area = SketchExtrude::SignedArea( pts).abs();
    if !area.is_finite() || area <= EPS || !Simple( pts) {
        return Err( format!( "Profile {source} has a degenerate or self-intersecting boundary"));
    }
    let mut parent = u32::MAX;
    let mut hole = false;
    let mut best = f64::INFINITY;
    let mut i = 0;
    while i < profiles.Size() {
        let     other = &profiles[i];
        if i < index && !Clear( profile, other) {
            return Err( format!( "Profiles {source} and {} touch or intersect", other.source));
        }
        if i == index {
            i += 1;
            continue;
        }
        let     inside = Inside( other.points.Arr(), pts[0]);
        if let Some( circle) = other.circle
            && inside != ( pts[0].DistanceTo( circle._Center) < circle._Radius) {
            return Err( format!( "Refine the tessellation of circle {} near profile {source}", other.source));
        }
        if inside {
            hole = !hole;
            let     area = Area( other);
            if !area.is_finite() {
                return Err( format!( "Profile {} has invalid area", other.source));
            }
            if area < best {
                parent = i;
                best = area;
            }
        }
        i += 1;
    }
    let     evidence = if hole {
        profile.circle.map( |circle| profiles[parent].Gap( circle))
    } else {
        None
    };
    let     wall_gap = evidence.zip( profile.circle).map( |( pair, bore)| pair.axis_distance - bore._Radius);
    if let Some( gap) = wall_gap && ( !gap.is_finite() || gap <= EPS) {
        return Err( format!( "Bore {source} touches or crosses its enclosing contour"));
    }
    let     shell = if hole { parent } else { index };
    let     edges = profile.AppendEdges( first, edges);
    Ok( ExtrusionLoop { source, first, count: pts.Size(), parent, shell, edges, hole,
                        circle: profile.circle, wall_gap, evidence })
}

//-------------------------------------------------------------------------------------------------

/// Temporary display buffers. Every triangle is emitted with exactly one face key.
#[derive( Default)]
struct Mesh
{
    _Triangles: Stash< [u32; 3]>,
    _Edges:     Stash< [u32; 2]>,
    _Faces:     Stash< ExtrusionFace>,
}

impl Mesh
{
    // Emit matching winding and provenance for either extrusion direction
    fn  Triangle( &mut self, face: ExtrusionFace, [a, b, c]: [u32; 3], reverse: bool)
    {
        self._Triangles.Push( if reverse { [a, c, b] } else { [a, b, c] });
        self._Faces.Push( face);
    }

    // Orient every side away from material, including the walls inside a cut
    fn  Walls( &mut self, model: &Extrusion, boundary: ExtrusionLoop)
    {
        let     n = model._Points.Size();
        let     ring = model.Section().Slice( boundary.first, boundary.count);
        let     reverse = ( ( SketchExtrude::SignedArea( ring) > 0.0) == boundary.hole) != ( model._Depth < 0.0);
        boundary.edges.Traverse( |i| {
            let     edge = model._Edges[i];
            edge.samples.Traverse( |a| {
                let     b = if a == edge.samples.Last() { edge.end } else { a + 1 };
                self.Triangle( edge.wall, [a, b, b + n], reverse);
                self.Triangle( edge.wall, [a, b + n, a + n], reverse);
                self._Edges.Push( [a, b]);
                self._Edges.Push( [a + n, b + n]);
                self._Edges.Push( [a, a + n]);
            });
        });
    }

    // Join holes only in the temporary clipping path. Both copies of a bridge
    // endpoint resolve to one model vertex, so the cap has no seam or extra wall.
    fn  Caps( &mut self, model: &Extrusion, outer: u32) -> Result< (), String>
    {
        let     boundary = model._Loops[outer];
        let     points = model.Section();
        let     n = points.Size();
        let mut path = Ring( points, boundary);
        let mut area = SketchExtrude::SignedArea( points.Slice( boundary.first, boundary.count)).abs();
        let mut i = 0;
        while i < model._Loops.Size() {
            let     cut = model._Loops[i];
            if cut.parent == outer {
                area -= SketchExtrude::SignedArea( points.Slice( cut.first, cut.count)).abs();
                path = Bridge( model, path.Arr(), Ring( points, cut).Arr())?;
            }
            i += 1;
        }
        let     polygon = Buff::FromDispenser( path.Size(), |i| points[path[i]]);
        let     triangles = SketchExtrude::TriangulatePolygon( polygon.Arr());
        let mut covered = 0.0;
        let     valid = triangles.Span( |&[i, j, k]| {
            let     ( a, b, c) = ( path[i], path[j], path[k]);
            let     twice = Cross( points[a], points[b], points[c]);
            if twice <= 0.0 {
                return false;
            }
            covered += twice * 0.5;
            self.Triangle( ExtrusionFace::Start( boundary.source), [a, b, c], model._Depth > 0.0);
            self.Triangle( ExtrusionFace::End( boundary.source), [a + n, b + n, c + n], model._Depth < 0.0);
            true
        });
        if !valid || triangles.Size() != path.Size() - 2 || ( covered - area).abs() > EPS * area.max( 1.0) {
            return Err( format!( "Cannot close profile {} without overlapping or missing triangles", boundary.source));
        }
        Ok(())
    }
}

// Traverse the outside counterclockwise and each cut clockwise
fn  Ring( points: Arr< '_, SketchPoint>, boundary: ExtrusionLoop) -> Buff< u32>
{
    let     area = SketchExtrude::SignedArea( points.Slice( boundary.first, boundary.count));
    let     reverse = ( area > 0.0) == boundary.hole;
    Buff::FromDispenser( boundary.count, |i| {
        boundary.first + if reverse { boundary.count - i - 1 } else { i }
    })
}

// A bridge may meet another edge only at one shared endpoint
fn  Visible( model: &Extrusion, path: Arr< '_, u32>, a: SketchPoint, b: SketchPoint) -> bool
{
    let     points = model.Section();
    let     clear = |p: SketchPoint, q: SketchPoint| {
        if p == a || p == b {
            Distance( q, a, b) > EPS
        } else if q == a || q == b {
            Distance( p, a, b) > EPS
        } else {
            !Intersect( a, b, p, q)
        }
    };
    if !path.USeg().Span( |i| clear( points[path[i]], points[path[( i + 1) % path.Size()]])) {
        return false;
    }
    let mut material = false;
    let     visible = model.Loops().Span( |boundary| {
        let     ring = points.Slice( boundary.first, boundary.count);
        material ^= Inside( ring, a.Lerp( b, 0.5));
        EachEdge( ring, clear)
    });
    visible && material
}

// Find a visible vertex in the current cap path, trying the rightmost cut vertex first
fn  Bridge( model: &Extrusion, path: Arr< '_, u32>, cut: Arr< '_, u32>) -> Result< Buff< u32>, String>
{
    let     points = model.Section();
    let mut right = 0;
    cut.USeg().Traverse( |i| {
        if points[cut[i]]._X > points[cut[right]]._X {
            right = i;
        }
    });
    let mut from = u32::MAX;
    let mut to = u32::MAX;
    cut.USeg().Span( |offset| {
        let     i = ( right + offset) % cut.Size();
        let     a = points[cut[i]];
        let mut best = f64::INFINITY;
        path.USeg().Traverse( |j| {
            let     b = points[path[j]];
            let     length = a.DistanceSqTo( b);
            if length < best && Visible( model, path, a, b) {
                best = length;
                from = i;
                to = j;
            }
        });
        to == u32::MAX
    });
    if to == u32::MAX {
        return Err( "No clear connection from the cut to its surrounding boundary".into());
    }
    let mut joined = Stash::WithCapacity( path.Size() + cut.Size() + 2);
    path.USeg().Traverse( |i| {
        joined.Push( path[i]);
        if i == to {
            cut.USeg().Traverse( |k| joined.Push( cut[( from + k) % cut.Size()]));
            joined.Push( cut[from]);
            joined.Push( path[to]);
        }
    });
    Ok( joined.IntoBuff())
}

//-------------------------------------------------------------------------------------------------
