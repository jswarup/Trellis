// sketch.rs --------------------------------------------------------------------------------------------------------
//! Provider-neutral planar sketch domain models, records, and document hierarchy.
//! Strictly independent of UI rendering (`fascia`) or specific geometric algorithms (`fleck`).

use crate::silo::{Arr, Buff, IArr, Stash, USeg};
use crate::xeom::{ Frame3, GeomError, Vector3 };

// Analytic sketch records and owned document storage with stable entity IDs.

//-------------------------------------------------------------------------------------------------
// Planar Point Record (POD / DTO)

/// Represents a 2D planar point in model coordinates (f64).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SketchPoint
{
    pub _X: f64,
    pub _Y: f64,
}

impl SketchPoint
{
    pub const ORIGIN: Self = Self { _X: 0.0, _Y: 0.0 };

    // Construct SketchPoint
    pub fn New(x: f64, y: f64) -> Self { Self { _X: x, _Y: y } }

    // Compute the distance to the supplied point
    pub fn DistanceTo(&self, other: SketchPoint) -> f64 { self.DistanceSqTo(other).sqrt() }

    // Compute the squared distance to the supplied point
    pub fn DistanceSqTo(&self, other: SketchPoint) -> f64
    {
        let dx = self._X - other._X;
        let dy = self._Y - other._Y;
        dx * dx + dy * dy
    }

    // Interpolate between the endpoints
    pub fn Lerp(&self, other: SketchPoint, t: f64) -> Self
    {
        Self { _X: self._X + (other._X - self._X) * t,
               _Y: self._Y + (other._Y - self._Y) * t, }
    }

    pub fn Midpoint(&self, other: SketchPoint) -> Self { self.Lerp(other, 0.5) }

    pub fn IsFinite(&self) -> bool { self._X.is_finite() && self._Y.is_finite() }
}

impl From<[f64; 2]> for SketchPoint
{
    // Convert the source value into the destination representation
    fn from(arr: [f64; 2]) -> Self { Self::New(arr[0], arr[1]) }
}

impl From<(f64, f64)> for SketchPoint
{
    // Convert the source value into the destination representation
    fn from(pair: (f64, f64)) -> Self { Self::New(pair.0, pair.1) }
}

impl From<SketchPoint> for [f64; 2]
{
    // Convert the source value into the destination representation
    fn from(pt: SketchPoint) -> Self { [pt._X, pt._Y] }
}

impl From<SketchPoint> for (f64, f64)
{
    // Convert the source value into the destination representation
    fn from(pt: SketchPoint) -> Self { (pt._X, pt._Y) }
}

//-------------------------------------------------------------------------------------------------
// Planar Axis-Aligned Bounding Box Record

/// 2D Axis-aligned bounding box defined by minimum and maximum corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SketchBounds
{
    pub _Min: SketchPoint,
    pub _Max: SketchPoint,
}

impl Default for SketchBounds
{
    // Construct the default SketchBounds
    fn default() -> Self { Self::Empty() }
}

impl SketchBounds
{
    // Construct SketchBounds
    pub fn New(min: SketchPoint, max: SketchPoint) -> Self
    {
        Self { _Min: min,
               _Max: max, }
    }

    // Construct from points
    pub fn FromPoints(p1: SketchPoint, p2: SketchPoint) -> Self
    {
        Self { _Min: SketchPoint::New(p1._X.min(p2._X), p1._Y.min(p2._Y)),
               _Max: SketchPoint::New(p1._X.max(p2._X), p1._Y.max(p2._Y)), }
    }

    // Construct an empty value
    pub fn Empty() -> Self
    {
        Self { _Min: SketchPoint::New(f64::INFINITY, f64::INFINITY),
               _Max: SketchPoint::New(f64::NEG_INFINITY, f64::NEG_INFINITY), }
    }

    pub fn Width(&self) -> f64
    {
        if self._Max._X >= self._Min._X {
            self._Max._X - self._Min._X
        } else {
            0.0
        }
    }

    pub fn Height(&self) -> f64
    {
        if self._Max._Y >= self._Min._Y {
            self._Max._Y - self._Min._Y
        } else {
            0.0
        }
    }

    // Compute the center coordinates
    pub fn Center(&self) -> SketchPoint
    {
        SketchPoint::New((self._Min._X + self._Max._X) * 0.5,
                         (self._Min._Y + self._Max._Y) * 0.5)
    }

    // Test whether the point lies inside the inclusive sketch bounds
    pub fn ContainsPoint(&self, p: SketchPoint) -> bool
    {
        p._X >= self._Min._X && p._X <= self._Max._X && p._Y >= self._Min._Y && p._Y <= self._Max._Y
    }

    // Test whether the other bounding box lies entirely within this one
    pub fn ContainsBounds(&self, other: SketchBounds) -> bool
    {
        other._Min._X >= self._Min._X
        && other._Max._X <= self._Max._X
        && other._Min._Y >= self._Min._Y
        && other._Max._Y <= self._Max._Y
    }

    // Test whether two inclusive bounding boxes overlap
    pub fn IntersectsBounds(&self, other: SketchBounds) -> bool
    {
        self._Min._X <= other._Max._X
        && self._Max._X >= other._Min._X
        && self._Min._Y <= other._Max._Y
        && self._Max._Y >= other._Min._Y
    }

    // Expand by point
    pub fn ExpandByPoint(&mut self, p: SketchPoint)
    {
        self._Min._X = self._Min._X.min(p._X);
        self._Min._Y = self._Min._Y.min(p._Y);
        self._Max._X = self._Max._X.max(p._X);
        self._Max._Y = self._Max._Y.max(p._Y);
    }

    // Expand by bounds
    pub fn ExpandByBounds(&mut self, other: SketchBounds)
    {
        if other.IsValid() {
            self._Min._X = self._Min._X.min(other._Min._X);
            self._Min._Y = self._Min._Y.min(other._Min._Y);
            self._Max._X = self._Max._X.max(other._Max._X);
            self._Max._Y = self._Max._Y.max(other._Max._Y);
        }
    }

    // Validate coordinate order and finiteness of the bounds
    pub fn IsValid(&self) -> bool
    {
        self._Min._X <= self._Max._X
        && self._Min._Y <= self._Max._Y
        && self._Min.IsFinite()
        && self._Max.IsFinite()
    }

