// sketch_constraint.rs ------------------------------------------------------------------------------------------------
//! 2D Geometric Constraint Solver Engine for planar sketch systems.
//! Supports iterative DoF relaxation for coincident, horizontal, vertical, parallel,
//! perpendicular, distance, length, concentric, tangent, and symmetric constraints.

use crate::fleck::sketch::{SketchDocument, SketchPoint, SketchPrimitive};
use crate::heist::CancellationToken;
use crate::silo::{ Arr, Buff, IArr, MutArr, Stash, USeg };
use crate::fleck::{ SketchHistory, SketchPatchBuilder };
use crate::rube::{ IStagedWork, PollStatus };

// Geometric constraint preparation and iterative solving of sketch control points.

//-------------------------------------------------------------------------------------------------

/// Target reference to a geometric control point on a sketch entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PointTarget
{
    LineStart(u32),
    LineEnd(u32),
    CircleCenter(u32),
    EllipseCenter(u32),
    ArcStart(u32),
    ArcEnd(u32),
    ArcCenter(u32),
    PolylineVertex { entity: u32, index: u32 },
    FreePoint(u32),
}

/// Geometric constraint types supported by the 2D sketch solver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GeometricConstraintKind
{
    Coincident { _PtA: u32, _PtB: u32 },
    Horizontal { _PtA: u32, _PtB: u32 },
    Vertical { _PtA: u32, _PtB: u32 },
    Distance { _PtA: u32, _PtB: u32, _Distance: f64 },
    Length { _LineStart: u32, _LineEnd: u32, _Length: f64 },
    Parallel { _Line1Start: u32, _Line1End: u32, _Line2Start: u32, _Line2End: u32 },
    Perpendicular { _Line1Start: u32, _Line1End: u32, _Line2Start: u32, _Line2End: u32 },
    Concentric { _CenterA: u32, _CenterB: u32 },
    Tangent { _LineStart: u32, _LineEnd: u32, _Center: u32, _Radius: f64 },
    Symmetric { _PtA: u32, _PtB: u32, _AxisStart: u32, _AxisEnd: u32 },
    Fixed { _Pt: u32, _Position: SketchPoint },
}

impl GeometricConstraintKind
{
    pub fn Glyph(&self) -> &'static str
    {
        match self {
            Self::Coincident { .. } => "•",
            Self::Horizontal { .. } => "H",
            Self::Vertical { .. } => "V",
            Self::Distance { .. } => "D",
            Self::Length { .. } => "L",
            Self::Parallel { .. } => "//",
            Self::Perpendicular { .. } => "⊥",
            Self::Concentric { .. } => "◎",
            Self::Tangent { .. } => "T",
            Self::Symmetric { .. } => "SYM",
            Self::Fixed { .. } => "⚓",
        }
    }
}

/// Outcome classification for a constraint solve attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SolverStatus
{
    Converged,
    Unconstrained,
    DidNotConverge,
    Unsupported,
}

/// Result of an iterative constraint relaxation solve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolverResult
{
    pub _Status:      SolverStatus,
    pub _Converged:   bool,
    pub _Iterations:  u32,
    pub _MaxResidual: f64,
}

//-------------------------------------------------------------------------------------------------

/// Mutable solver-local coordinates associated with one constrained sketch control point.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SolverPoint
{
    _Pos:   SketchPoint,
    _Fixed: bool,
}

/// Solver-local points and constraints retain their indices as new entries are appended.
#[derive( Clone, Default)]
pub struct ConstraintSolver
{
    _Points:      Stash< SolverPoint>,
    _Constraints: Stash< GeometricConstraintKind>,
    _Verified:    bool,
}

impl std::fmt::Debug for ConstraintSolver
{
    // Summarize the state without copying the point buffers.
    fn  fmt( &self, f: &mut std::fmt::Formatter< '_>) -> std::fmt::Result
    {
        f.debug_struct( "ConstraintSolver").field( "points", &self.PointCount())
            .field( "constraints", &self.ConstraintCount()).field( "verified", &self._Verified).finish()
    }
}

impl ConstraintSolver
{
    // Start without a solution.
    pub fn  New() -> Self { Self::default() }

    // Append one point and return its stable solver index.
    pub fn  AddPoint( &mut self, pos: SketchPoint, fixed: bool) -> u32
    {
        let     id = self.PointCount();
        self._Points.Push( SolverPoint { _Pos: pos, _Fixed: fixed });
        self._Verified = false;
        id
    }

    pub fn  PointCount( &self) -> u32 { self._Points.Size() }

    pub fn  GetPoint( &self, id: u32) -> Option< SketchPoint>
    {
        self._Points.Arr().Get( id).map( |p| p._Pos)
    }

    // Changing a point invalidates the previously checked solution.
    pub fn  SetPoint( &mut self, id: u32, pos: SketchPoint) -> bool
    {
        if id >= self.PointCount()
        {
            return false;
        }
        self._Points[id]._Pos = pos;
        self._Verified = false;
        true
    }

    // Append a constraint without copying its predecessors.
    pub fn  AddConstraint( &mut self, constraint: GeometricConstraintKind) -> u32
    {
        let     id = self.ConstraintCount();
        self._Constraints.Push( constraint);
        self._Verified = false;
        id
    }

    pub fn  ConstraintCount( &self) -> u32 { self._Constraints.Size() }

    // Direct and Rube callers share candidate storage, validation and publication.
    pub fn  Solve( &mut self, maxIterations: u32, tolerance: f64) -> SolverResult
    {
        let mut slot = ConstraintSolveSlot::New( self, maxIterations, tolerance);
        slot.Submit().expect( "A new solver slot is idle");
        loop
        {
            match slot.Poll()
            {
                PollStatus::Pending => continue,
                PollStatus::CompletedOk => {
                    slot.Publish().expect( "A direct solve cannot be cancelled");
                    return slot.LastResult().unwrap();
                }
                PollStatus::CompletedErr( ConstraintSolveError::DidNotConverge( result)) => return result,
                PollStatus::CompletedErr( _) => return SolverResult {
                    _Status:      SolverStatus::Unsupported,
                    _Converged:   false,
                    _Iterations:  0,
                    _MaxResidual: f64::INFINITY,
                },
            }
        }
    }

    // Allocate independent position and fixed-point buffers for solving
    fn  Scratch( &self) -> ( Buff< SketchPoint>, Buff< bool>)
    {
        return (
            Buff::FromDispenser( self.PointCount(), |i| self._Points[i]._Pos),
            Buff::FromDispenser( self.PointCount(), |i| self._Points[i]._Fixed),
        );
    }