    // Return a new bounding box expanded by the supplied margin
    pub fn Expanded(&self, margin: f64) -> Self
    {
        Self { _Min: SketchPoint::New(self._Min._X - margin, self._Min._Y - margin),
               _Max: SketchPoint::New(self._Max._X + margin, self._Max._Y + margin), }
    }
}

//-------------------------------------------------------------------------------------------------
// 3D Workplane Reference Basis Record

/// 3D Orthonormal coordinate frame establishing the workplane in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SketchPlane
{
    pub _Origin: [f64; 3],
    pub _U:      [f64; 3],
    pub _V:      [f64; 3],
    pub _Normal: [f64; 3],
}

impl TryFrom< SketchPlane> for Frame3
{
    type Error = GeomError;

    // Reject skew, scaling and reflected normals instead of silently moving sketch geometry.
    fn  try_from( plane: SketchPlane) -> Result< Self, Self::Error>
    {
        let     frame = Self::New( plane._Origin.into(), plane._U.into(), plane._V.into())?;
        let     matches = |axis: Vector3, supplied: [f64; 3]| {
            let     delta = axis - Vector3::from( supplied);
            delta.X().hypot( delta.Y()).hypot( delta.Z()) <= 1e-12
        };
        if !matches( frame.X(), plane._U) || !matches( frame.Y(), plane._V) || !matches( frame.Z(), plane._Normal) {
            return Err( GeomError::InvalidFrame);
        }
        return Ok( frame);
    }
}

impl From< Frame3> for SketchPlane
{
    // Keep model coordinates and the complete oriented basis when returning to a sketch.
    fn  from( frame: Frame3) -> Self
    {
        Self::New( frame.Origin().into(), frame.X().into(), frame.Y().into(), frame.Z().into())
    }
}

impl Default for SketchPlane
{
    // Construct the default SketchPlane
    fn default() -> Self { Self::Xy() }
}

impl SketchPlane
{
    // Construct the XY workplane
    pub fn Xy() -> Self
    {
        Self { _Origin: [0.0, 0.0, 0.0],
               _U:      [1.0, 0.0, 0.0],
               _V:      [0.0, 1.0, 0.0],
               _Normal: [0.0, 0.0, 1.0], }
    }

    // Construct the XZ workplane
    pub fn Xz() -> Self
    {
        Self { _Origin: [0.0, 0.0, 0.0],
               _U:      [1.0, 0.0, 0.0],
               _V:      [0.0, 0.0, -1.0],
               _Normal: [0.0, 1.0, 0.0], }
    }

    // Construct the YZ workplane
    pub fn Yz() -> Self
    {
        Self { _Origin: [0.0, 0.0, 0.0],
               _U:      [0.0, 1.0, 0.0],
               _V:      [0.0, 0.0, 1.0],
               _Normal: [1.0, 0.0, 0.0], }
    }

    // Construct SketchPlane
    pub fn New(origin: [f64; 3], u: [f64; 3], v: [f64; 3], normal: [f64; 3]) -> Self
    {
        Self { _Origin: origin,
               _U:      u,
               _V:      v,
               _Normal: normal, }
    }

    pub fn Origin(&self) -> [f64; 3] { self._Origin }

    pub fn U(&self) -> [f64; 3] { self._U }

    pub fn V(&self) -> [f64; 3] { self._V }

    pub fn Normal(&self) -> [f64; 3] { self._Normal }

    // Construct with offset
    pub fn WithOffset(&self, distance: f64) -> Self
    {
        Self { _Origin: [self._Origin[0] + distance * self._Normal[0],
                         self._Origin[1] + distance * self._Normal[1],
                         self._Origin[2] + distance * self._Normal[2]],
               _U:      self._U,
               _V:      self._V,
               _Normal: self._Normal, }
    }

    // Project to3d
    pub fn ProjectTo3d(&self, p: SketchPoint) -> [f64; 3]
    {
        [self._Origin[0] + p._X * self._U[0] + p._Y * self._V[0],
         self._Origin[1] + p._X * self._U[1] + p._Y * self._V[1],
         self._Origin[2] + p._X * self._U[2] + p._Y * self._V[2]]
    }

    // Project from3d
    pub fn ProjectFrom3d(&self, p: [f64; 3]) -> SketchPoint
    {
        let dx = p[0] - self._Origin[0];
        let dy = p[1] - self._Origin[1];
        let dz = p[2] - self._Origin[2];
        let u = dx * self._U[0] + dy * self._U[1] + dz * self._U[2];
        let v = dx * self._V[0] + dy * self._V[1] + dz * self._V[2];
        SketchPoint::New(u, v)
    }

    // Intersect a world-space ray with the sketch plane and map the result to sketch coordinates
    pub fn RayIntersection(&self, ray_origin: [f64; 3], ray_dir: [f64; 3]) -> Option<SketchPoint>
    {
        let denom = ray_dir[0] * self._Normal[0]
                    + ray_dir[1] * self._Normal[1]
                    + ray_dir[2] * self._Normal[2];
        if denom.abs() < 1e-9 {
            return None;
        }
        let diff = [self._Origin[0] - ray_origin[0],
                    self._Origin[1] - ray_origin[1],
                    self._Origin[2] - ray_origin[2]];
        let numer =
            diff[0] * self._Normal[0] + diff[1] * self._Normal[1] + diff[2] * self._Normal[2];
        let t = numer / denom;
        if !t.is_finite() || t < 0.0 {
            return None;
        }
        let hit = [ray_origin[0] + t * ray_dir[0],
                   ray_origin[1] + t * ray_dir[1],
                   ray_origin[2] + t * ray_dir[2]];
        Some(self.ProjectFrom3d(hit))
    }

    // Recognize the standard workplane orientation and origin
    pub fn PresetName(&self) -> &'static str
    {
        if (self._Normal[2] - 1.0).abs() < 1e-5 && self._Origin[2].abs() < 1e-5 {
            "XY (Front)"
        } else if (self._Normal[1] - 1.0).abs() < 1e-5 && self._Origin[1].abs() < 1e-5 {
            "XZ (Top)"
        } else if (self._Normal[0] - 1.0).abs() < 1e-5 && self._Origin[0].abs() < 1e-5 {
            "YZ (Right)"
        } else {
            "Custom"
        }
    }
}

//-------------------------------------------------------------------------------------------------
// Analytic Primitive Records (POD / DTO)