    // Write positions
    fn  WritePositions( &mut self, positions: Arr< '_, SketchPoint>)
    {
        positions.USeg().Traverse( |i| self._Points[i]._Pos = positions[i]);
    }

    // Relax sweep
    fn  RelaxSweep( &self, positions: MutArr< '_, SketchPoint>, fixed: Arr< '_, bool>) -> ( f64, bool)
    {
        let     positions: &mut [SketchPoint] = positions.into();
        let     fixed: &[bool] = fixed.into();
        let     mut maxResidual = 0.0_f64;
        let     mut finite = true;
        self._Constraints.Arr().Traverse( |constraint| {
            let     residual = Self::RelaxConstraint( constraint, positions, fixed);
            finite &= residual.is_finite();
            maxResidual = maxResidual.max( residual);
        });
        return ( maxResidual, finite);
    }

    // Relax constraint
    fn RelaxConstraint(c: &GeometricConstraintKind, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        match *c {
            GeometricConstraintKind::Coincident { _PtA: a, _PtB: b }
            | GeometricConstraintKind::Concentric { _CenterA: a, _CenterB: b } => {
                Self::RelaxCoincident(a as usize, b as usize, pts, fixed)
            }
            GeometricConstraintKind::Horizontal { _PtA: a, _PtB: b } => {
                Self::RelaxHorizontal(a as usize, b as usize, pts, fixed)
            }
            GeometricConstraintKind::Vertical { _PtA: a, _PtB: b } => {
                Self::RelaxVertical(a as usize, b as usize, pts, fixed)
            }
            GeometricConstraintKind::Distance { _PtA: a, _PtB: b, _Distance: d }
            | GeometricConstraintKind::Length { _LineStart: a, _LineEnd: b, _Length: d } => {
                Self::RelaxDistance(a as usize, b as usize, d, pts, fixed)
            }
            GeometricConstraintKind::Parallel { _Line1Start: s1, _Line1End: e1, _Line2Start: s2, _Line2End: e2 } => {
                Self::RelaxParallel(s1 as usize, e1 as usize, s2 as usize, e2 as usize, pts, fixed)
            }
            GeometricConstraintKind::Perpendicular { _Line1Start: s1, _Line1End: e1, _Line2Start: s2, _Line2End: e2 } => {
                Self::RelaxPerpendicular(s1 as usize, e1 as usize, s2 as usize, e2 as usize, pts, fixed)
            }
            GeometricConstraintKind::Tangent { _LineStart: s, _LineEnd: e, _Center: c, _Radius: r } => {
                Self::RelaxTangent(s as usize, e as usize, c as usize, r, pts, fixed)
            }
            GeometricConstraintKind::Symmetric { _PtA: a, _PtB: b, _AxisStart: s, _AxisEnd: e } => {
                Self::RelaxSymmetric(a as usize, b as usize, s as usize, e as usize, pts, fixed)
            }
            GeometricConstraintKind::Fixed { _Pt: p, _Position: target } => {
                let idx = p as usize;
                if idx < pts.len() {
                    let err = pts[idx].DistanceTo(target);
                    if !fixed[idx]
                    {
                        pts[idx] = target;
                    }
                    err
                } else {
                    f64::NAN
                }
            }
        }
    }

    // Relax coincident
    fn RelaxCoincident(a: usize, b: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if a >= pts.len() || b >= pts.len() || a == b { return f64::NAN; }
        let pA = pts[a];
        let pB = pts[b];
        let dx = pB._X - pA._X;
        let dy = pB._Y - pA._Y;
        let dist = (dx * dx + dy * dy).sqrt();
        if fixed[a] && fixed[b] { return dist; }
        if fixed[a] {
            pts[b] = pA;
        } else if fixed[b] {
            pts[a] = pB;
        } else {
            let midX = (pA._X + pB._X) * 0.5;
            let midY = (pA._Y + pB._Y) * 0.5;
            pts[a] = SketchPoint::New(midX, midY);
            pts[b] = SketchPoint::New(midX, midY);
        }
        dist
    }

    // Relax horizontal
    fn RelaxHorizontal(a: usize, b: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if a >= pts.len() || b >= pts.len() || a == b { return f64::NAN; }
        let diff = (pts[b]._Y - pts[a]._Y).abs();
        if fixed[a] && fixed[b] { return diff; }
        if fixed[a] {
            pts[b]._Y = pts[a]._Y;
        } else if fixed[b] {
            pts[a]._Y = pts[b]._Y;
        } else {
            let midY = (pts[a]._Y + pts[b]._Y) * 0.5;
            pts[a]._Y = midY;
            pts[b]._Y = midY;
        }
        diff
    }

    // Relax vertical
    fn RelaxVertical(a: usize, b: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if a >= pts.len() || b >= pts.len() || a == b { return f64::NAN; }
        let diff = (pts[b]._X - pts[a]._X).abs();
        if fixed[a] && fixed[b] { return diff; }
        if fixed[a] {
            pts[b]._X = pts[a]._X;
        } else if fixed[b] {
            pts[a]._X = pts[b]._X;
        } else {
            let midX = (pts[a]._X + pts[b]._X) * 0.5;
            pts[a]._X = midX;
            pts[b]._X = midX;
        }
        diff
    }

    // Relax distance
    fn RelaxDistance(a: usize, b: usize, target: f64, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if a >= pts.len() || b >= pts.len() || a == b { return f64::NAN; }
        let pA = pts[a];
        let pB = pts[b];
        let dx = pB._X - pA._X;
        let dy = pB._Y - pA._Y;
        if !target.is_finite() || target < 0.0 { return f64::NAN; }
        let curDist = (dx * dx + dy * dy).sqrt();
        let err = (curDist - target).abs();
        if curDist < 1e-12 || (fixed[a] && fixed[b]) { return err; }

        let factor = (curDist - target) / curDist;
        let shiftX = dx * factor;
        let shiftY = dy * factor;

        if fixed[a] {
            pts[b]._X -= shiftX;
            pts[b]._Y -= shiftY;
        } else if fixed[b] {
            pts[a]._X += shiftX;
            pts[a]._Y += shiftY;
        } else {
            pts[a]._X += shiftX * 0.5;
            pts[a]._Y += shiftY * 0.5;
            pts[b]._X -= shiftX * 0.5;
            pts[b]._Y -= shiftY * 0.5;
        }
        err
    }

    // Relax parallel
    fn RelaxParallel(s1: usize, e1: usize, s2: usize, e2: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if s1 >= pts.len() || e1 >= pts.len() || s2 >= pts.len() || e2 >= pts.len() { return f64::NAN; }
        let d1x = pts[e1]._X - pts[s1]._X;
        let d1y = pts[e1]._Y - pts[s1]._Y;
        let d2x = pts[e2]._X - pts[s2]._X;
        let d2y = pts[e2]._Y - pts[s2]._Y;
        let len1 = (d1x * d1x + d1y * d1y).sqrt();
        let len2 = (d2x * d2x + d2y * d2y).sqrt();
        if len1 < 1e-12 || len2 < 1e-12 { return f64::NAN; }

        let cross = (d1x * d2y - d1y * d2x) / (len1 * len2);
        let angErr = cross.abs();
        if angErr < 1e-9 { return angErr; }

        // Align line 2 direction with line 1 if line 1 fixed, else average
        let ang1 = d1y.atan2(d1x);
        let ang2 = d2y.atan2(d2x);
        let targetAng = if fixed[s1] && fixed[e1] {
            ang1
        } else if fixed[s2] && fixed[e2] {
            ang2
        } else {
            ang1 + (ang2 - ang1) * 0.5
        };

        if !fixed[e2] {
            pts[e2]._X = pts[s2]._X + len2 * targetAng.cos();
            pts[e2]._Y = pts[s2]._Y + len2 * targetAng.sin();
        }
        if !fixed[e1] && !(fixed[s1] && fixed[e1]) {
            pts[e1]._X = pts[s1]._X + len1 * targetAng.cos();
            pts[e1]._Y = pts[s1]._Y + len1 * targetAng.sin();
        }
        angErr
    }

    // Relax perpendicular
    fn RelaxPerpendicular(s1: usize, e1: usize, s2: usize, e2: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if s1 >= pts.len() || e1 >= pts.len() || s2 >= pts.len() || e2 >= pts.len() { return f64::NAN; }
        let d1x = pts[e1]._X - pts[s1]._X;
        let d1y = pts[e1]._Y - pts[s1]._Y;
        let d2x = pts[e2]._X - pts[s2]._X;
        let d2y = pts[e2]._Y - pts[s2]._Y;
        let len1 = (d1x * d1x + d1y * d1y).sqrt();
        let len2 = (d2x * d2x + d2y * d2y).sqrt();
        if len1 < 1e-12 || len2 < 1e-12 { return f64::NAN; }

        let dot = (d1x * d2x + d1y * d2y) / (len1 * len2);
        let dotErr = dot.abs();
        if dotErr < 1e-9 { return dotErr; }

        let ang1 = d1y.atan2(d1x);
        let perpAng = ang1 + std::f64::consts::FRAC_PI_2;

        if !fixed[e2] {
            pts[e2]._X = pts[s2]._X + len2 * perpAng.cos();
            pts[e2]._Y = pts[s2]._Y + len2 * perpAng.sin();
        }
        dotErr
    }

    // Relax tangent
    fn RelaxTangent(s: usize, e: usize, c: usize, r: f64, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if s >= pts.len() || e >= pts.len() || c >= pts.len() { return f64::NAN; }
        let pS = pts[s];
        let pE = pts[e];
        if !r.is_finite() || r <= 0.0 { return f64::NAN; }
        let pC = pts[c];
        let dx = pE._X - pS._X;
        let dy = pE._Y - pS._Y;
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-12 { return f64::NAN; }

        let     nx = -dy / len;
        let     ny = dx / len;
        let     distance = ( pC._X - pS._X) * nx + ( pC._Y - pS._Y) * ny;
        let     shift = r.copysign( distance) - distance;
        let     err = shift.abs();

        if !fixed[c] {
            pts[c]._X += nx * shift;
            pts[c]._Y += ny * shift;
        } else {
            if !fixed[s] {
                pts[s]._X -= nx * shift * 0.5;
                pts[s]._Y -= ny * shift * 0.5;
            }
            if !fixed[e] {
                pts[e]._X -= nx * shift * 0.5;
                pts[e]._Y -= ny * shift * 0.5;
            }
        }
        err
    }

    // Relax symmetric
    fn RelaxSymmetric(a: usize, b: usize, s: usize, e: usize, pts: &mut [SketchPoint], fixed: &[bool]) -> f64
    {
        if a >= pts.len() || b >= pts.len() || s >= pts.len() || e >= pts.len() { return f64::NAN; }
        let pA = pts[a];
        let pB = pts[b];
        let pS = pts[s];
        let pE = pts[e];
        let axisDx = pE._X - pS._X;
        let axisDy = pE._Y - pS._Y;
        let axisLen = (axisDx * axisDx + axisDy * axisDy).sqrt();
        if axisLen < 1e-12 { return f64::NAN; }

        // Reflection requires both a midpoint on the axis and a normal joining segment.
        let     ux = axisDx / axisLen;
        let     uy = axisDy / axisLen;
        let     offset = ( pA._X - pS._X) * ux + ( pA._Y - pS._Y) * uy;
        let     dx = 2.0 * ( pS._X + offset * ux) - pA._X - pB._X;
        let     dy = 2.0 * ( pS._Y + offset * uy) - pA._Y - pB._Y;
        let     step = if fixed[a] || fixed[b] { 1.0 } else { 0.5 };
        if !fixed[a]
        {
            let     along = dx * ux + dy * uy;
            pts[a]._X += step * ( dx - 2.0 * along * ux);
            pts[a]._Y += step * ( dy - 2.0 * along * uy);
        }
        if !fixed[b]
        {
            pts[b]._X += step * dx;
            pts[b]._Y += step * dy;
        }
        dx.hypot( dy)
    }

    /// Capture source primitives alongside their first solver indices for a checked, single edit.
    pub fn  ExtractFromDocument( doc: &SketchDocument) -> ( Self, ConstraintMapping)
    {
        let mut solver = Self::New();
        let mut sources = Stash::WithCapacity( doc.EntityCount());
        doc.Entities().Traverse( |entity| {
            let     first = solver.PointCount();
            let     locked = doc.FindLayer( entity.LayerId()).is_some_and( |layer| layer.IsLocked());
            match entity.Primitive()
            {
                SketchPrimitive::Line( line) => {
                    solver.AddPoint( line._Start, locked);
                    solver.AddPoint( line._End, locked);
                }
                SketchPrimitive::Circle( circle) => {
                    solver.AddPoint( circle._Center, locked);
                }
                SketchPrimitive::Ellipse( ellipse) => {
                    solver.AddPoint( ellipse._Center, locked);
                }
                SketchPrimitive::Polyline( poly) => {
                    let     pts = doc.PolylinePoints( poly._PointOffset, poly._PointCount);
                    USeg::FromLen( poly._PointCount).Traverse( |i| {
                        solver.AddPoint( pts[i], locked);
                    });
                }
                SketchPrimitive::Arc( arc) => {
                    solver.AddPoint( arc._Center, locked);
                    solver.AddPoint( arc.StartPoint(), locked);
                    solver.AddPoint( arc.EndPoint(), locked);
                }
            }
            sources.Push( ( entity.Id(), first, *entity.Primitive()));
        });
        let     mapping = ConstraintMapping {
            _Revision: doc.Revision(), _Sources: sources.IntoBuff(), _Count: solver.PointCount(),
        };
        ( solver, mapping)
    }

    /// Apply a checked solution when the caller does not keep an undo history.
    pub fn  ApplyToDocument( &self, doc: &mut SketchDocument, mapping: &ConstraintMapping) -> bool
    {
        self.CommitToDocument( doc, mapping, &mut SketchHistory::New( 1)).unwrap_or( false)
    }

    /// Validate every target before submitting one patch, including dependent dimensions, to history.
    pub fn  CommitToDocument( &self, doc: &mut SketchDocument, mapping: &ConstraintMapping,
                              history: &mut SketchHistory) -> Result< bool, String>
    {
        if !self._Verified
        {
            return Err( "A converged solution is required".into());
        }
        if doc.Revision() != mapping._Revision || self.PointCount() != mapping._Count
        {
            return Err( "The sketch or its control points changed since extraction".into());
        }
        let mut patch = SketchPatchBuilder::New();
        let     baseOffset = doc.PointArena().Size();
        let mut pendingPoints = Stash::New();
        let mut error = None;
        mapping._Sources.Span( |&( id, first, source)| {
            let     result = self.StageEntity( doc, &mut patch, baseOffset, &mut pendingPoints, id, first, source);
            error = result.err();
            error.is_none()
        });
        if let Some( reason) = error
        {
            return Err( reason);
        }
        if !pendingPoints.IsEmpty()
        {
            patch.AppendPoints( baseOffset, pendingPoints.Arr());
        }
        let     patch = patch.Build();
        if patch.IsEmpty()
        {
            return Ok( false);
        }
        history.CommitPatch( doc, patch)?;
        Ok( true)
    }

    // Each source contributes a complete primitive or rejects the entire candidate.
    #[allow(clippy::too_many_arguments)]
    fn  StageEntity( &self, doc: &SketchDocument, patch: &mut SketchPatchBuilder, baseOffset: u32,
                     pendingPoints: &mut Stash< SketchPoint>, id: u32, first: u32,
                     source: SketchPrimitive) -> Result< (), String>
    {
        let     old = doc.FindEntity( id).filter( |e| *e.Primitive() == source)
            .ok_or_else( || format!( "Sketch entity #{id} changed since extraction"))?;
        let     point = |offset| self._Points[first + offset]._Pos;
        let mut candidate = source;
        match &mut candidate
        {
            SketchPrimitive::Line( line) => {
                line._Start = point( 0);
                line._End = point( 1);
                if line._Start.DistanceSqTo( line._End) < 1e-12
                {
                    return Err( format!( "Solution collapses line #{id}"));
                }
            }
            SketchPrimitive::Circle( circle) => circle._Center = point( 0),
            SketchPrimitive::Ellipse( ellipse) => ellipse._Center = point( 0),
            SketchPrimitive::Polyline( poly) => {
                let     original = doc.PolylinePoints( poly._PointOffset, poly._PointCount);
                let     changed = USeg::FromLen( poly._PointCount).Span( |i| original[i] == point( i));
                if !changed
                {
                    if doc.FindLayer( old.LayerId()).is_some_and( |layer| layer.IsLocked())
                    {
                        return Err( format!( "Sketch entity #{id} is locked"));
                    }
                    let     newOffset = baseOffset + pendingPoints.Size();
                    let     finite = USeg::FromLen( poly._PointCount).Span( |i| {
                        let     p = point( i);
                        p._X.is_finite() && p._Y.is_finite()
                    });
                    if !finite
                    {
                        return Err( format!( "Non-finite vertex in polyline #{id}"));
                    }
                    USeg::FromLen( poly._PointCount).Traverse( |i| pendingPoints.Push( point( i)));
                    poly._PointOffset = newOffset;
                }
            }
            SketchPrimitive::Arc( arc) => {
                let     start = point( 1);
                let     end = point( 2);
                arc._Center = point( 0);
                if start != arc.StartPoint() || end != arc.EndPoint()
                {
                    let     centre = arc._Center;
                    let     radius = centre.DistanceTo( start);
                    let     angle = |p: SketchPoint| ( p._Y - centre._Y).atan2( p._X - centre._X);
                    let     sign = arc._SweepAngle.signum();
                    let     sweep = ( sign * ( angle( end) - angle( start))).rem_euclid( std::f64::consts::TAU);
                    if !radius.is_finite() || radius <= 1e-9 || sweep <= 1e-9
                    {
                        return Err( format!( "Solution collapses arc #{id}"));
                    }
                    arc._Radius = radius;
                    arc._StartAngle = angle( start);
                    arc._SweepAngle = sign * sweep;
                    if arc.StartPoint().DistanceTo( start) > 1e-9 || arc.EndPoint().DistanceTo( end) > 1e-9
                    {
                        return Err( format!( "Solved endpoints of arc #{id} must share a radius"));
                    }
                }
            }
        }
        if candidate != source
        {
            if doc.FindLayer( old.LayerId()).is_some_and( |layer| layer.IsLocked())
            {
                return Err( format!( "Sketch entity #{id} is locked"));
            }
            let mut new = old.clone();
            new.SetPrimitive( candidate);
            patch.ReplaceEntity( old.clone(), new);
        }
        Ok(())
    }
}

/// Binds the sketch revision and original primitives to contiguous solver control points.
#[derive( Clone, Debug)]
pub struct ConstraintMapping
{
    _Revision:  u64,
    _Sources:   Buff< ( u32, u32, SketchPrimitive)>,
    _Count:     u32,
}

impl ConstraintMapping
{
    // Resolve an entity control point without depending on the order of preceding sketch entities.
    pub fn  PointId( &self, target: PointTarget) -> u32
    {
        let mut result = u32::MAX;
        self._Sources.Span( |&( id, first, source)| {
            result = match ( target, source)
            {
                ( PointTarget::LineStart( key), SketchPrimitive::Line( _))
                | ( PointTarget::CircleCenter( key), SketchPrimitive::Circle( _))
                | ( PointTarget::EllipseCenter( key), SketchPrimitive::Ellipse( _))
                | ( PointTarget::ArcCenter( key), SketchPrimitive::Arc( _)) if key == id => first,
                ( PointTarget::LineEnd( key), SketchPrimitive::Line( _))
                | ( PointTarget::ArcStart( key), SketchPrimitive::Arc( _)) if key == id => first + 1,
                ( PointTarget::ArcEnd( key), SketchPrimitive::Arc( _)) if key == id => first + 2,
                ( PointTarget::PolylineVertex { entity, index }, SketchPrimitive::Polyline( poly))
                    if entity == id && index < poly._PointCount => first + index,
                _ => u32::MAX,
            };
            result == u32::MAX
        });
        result
    }
}

//-------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq)]
pub enum ConstraintSolveError
{
    InvalidTolerance,
    NonFinite,
    DidNotConverge( SolverResult),
    Cancelled,
    SlotUnavailable,
}

#[derive( Clone, Copy)]
enum SolveState
{
    Idle,
    Solving( SolverResult),
    Ready( SolverResult),
    Failed( ConstraintSolveError),
}

/// Owns writable candidate positions for one planar solve. The borrowed solver exposes only its
/// accepted positions until a converged candidate transfers.
pub struct ConstraintSolveSlot< 'a>
{
    _Solver:        &'a mut ConstraintSolver,
    _Candidate:     Buff< SketchPoint>,
    _Fixed:         Buff< bool>,
    _MaxIterations: u32,
    _Tolerance:     f64,
    _Cancel:        Option< &'a CancellationToken>,
    _State:         SolveState,
    _LastResult:    Option< SolverResult>,
}

impl< 'a> ConstraintSolveSlot< 'a>
{
    // Construct ConstraintSolveSlot
    pub fn  New( solver: &'a mut ConstraintSolver, maxIterations: u32, tolerance: f64) -> Self
    {
        let     (candidate, fixed) = solver.Scratch();
        return Self {
            _Solver:        solver,
            _Candidate:     candidate,
            _Fixed:         fixed,
            _MaxIterations: maxIterations,
            _Tolerance:     tolerance,
            _Cancel:        None,
            _State:         SolveState::Idle,
            _LastResult:    None,
        };
    }

    // Construct with cancel
    pub fn  WithCancel( mut self, cancel: &'a CancellationToken) -> Self
    {
        self._Cancel = Some( cancel);
        return self;
    }

    pub fn  Solver( &self) -> &ConstraintSolver { return self._Solver; }

    pub fn  LastResult( &self) -> Option< SolverResult> { return self._LastResult; }

    fn  IsCancelled( &self) -> bool { return self._Cancel.is_some_and( CancellationToken::IsCancelled); }

    // Check that every candidate point has finite coordinates before committing
    fn  CandidateIsFinite( &self) -> bool
    {
        return self._Candidate.Arr().USeg().Span( |i| {
            let     point = self._Candidate[i];
            return point._X.is_finite() && point._Y.is_finite();
        });
    }
}

impl IStagedWork for ConstraintSolveSlot< '_>
{
    type Error = ConstraintSolveError;

    fn  CanSubmit( &self) -> bool { return matches!( self._State, SolveState::Idle); }

    // Submit the prepared work
    fn  Submit( &mut self) -> Result< (), Self::Error>
    {
        if !self.CanSubmit() { return Err( ConstraintSolveError::SlotUnavailable); }
        self._Solver._Verified = false;
        self._Candidate.Arr().USeg().Traverse( |i| self._Candidate[i] = self._Solver._Points[i]._Pos);
        self._State = if self.IsCancelled()
        {
            SolveState::Failed( ConstraintSolveError::Cancelled)
        }
        else if !self._Tolerance.is_finite() || self._Tolerance < 0.0
        {
            SolveState::Failed( ConstraintSolveError::InvalidTolerance)
        }
        else if !self.CandidateIsFinite()
        {
            SolveState::Failed( ConstraintSolveError::NonFinite)
        }
        else if self._Solver.ConstraintCount() == 0
        {
            SolveState::Ready( SolverResult {
                _Status:      SolverStatus::Unconstrained,
                _Converged:   false,
                _Iterations:  0,
                _MaxResidual: 0.0,
            })
        }
        else
        {
            SolveState::Solving( SolverResult {
                _Status:      SolverStatus::DidNotConverge,
                _Converged:   false,
                _Iterations:  0,
                _MaxResidual: f64::INFINITY,
            })
        };
        return Ok(());
    }

    // Poll for work completion
    fn  Poll( &mut self) -> PollStatus< Self::Error>
    {
        if let SolveState::Solving( mut result) = self._State
        {
            self._State = if self.IsCancelled()
            {
                SolveState::Failed( ConstraintSolveError::Cancelled)
            }
            else if result._Iterations == self._MaxIterations
            {
                SolveState::Failed( ConstraintSolveError::DidNotConverge( result))
            }
            else
            {
                let     ( mut residual, mut finite) = self._Solver.RelaxSweep( self._Candidate.MutArr(), self._Fixed.Arr());
                // A later correction can invalidate an earlier constraint. Measure the final points
                // with all movement disabled before publishing a nonzero-tolerance solution.
                if finite && residual > 0.0 && residual <= self._Tolerance
                {
                    let     frozen = Buff::FromDispenser( self._Candidate.Size(), |_| true);
                    ( residual, finite) = self._Solver.RelaxSweep( self._Candidate.MutArr(), frozen.Arr());
                }
                result._Iterations += 1;
                result._MaxResidual = residual;
                result._Converged = residual <= self._Tolerance;
                result._Status = if result._Converged { SolverStatus::Converged } else { SolverStatus::DidNotConverge };
                if !finite || !self.CandidateIsFinite()
                {
                    SolveState::Failed( ConstraintSolveError::NonFinite)
                }
                else if result._Converged
                {
                    SolveState::Ready( result)
                }
                else if result._Iterations == self._MaxIterations
                {
                    SolveState::Failed( ConstraintSolveError::DidNotConverge( result))
                }
                else
                {
                    SolveState::Solving( result)
                }
            };
        }
        return match self._State
        {
            SolveState::Ready(_) => PollStatus::CompletedOk,
            SolveState::Failed( err) => PollStatus::CompletedErr( err),
            _ => PollStatus::Pending,
        };
    }

    // Request cancellation of pending work
    fn  CancelPending( &mut self)
    {
        self._State = SolveState::Failed( ConstraintSolveError::Cancelled);
    }

    // Publish the staged result
    fn  Publish( &mut self) -> Result< (), Self::Error>
    {
        let     SolveState::Ready( result) = self._State else
        {
            return Err( ConstraintSolveError::SlotUnavailable);
        };
        if self.IsCancelled() { return Err( ConstraintSolveError::Cancelled); }
        if result._Converged
        {
            self._Solver.WritePositions( self._Candidate.Arr());
            self._Solver._Verified = true;
        }
        self._LastResult = Some( result);
        self._State = SolveState::Idle;
        return Ok(());
    }

    // Discard the staged result
    fn  Discard( &mut self) { self._State = SolveState::Idle; }
}

//-------------------------------------------------------------------------------------------------