/// Finite line segment defined by two distinct endpoints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineSegment
{
    pub _Start: SketchPoint,
    pub _End:   SketchPoint,
}

impl LineSegment
{
    // Construct LineSegment
    pub fn New(start: SketchPoint, end: SketchPoint) -> Self
    {
        Self { _Start: start,
               _End:   end, }
    }

    // Compute the geometric length
    pub fn Length(&self) -> f64 { self._Start.DistanceTo(self._End) }

    // Length squared
    pub fn LengthSq(&self) -> f64 { self._Start.DistanceSqTo(self._End) }

    pub fn Midpoint(&self) -> SketchPoint { self._Start.Midpoint(self._End) }

    // Compute the bounding box of the line's endpoints
    pub fn Bounds(&self) -> SketchBounds { SketchBounds::FromPoints(self._Start, self._End) }

    // Evaluate the current expression or geometry
    pub fn Evaluate(&self, t: f64) -> SketchPoint { self._Start.Lerp(self._End, t) }

    // Normalize the line's endpoint displacement, handling degenerate length
    pub fn Direction(&self) -> (f64, f64)
    {
        let len = self.Length();
        if len > 1e-12 {
            ((self._End._X - self._Start._X) / len, (self._End._Y - self._Start._Y) / len)
        } else {
            (1.0, 0.0)
        }
    }
}

/// Planar circle defined by center and positive radius.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Circle
{
    pub _Center: SketchPoint,
    pub _Radius: f64,
}

impl Circle
{
    // Construct Circle
    pub fn New(center: SketchPoint, radius: f64) -> Self
    {
        Self { _Center: center,
               _Radius: radius.abs(), }
    }

    // Compute the curve circumference
    pub fn Circumference(&self) -> f64 { 2.0 * std::f64::consts::PI * self._Radius }

    // Compute the enclosed area
    pub fn Area(&self) -> f64 { std::f64::consts::PI * self._Radius * self._Radius }

    // Compute the bounding box from the circle center and radius
    pub fn Bounds(&self) -> SketchBounds
    {
        SketchBounds::New(SketchPoint::New(self._Center._X - self._Radius,
                                           self._Center._Y - self._Radius),
                          SketchPoint::New(self._Center._X + self._Radius,
                                           self._Center._Y + self._Radius))
    }

    // Evaluate the current expression or geometry
    pub fn Evaluate(&self, angle_rad: f64) -> SketchPoint
    {
        SketchPoint::New(self._Center._X + self._Radius * angle_rad.cos(),
                         self._Center._Y + self._Radius * angle_rad.sin())
    }
}

/// Circular arc defined by center, radius, start angle, and signed sweep angle.
/// Signed sweep avoids branch-cut angle ambiguity and supports continuous dragging.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CircularArc
{
    pub _Center:     SketchPoint,
    pub _Radius:     f64,
    pub _StartAngle: f64,
    pub _SweepAngle: f64,
}

impl CircularArc
{
    // Construct CircularArc
    pub fn New(center: SketchPoint, radius: f64, start_angle: f64, sweep_angle: f64) -> Self
    {
        Self { _Center:     center,
               _Radius:     radius.abs(),
               _StartAngle: start_angle,
               _SweepAngle: sweep_angle, }
    }

    // End angle
    pub fn EndAngle(&self) -> f64 { self._StartAngle + self._SweepAngle }

    // Calculate arc length from radius and absolute sweep angle
    pub fn ArcLength(&self) -> f64 { self._Radius * self._SweepAngle.abs() }

    // Start point
    pub fn StartPoint(&self) -> SketchPoint { self.Evaluate(0.0) }

    // End point
    pub fn EndPoint(&self) -> SketchPoint { self.Evaluate(1.0) }

    pub fn Midpoint(&self) -> SketchPoint { self.Evaluate(0.5) }

    // Evaluate the current expression or geometry
    pub fn Evaluate(&self, t: f64) -> SketchPoint
    {
        let angle = self._StartAngle + self._SweepAngle * t;
        SketchPoint::New(self._Center._X + self._Radius * angle.cos(),
                         self._Center._Y + self._Radius * angle.sin())
    }

    // Compute arc bounds from its endpoints and included extrema
    pub fn Bounds(&self) -> SketchBounds
    {
        let p_start = self.StartPoint();
        let p_end = self.EndPoint();
        let mut bounds = SketchBounds::FromPoints(p_start, p_end);

        // Include any quadrant extrema (0, pi/2, pi, 3pi/2) falling within the arc's angular span
        let start = self._StartAngle.rem_euclid(std::f64::consts::TAU);
        let half_pi = std::f64::consts::FRAC_PI_2;

        USeg::FromLen(4).Traverse(|k| {
                            let angle = f64::from(k) * half_pi;
                            let delta = if self._SweepAngle >= 0.0 {
                                (angle - start).rem_euclid(std::f64::consts::TAU)
                            } else {
                                (start - angle).rem_euclid(std::f64::consts::TAU)
                            };
                            if delta <= self._SweepAngle.abs() {
                                let pt =
                                    SketchPoint::New(self._Center._X + self._Radius * angle.cos(),
                                                     self._Center._Y + self._Radius * angle.sin());
                                bounds.ExpandByPoint(pt);
                            }
                        });

        bounds
    }
}

/// Rotated ellipse defined by center, semimajor axis a, semiminor axis b, and rotation angle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ellipse
{
    pub _Center:     SketchPoint,
    pub _SemiMajor:  f64,
    pub _SemiMinor:  f64,
    pub _Rotation:   f64,
    pub _StartAngle: f64,
    pub _SweepAngle: f64,
}

impl Ellipse
{
    // Construct Ellipse
    pub fn New(center: SketchPoint, semi_major: f64, semi_minor: f64, rotation: f64) -> Self
    {
        Self { _Center:     center,
               _SemiMajor:  semi_major.abs(),
               _SemiMinor:  semi_minor.abs(),
               _Rotation:   rotation,
               _StartAngle: 0.0,
               _SweepAngle: std::f64::consts::TAU, }
    }

    // Evaluate the current expression or geometry
    pub fn Evaluate(&self, t: f64) -> SketchPoint
    {
        let cos_r = self._Rotation.cos();
        let sin_r = self._Rotation.sin();
        let lx = self._SemiMajor * t.cos();
        let ly = self._SemiMinor * t.sin();
        SketchPoint::New(self._Center._X + lx * cos_r - ly * sin_r,
                         self._Center._Y + lx * sin_r + ly * cos_r)
    }

    // Check whether the elliptical sweep completes at least one full revolution
    pub fn IsClosed(&self) -> bool { return self._SweepAngle.abs() >= std::f64::consts::TAU; }

    // Construct with arc
    pub fn WithArc(mut self, start: f64, sweep: f64) -> Self
    {
        self._StartAngle = start;
        self._SweepAngle = sweep;
        return self;
    }

    // Compute the analytic bounds of the rotated ellipse
    pub fn Bounds(&self) -> SketchBounds
    {
        // Analytic bounding box of rotated ellipse
        let cos_r = self._Rotation.cos();
        let sin_r = self._Rotation.sin();
        let a = self._SemiMajor;
        let b = self._SemiMinor;

        let half_w = (a * a * cos_r * cos_r + b * b * sin_r * sin_r).sqrt();
        let half_h = (a * a * sin_r * sin_r + b * b * cos_r * cos_r).sqrt();

        SketchBounds::New(SketchPoint::New(self._Center._X - half_w, self._Center._Y - half_h),
                          SketchPoint::New(self._Center._X + half_w, self._Center._Y + half_h))
    }
}

/// Polyline slice header into the document-wide contiguous vertex arena.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PolylineHeader
{
    pub _PointOffset: u32,
    pub _PointCount:  u32,
    pub _IsClosed:    bool,
}

impl PolylineHeader
{
    // Construct PolylineHeader
    pub fn New(offset: u32, count: u32, is_closed: bool) -> Self
    {
        Self { _PointOffset: offset,
               _PointCount:  count,
               _IsClosed:    is_closed, }
    }
}

/// Visual styling attributes for sketch stroke presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SketchStyle
{
    pub _Color:       [f32; 4],
    pub _LineWidth:   f32,
    pub _LinePattern: u8,
}

impl Default for SketchStyle
{
    // Construct the default SketchStyle
    fn default() -> Self
    {
        Self { _Color:       [1.0, 1.0, 1.0, 1.0],
               _LineWidth:   1.5,
               _LinePattern: 0, }
    }
}

impl SketchStyle
{
    // Construct a construction-line style
    pub fn Construction() -> Self
    {
        Self { _Color:       [0.5, 0.7, 1.0, 0.7],
               _LineWidth:   1.0,
               _LinePattern: 1, }
    }
}

//-------------------------------------------------------------------------------------------------
// Tagged Union of Supported Planar Primitives

/// Tagged union representing any planar sketch primitive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SketchPrimitive
{
    Line(LineSegment),
    Circle(Circle),
    Arc(CircularArc),
    Ellipse(Ellipse),
    Polyline(PolylineHeader),
}

impl SketchPrimitive
{
    pub fn KindName(&self) -> &'static str
    {
        match self {
            Self::Line(_) => "Line",
            Self::Circle(_) => "Circle",
            Self::Arc(_) => "Arc",
            Self::Ellipse(e) => {
                if e.IsClosed() {
                    "Ellipse"
                } else {
                    "EllipticalArc"
                }
            }
            Self::Polyline(_) => "Polyline",
        }
    }

    // Compute bounds for the primitive, using the point arena for polylines
    pub fn Bounds(&self, point_arena: Arr<'_, SketchPoint>) -> SketchBounds
    {
        match self {
            Self::Line(l) => l.Bounds(),
            Self::Circle(c) => c.Bounds(),
            Self::Arc(a) => a.Bounds(),
            Self::Ellipse(e) => e.Bounds(),
            Self::Polyline(p) => {
                if p._PointCount == 0 {
                    return SketchBounds::Empty();
                }
                let mut bounds = SketchBounds::Empty();
                let end = p._PointOffset + p._PointCount;
                let seg = USeg::New(p._PointOffset, end - 1);
                seg.Traverse(|idx| {
                       if let Some(pt) = point_arena.Get(idx) {
                           bounds.ExpandByPoint(*pt);
                       }
                   });
                bounds
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------
// Sketch Entity (Non-Record, Invariant Enforced)

/// An entity in the sketch document, possessing unique monotonic identity, layer assignment,
/// and geometric primitive definition.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchEntity
{
    _Id:             u32,
    _Primitive:      SketchPrimitive,
    _LayerId:        u32,
    _GroupId:        u32,
    _IsConstruction: bool,
    _CachedBounds:   SketchBounds,
}

impl SketchEntity
{
    // Construct SketchEntity
    pub fn New(id: u32, primitive: SketchPrimitive) -> Self
    {
        let bounds = primitive.Bounds(Buff::New().Arr());
        Self { _Id:             id,
               _Primitive:      primitive,
               _LayerId:        0,
               _GroupId:        u32::MAX,
               _IsConstruction: false,
               _CachedBounds:   bounds, }
    }

    pub fn Id(&self) -> u32 { self._Id }

    pub fn Primitive(&self) -> &SketchPrimitive { &self._Primitive }

    pub fn PrimitiveMut(&mut self) -> &mut SketchPrimitive { &mut self._Primitive }

    pub fn LayerId(&self) -> u32 { self._LayerId }

    pub fn GroupId(&self) -> u32 { self._GroupId }

    pub fn IsConstruction(&self) -> bool { self._IsConstruction }

    pub fn CachedBounds(&self) -> SketchBounds { self._CachedBounds }

    pub fn SetCachedBounds(&mut self, bounds: SketchBounds) { self._CachedBounds = bounds; }

    // Construct with layer
    pub fn WithLayer(mut self, layer_id: u32) -> Self
    {
        self._LayerId = layer_id;
        self
    }

    // Construct with group
    pub fn WithGroup(mut self, group_id: u32) -> Self
    {
        self._GroupId = group_id;
        self
    }

    // Construct with construction
    pub fn WithConstruction(mut self, is_construction: bool) -> Self
    {
        self._IsConstruction = is_construction;
        self
    }

    // Set primitive
    pub fn SetPrimitive(&mut self, primitive: SketchPrimitive)
    {
        self._Primitive = primitive;
        self._CachedBounds = primitive.Bounds(Buff::New().Arr());
    }

    pub fn SetLayer(&mut self, layer_id: u32) { self._LayerId = layer_id; }

    pub fn SetConstruction(&mut self, is_construction: bool)
    {
        self._IsConstruction = is_construction;
    }

    pub fn Bounds(&self, point_arena: Arr<'_, SketchPoint>) -> SketchBounds
    {
        self._Primitive.Bounds(point_arena)
    }
}

//-------------------------------------------------------------------------------------------------
// Sketch Layer & Group (Non-Records)

/// Layer properties grouping entities with shared visibility, lock state, and style defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchLayer
{
    _Id:             u32,
    _Name:           String,
    _Style:          SketchStyle,
    _IsVisible:      bool,
    _IsLocked:       bool,
    _IsConstruction: bool,
}

impl SketchLayer
{
    // Construct SketchLayer
    pub fn New(id: u32, name: impl Into<String>) -> Self
    {
        Self { _Id:             id,
               _Name:           name.into(),
               _Style:          SketchStyle::default(),
               _IsVisible:      true,
               _IsLocked:       false,
               _IsConstruction: false, }
    }

    pub fn Id(&self) -> u32 { self._Id }

    pub fn Name(&self) -> &str { &self._Name }

    pub fn Style(&self) -> &SketchStyle { &self._Style }

    pub fn IsVisible(&self) -> bool { self._IsVisible }

    pub fn IsLocked(&self) -> bool { self._IsLocked }

    pub fn IsConstruction(&self) -> bool { self._IsConstruction }

    pub fn SetVisible(&mut self, visible: bool) { self._IsVisible = visible; }

    pub fn SetLocked(&mut self, locked: bool) { self._IsLocked = locked; }

    pub fn SetStyle(&mut self, style: SketchStyle) { self._Style = style; }

    pub fn SetConstruction(&mut self, construction: bool) { self._IsConstruction = construction; }
}

/// Logical grouping of multiple entities for simultaneous selection and transformation.
#[derive(Clone, Debug, PartialEq)]
pub struct SketchGroup
{
    _Id:        u32,
    _Name:      String,
    _MemberIds: Buff<u32>,
}

impl SketchGroup
{
    // Construct SketchGroup
    pub fn New(id: u32, name: impl Into<String>, members: Buff<u32>) -> Self
    {
        Self { _Id:        id,
               _Name:      name.into(),
               _MemberIds: members, }
    }

    pub fn Id(&self) -> u32 { self._Id }

    pub fn Name(&self) -> &str { &self._Name }

    pub fn MemberIds(&self) -> Arr<'_, u32> { self._MemberIds.Arr() }

    // Construct with member ids
    pub fn WithMemberIds(&self, members: Buff<u32>) -> Self
    {
        Self { _Id:        self._Id,
               _Name:      self._Name.clone(),
               _MemberIds: members, }
    }
}

//-------------------------------------------------------------------------------------------------
// Monotonic ID Map Entry for Binary Search

/// Index record mapping a stable sketch entity ID to its current storage slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SketchIdSlot
{
    _Id:    u32,
    _Index: u32,
}

//-------------------------------------------------------------------------------------------------
// Sketch Document (Non-Record, Single Owner of Geometry & History State)

/// Document root owning all entities, point pools, layers, groups, and committed revision state.
/// Serializable geometric constraint rule referencing stable sketch entity IDs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StoredConstraintKind
{
    Coincident,
    Horizontal,
    Vertical,
    Concentric,
    Distance(f64),
    Length(f64),
}

/// Persistent constraint record stored inside `SketchDocument`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SketchConstraintRule
{
    pub _Id:      u32,
    pub _Kind:    StoredConstraintKind,
    pub _EntityA: u32,
    pub _IndexA:  u32,
    pub _EntityB: u32,
    pub _IndexB:  u32,
}

#[derive(Clone)]
pub struct SketchDocument
{
    _Entities:         Stash<SketchEntity>,
    _PointArena:       Stash<SketchPoint>,
    _IdSlots:          Stash<SketchIdSlot>,
    _Layers:           Stash<SketchLayer>,
    _Groups:           Stash<SketchGroup>,
    _Dimensions:       Stash<crate::fleck::sketch_dimension::SketchDimension>,
    _Constraints:      Stash<SketchConstraintRule>,
    _NextEntityId:     u32,
    _NextDimensionId:  u32,
    _NextConstraintId: u32,
    _Revision:         u64,
    _Units:            String,
    _Plane:            SketchPlane,
}

impl std::fmt::Debug for SketchDocument
{
    // Format the sketch document's entity count, revision, and units for debugging
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        f.debug_struct("SketchDocument")
         .field("entity_count", &self.EntityCount())
         .field("revision", &self._Revision)
         .field("units", &self._Units)
         .finish()
    }
}

impl Default for SketchDocument
{
    // Construct the default SketchDocument
    fn default() -> Self { Self::New() }
}

impl SketchDocument
{
    // Construct SketchDocument
    pub fn New() -> Self
    {
        let mut layers = Stash::New();
        layers.Push(SketchLayer::New(0, "Default"));

        Self { _Entities:        Stash::New(),
               _PointArena:      Stash::New(),
               _IdSlots:         Stash::New(),
               _Layers:          layers,
               _Groups:          Stash::New(),
               _Dimensions:       Stash::New(),
               _Constraints:      Stash::New(),
               _NextEntityId:     1,
               _NextDimensionId:  1,
               _NextConstraintId: 1,
               _Revision:         0,
               _Units:           "mm".to_string(),
               _Plane:           SketchPlane::Xy(), }
    }

    pub fn Revision(&self) -> u64 { self._Revision }

    pub fn NextEntityId(&self) -> u32 { self._NextEntityId }

    pub fn Dimensions(&self) -> Arr<'_, crate::fleck::sketch_dimension::SketchDimension>
    {
        self._Dimensions.Arr()
    }

    pub fn DimensionCount(&self) -> u32 { self._Dimensions.Size() }

    pub fn Constraints(&self) -> Arr<'_, SketchConstraintRule> { self._Constraints.Arr() }

    pub fn ConstraintCount(&self) -> u32 { self._Constraints.Size() }

    /// Append a persistent constraint rule and advance the document revision.
    pub fn AddConstraintRule(&mut self, mut rule: SketchConstraintRule) -> u32
    {
        let id = self._NextConstraintId;
        self._NextConstraintId += 1;
        rule._Id = id;
        self._Constraints.Push(rule);
        self._Revision += 1;
        id
    }

    /// Insert a constraint rule with its saved ID during deserialization.
    pub fn InsertConstraintRule(&mut self, rule: SketchConstraintRule)
    {
        if rule._Id >= self._NextConstraintId {
            self._NextConstraintId = rule._Id + 1;
        }
        self._Constraints.Push(rule);
    }

    // Find dimension
    pub fn FindDimension(&self, id: u32)
                         -> Option<&crate::fleck::sketch_dimension::SketchDimension>
    {
        let mut i = 0u32;
        while i < self._Dimensions.Size() {
            let dim = self._Dimensions.Arr().Get(i).unwrap();
            if dim._Id == id {
                return Some(dim);
            }
            i += 1;
        }
        None
    }

    pub fn NextDimensionId(&self) -> u32 { self._NextDimensionId }

    // Add dimension
    pub fn AddDimension(&mut self, mut dim: crate::fleck::sketch_dimension::SketchDimension)
                        -> u32
    {
        let id = self._NextDimensionId;
        self._NextDimensionId += 1;
        dim._Id = id;
        self._Dimensions.Push(dim);
        self._Revision += 1;
        id
    }

    // Insert dimension
    pub fn InsertDimension(&mut self, dim: crate::fleck::sketch_dimension::SketchDimension)
    {
        self._NextDimensionId = self._NextDimensionId.max(dim._Id + 1);
        self.RemoveDimension(dim._Id);
        self._Dimensions.Push(dim);
        self._Revision += 1;
    }

    // Remove dimension
    pub fn RemoveDimension(&mut self, id: u32) -> bool
    {
        let mut found = None;
        let mut i = 0u32;
        while i < self._Dimensions.Size() {
            if self._Dimensions.Arr().Get(i).unwrap()._Id == id {
                found = Some(i);
                break;
            }
            i += 1;
        }
        if let Some(idx) = found {
            let mut new_stash = Stash::WithCapacity(self._Dimensions.Size() - 1);
            let mut j = 0u32;
            while j < self._Dimensions.Size() {
                if j != idx {
                    new_stash.Push(*self._Dimensions.Arr().Get(j).unwrap());
                }
                j += 1;
            }
            self._Dimensions = new_stash;
            self._Revision += 1;
            true
        } else {
            false
        }
    }

    // Clear dimensions
    pub fn ClearDimensions(&mut self)
    {
        self._Dimensions = Stash::New();
        self._Revision += 1;
    }

    // Mark the document as modified
    pub fn Touch(&mut self) { self._Revision += 1; }

    // Append point data
    pub fn AppendPointData(&mut self, offset: u32, points: Arr<'_, SketchPoint>)
                           -> Result<(), String>
    {
        if offset == self._PointArena.Size() {
            points.Traverse(|point| self._PointArena.Push(*point));
            return Ok(());
        }
        let end = offset.checked_add(points.Size())
                        .ok_or("Polyline point count overflow")?;
        if end > self._PointArena.Size() {
            return Err("Invalid polyline point offset".into());
        }
        let mut valid = true;
        crate::silo::USeg::FromLen(points.Size()).Traverse(|i| {
                                                     valid &=
                                                         self._PointArena[offset + i] == points[i]
                                                 });
        if !valid {
            return Err("Polyline point data does not match history".into());
        }
        return Ok(());
    }

    // Restore settings
    pub fn RestoreSettings(&mut self, units: &str, plane: SketchPlane,
                           layers: Arr<'_, SketchLayer>, groups: Arr<'_, SketchGroup>,
                           revision: u64)
                           -> Result<(), String>
    {
        if units.is_empty() || units.len() > 32 || revision > u64::MAX - 100_000 {
            return Err("Invalid sketch units or revision".into());
        }
        let finite = |v: [f64; 3]| v.iter().all(|n| n.is_finite());
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = [plane._U[1] * plane._V[2] - plane._U[2] * plane._V[1],
                     plane._U[2] * plane._V[0] - plane._U[0] * plane._V[2],
                     plane._U[0] * plane._V[1] - plane._U[1] * plane._V[0]];
        if !finite(plane._Origin)
           || !finite(plane._U)
           || !finite(plane._V)
           || !finite(plane._Normal)
           || (dot(plane._U, plane._U) - 1.0).abs() > 1e-8
           || (dot(plane._V, plane._V) - 1.0).abs() > 1e-8
           || dot(plane._U, plane._V).abs() > 1e-8
           || (dot(cross, plane._Normal) - 1.0).abs() > 1e-8
           || (dot(plane._Normal, plane._Normal) - 1.0).abs() > 1e-8
        {
            return Err("Sketch workplane must have a finite orthonormal basis".into());
        }
        let mut layerIds = std::collections::BTreeSet::new();
        let mut groupIds = std::collections::BTreeSet::new();
        let mut valid = true;
        layers.Traverse(|layer| valid &= layer.Id() != u32::MAX && layerIds.insert(layer.Id()));
        groups.Traverse(|group| valid &= group.Id() != u32::MAX && groupIds.insert(group.Id()));
        self.Entities().Traverse(|entity| {
                           valid &= layerIds.contains(&entity.LayerId())
                                    && (entity.GroupId() == u32::MAX
                                        || groupIds.contains(&entity.GroupId()));
                           if entity.GroupId() != u32::MAX {
                               let mut found = false;
                               groups.Traverse(|group| {
                                         if group.Id() == entity.GroupId() {
                                             group.MemberIds()
                                                  .Traverse(|id| found |= *id == entity.Id());
                                         }
                                     });
                               valid &= found;
                           }
                       });
        groups.Traverse(|group| {
                  let mut members = std::collections::BTreeSet::new();
                  group.MemberIds().Traverse(|id| {
                                       valid &= members.insert(*id)
                                                && self.FindEntity(*id)
                                                       .is_some_and(|e| e.GroupId() == group.Id())
                                   });
              });
        if !valid || !layerIds.contains(&0) {
            return Err("Duplicate or dangling sketch layer/group references".into());
        }
        self._Layers.Clear();
        layers.Traverse(|layer| self._Layers.Push(layer.clone()));
        self._Groups.Clear();
        groups.Traverse(|group| self._Groups.Push(group.clone()));
        self._Units = units.into();
        self._Plane = plane;
        self._Revision = revision;
        return Ok(());
    }

    pub fn Units(&self) -> &str { &self._Units }

    // Set units
    pub fn SetUnits(&mut self, units: impl Into<String>)
    {
        self._Units = units.into();
        self._Revision += 1;
    }

    pub fn Plane(&self) -> &SketchPlane { &self._Plane }

    // Set plane
    pub fn SetPlane(&mut self, plane: SketchPlane)
    {
        self._Plane = plane;
        self._Revision += 1;
    }

    pub fn EntityCount(&self) -> u32 { self._Entities.Size() }

    pub fn Entities(&self) -> Arr<'_, SketchEntity> { self._Entities.Arr() }

    pub fn PointArena(&self) -> Arr<'_, SketchPoint> { self._PointArena.Arr() }

    // Collect the referenced points from the document's point arena
    pub fn PolylinePoints(&self, offset: u32, count: u32) -> Buff<SketchPoint>
    {
        let mut stash = Stash::New();
        let arena = self._PointArena.Arr();
        let mut i = 0u32;
        while i < count {
            if let Some(pt) = arena.Get(offset + i) {
                stash.Push(*pt);
            }
            i += 1;
        }
        stash.IntoBuff()
    }

    pub fn LayerCount(&self) -> u32 { self._Layers.Size() }

    pub fn Layers(&self) -> Arr<'_, SketchLayer> { self._Layers.Arr() }

    // Add layer
    pub fn AddLayer(&mut self, name: impl Into<String>) -> u32
    {
        let mut max_id = 0u32;
        self._Layers.Arr().Traverse(|l| max_id = max_id.max(l.Id()));
        let new_id = max_id + 1;
        self._Layers.Push(SketchLayer::New(new_id, name));
        new_id
    }

    // Find layer
    pub fn FindLayer(&self, id: u32) -> Option<&SketchLayer>
    {
        let mut index = None;
        let mut i = 0u32;
        self._Layers.Arr().Traverse(|l| {
                              if l.Id() == id {
                                  index = Some(i);
                              }
                              i += 1;
                          });
        index.map(|idx| &self._Layers[idx])
    }

    /// Evaluates if an entity is eligible for solid generation, wireframe export, and SVG output.
    pub fn IsExportable(&self, entity: &SketchEntity) -> bool
    {
        if entity.IsConstruction() {
            return false;
        }
        if let Some(layer) = self.FindLayer(entity.LayerId())
           && (!layer.IsVisible() || layer.IsConstruction())
        {
            return false;
        }
        true
    }

    // Find layer mutable
    pub fn FindLayerMut(&mut self, id: u32) -> Option<&mut SketchLayer>
    {
        let mut index = None;
        let mut i = 0u32;
        self._Layers.Arr().Traverse(|l| {
                              if l.Id() == id {
                                  index = Some(i);
                              }
                              i += 1;
                          });
        index.map(|idx| &mut self._Layers[idx])
    }

    // Group count
    pub fn GroupCount(&self) -> u32 { self._Groups.Size() }

    pub fn Groups(&self) -> Arr<'_, SketchGroup> { self._Groups.Arr() }

    // Find group
    pub fn FindGroup(&self, id: u32) -> Option<&SketchGroup>
    {
        let mut index = None;
        let mut i = 0u32;
        self._Groups.Arr().Traverse(|g| {
                              if g.Id() == id {
                                  index = Some(i);
                              }
                              i += 1;
                          });
        index.map(|idx| &self._Groups[idx])
    }

    // Find group mutable
    pub fn FindGroupMut(&mut self, id: u32) -> Option<&mut SketchGroup>
    {
        let mut index = None;
        let mut i = 0u32;
        self._Groups.Arr().Traverse(|g| {
                              if g.Id() == id {
                                  index = Some(i);
                              }
                              i += 1;
                          });
        index.map(|idx| &mut self._Groups[idx])
    }

    // Binary search ID lookup
    fn FindSlot(&self, id: u32) -> u32
    {
        let sz = self._IdSlots.Size();
        if sz == 0 {
            return u32::MAX;
        }
        let slots = self._IdSlots.Arr();
        let seg = USeg::FromLen(sz);
        let pos = seg.BinarySearch(|idx| {
                         let slot = slots.Get(idx).unwrap();
                         slot._Id.cmp(&id)
                     });
        match pos {
            Ok(idx) => slots.Get(idx).unwrap()._Index,
            Err(_) => u32::MAX,
        }
    }

    // Find a sketch entity by its stable ID
    pub fn FindEntity(&self, id: u32) -> Option<&SketchEntity>
    {
        let idx = self.FindSlot(id);
        if idx == u32::MAX {
            None
        } else {
            Some(&self._Entities[idx])
        }
    }

    // Find entity mutable
    pub fn FindEntityMut(&mut self, id: u32) -> Option<&mut SketchEntity>
    {
        let idx = self.FindSlot(id);
        if idx == u32::MAX {
            None
        } else {
            Some(&mut self._Entities[idx])
        }
    }

    // Insert entity
    pub fn InsertEntity(&mut self, entity: SketchEntity) -> u32 { self.AppendEntity(entity) }

    /// Fast monotonic entity append or sorted binary-search insertion.
    pub fn AppendEntity(&mut self, entity: SketchEntity) -> u32
    {
        if entity.Id() >= self._NextEntityId {
            self._NextEntityId = entity.Id() + 1;
        }
        let id = entity.Id();
        let idx = self._Entities.Size();
        self._Entities.Push(entity);

        let sz = self._IdSlots.Size();
        let new_slot = SketchIdSlot { _Id:    id,
                                      _Index: idx, };
        if sz == 0 || id > self._IdSlots[sz - 1]._Id {
            // Fast O(1) path for monotonic ID sequences
            self._IdSlots.Push(new_slot);
        } else {
            // Binary search insertion for sparse or out-of-order IDs
            let slots = self._IdSlots.Arr();
            let seg = USeg::FromLen(sz);
            let insert_idx = match seg.BinarySearch(|i| slots.Get(i).unwrap()._Id.cmp(&id)) {
                Ok(pos) => pos,
                Err(pos) => pos,
            };
            let mut temp = Stash::WithCapacity(sz + 1);
            let mut i = 0u32;
            while i < insert_idx {
                temp.Push(*slots.Get(i).unwrap());
                i += 1;
            }
            temp.Push(new_slot);
            while i < sz {
                temp.Push(*slots.Get(i).unwrap());
                i += 1;
            }
            self._IdSlots = temp;
        }

        self._Revision += 1;
        id
    }

    // Insert entity internal
    fn InsertEntityInternal(&mut self, entity: SketchEntity) -> u32 { self.AppendEntity(entity) }

    // Allocate id
    fn AllocateId(&mut self) -> u32
    {
        let id = self._NextEntityId;
        self._NextEntityId += 1;
        id
    }

    // Add line
    pub fn AddLine(&mut self, start: SketchPoint, end: SketchPoint) -> Result<u32, String>
    {
        if !start.IsFinite() || !end.IsFinite() {
            return Err("Line endpoints must be finite numbers".into());
        }
        if start.DistanceSqTo(end) < 1e-12 {
            return Err("Line segment length must be strictly positive".into());
        }
        let id = self.AllocateId();
        let line = LineSegment::New(start, end);
        let entity = SketchEntity::New(id, SketchPrimitive::Line(line));
        Ok(self.InsertEntityInternal(entity))
    }

    // Add circle
    pub fn AddCircle(&mut self, center: SketchPoint, radius: f64) -> Result<u32, String>
    {
        if !center.IsFinite() || !radius.is_finite() {
            return Err("Circle parameters must be finite numbers".into());
        }
        if radius <= 1e-9 {
            return Err("Circle radius must be strictly positive".into());
        }
        let id = self.AllocateId();
        let circle = Circle::New(center, radius);
        let entity = SketchEntity::New(id, SketchPrimitive::Circle(circle));
        Ok(self.InsertEntityInternal(entity))
    }

    // Add arc
    pub fn AddArc(&mut self, center: SketchPoint, radius: f64, start: f64, sweep: f64)
                  -> Result<u32, String>
    {
        if !center.IsFinite() || !radius.is_finite() || !start.is_finite() || !sweep.is_finite() {
            return Err("Arc parameters must be finite numbers".into());
        }
        if radius <= 1e-9 {
            return Err("Arc radius must be strictly positive".into());
        }
        if sweep.abs() <= 1e-9 || sweep.abs() >= (2.0 * std::f64::consts::PI + 1e-9) {
            return Err("Arc sweep must be strictly between 0 and 2*pi radians".into());
        }
        let id = self.AllocateId();
        let arc = CircularArc::New(center, radius, start, sweep);
        let entity = SketchEntity::New(id, SketchPrimitive::Arc(arc));
        Ok(self.InsertEntityInternal(entity))
    }

    // Add ellipse
    pub fn AddEllipse(&mut self, center: SketchPoint, semi_major: f64, semi_minor: f64,
                      rotation: f64)
                      -> Result<u32, String>
    {
        if !center.IsFinite()
           || !semi_major.is_finite()
           || !semi_minor.is_finite()
           || !rotation.is_finite()
        {
            return Err("Ellipse parameters must be finite numbers".into());
        }
        if semi_major <= 1e-9 || semi_minor <= 1e-9 {
            return Err("Ellipse semiaxes must be strictly positive".into());
        }
        let id = self.AllocateId();
        let ellipse = Ellipse::New(center, semi_major, semi_minor, rotation);
        let entity = SketchEntity::New(id, SketchPrimitive::Ellipse(ellipse));
        Ok(self.InsertEntityInternal(entity))
    }

    // Add polyline
    pub fn AddPolyline(&mut self, points: Arr<'_, SketchPoint>, is_closed: bool)
                       -> Result<u32, String>
    {
        let count = points.Len();
        if is_closed && count < 3 {
            return Err("Closed polyline requires at least 3 points".into());
        }
        if !is_closed && count < 2 {
            return Err("Open polyline requires at least 2 points".into());
        }

        let mut all_finite = true;
        points.Traverse(|pt| {
                  all_finite &= pt.IsFinite();
              });
        if !all_finite {
            return Err("All polyline points must be finite numbers".into());
        }

        let offset = self._PointArena.Size();
        points.Traverse(|pt| {
                  self._PointArena.Push(*pt);
              });

        let id = self.AllocateId();
        let header = PolylineHeader::New(offset, count, is_closed);
        let mut entity = SketchEntity::New(id, SketchPrimitive::Polyline(header));
        entity.SetCachedBounds(SketchPrimitive::Polyline(header).Bounds(self._PointArena.Arr()));
        Ok(self.InsertEntityInternal(entity))
    }

    // Remove entity
    pub fn RemoveEntity(&mut self, id: u32) -> Result<SketchEntity, String>
    {
        let ent_idx = self.FindSlot(id);
        if ent_idx == u32::MAX {
            return Err(format!("Entity {} not found", id));
        }

        // 1. Remove from _Entities
        let mut new_entities = Stash::WithCapacity(self._Entities.Size().saturating_sub(1));
        let mut removed = None;
        let mut i = 0u32;
        let arr = self._Entities.Arr();
        while i < arr.Len() {
            let e = arr.Get(i).unwrap().clone();
            if i == ent_idx {
                removed = Some(e);
            } else {
                new_entities.Push(e);
            }
            i += 1;
        }
        self._Entities = new_entities;

        // 2. Remove from _IdSlots and decrement indices > ent_idx in a single O(N) pass
        let sz = self._IdSlots.Size();
        let mut new_slots = Stash::WithCapacity(sz.saturating_sub(1));
        let slots = self._IdSlots.Arr();
        let mut j = 0u32;
        while j < sz {
            let mut s = *slots.Get(j).unwrap();
            if s._Id != id {
                if s._Index > ent_idx {
                    s._Index -= 1;
                }
                new_slots.Push(s);
            }
            j += 1;
        }
        self._IdSlots = new_slots;
        self._Revision += 1;

        removed.ok_or_else(|| "Failed to extract entity".into())
    }

    // Compute bounds
    pub fn ComputeBounds(&self) -> SketchBounds
    {
        let mut bounds = SketchBounds::Empty();
        self._Entities.Arr().Traverse(|e| {
                                bounds.ExpandByBounds(e.CachedBounds());
                            });
        self._Dimensions.Arr().Traverse(|dim| {
                                  bounds.ExpandByPoint(dim._P1);
                                  bounds.ExpandByPoint(dim._P2);
                                  bounds.ExpandByPoint(dim._TextPos);
                                  let ((e1a, e1b), (e2a, e2b)) = dim.ExtensionLines();
                                  bounds.ExpandByPoint(e1a);
                                  bounds.ExpandByPoint(e1b);
                                  bounds.ExpandByPoint(e2a);
                                  bounds.ExpandByPoint(e2b);
                              });
        bounds
    }
}

//-------------------------------------------------------------------------------------------------
