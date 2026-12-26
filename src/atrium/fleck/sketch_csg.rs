// sketch_csg.rs ----------------------------------------------------------------------------------
//! Experimental regularized Boolean operations on orthogonal solids in a shared physical frame.

use crate::fleck::{ Extrusion, GeometryAsset, SketchExtrude, SketchPoint };
use crate::silo::{ Arr, Buff, IArr, Stash, USeg };
use crate::xeom::{ Frame3, Point3, Tolerance };

// Each operand supplies its separating planes. Every open cell between planes is entirely inside
// or entirely outside. Only boundaries across which material changes become display triangles.

const AXES: USeg = USeg::FromLen( 3);
const MAX_PLANES_PER_AXIS: u32 = 4096;
const MAX_CELLS: u32 = 65_536;
const MAX_SECTION_TESTS: u64 = 16_777_216;

//-------------------------------------------------------------------------------------------------

/// Which material to retain from the two operands.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum CsgOp
{
    Union,
    Difference,
    Intersection,
}

impl CsgOp
{
    // Stable operation names shared by Flux recordings and Python calls.
    pub fn  Name( self) -> &'static str
    {
        match self
        {
            Self::Union => "union",
            Self::Intersection => "intersection",
            Self::Difference => "difference",
        }
    }

    // Decode only the supported operations.
    pub fn  FromName( name: &str) -> Option< Self>
    {
        match name
        {
            "union" => Some( Self::Union),
            "intersection" => Some( Self::Intersection),
            "difference" => Some( Self::Difference),
            _ => None,
        }
    }
}

/// Failures are separate from a valid operation yielding no material.
#[derive( Clone, Debug, PartialEq, Eq)]
pub enum CsgError
{
    MissingModel,
    UnitMismatch,
    UnsupportedProfile,
    IncompatibleAxes,
    UnresolvedPlanes,
    WorkLimit,
    NonManifoldContact,
    InvalidMesh( String),
    KernelUnavailable( String),
    KernelFailure( String),
    InvalidSourceStep( u32),
    ReplayMismatch( u32),
    Cancelled,
}

/// A reusable solid in the first operand's frame, with lengths in the original sketch units.
#[derive( Clone)]
pub struct CsgSolid
{
    _Frame:     Frame3,
    _Units:     String,
    _Cuts:      [Buff< f64>; 3],
    _Size:      [u32; 3],
    _Inside:    Buff< bool>,
    _Volume:    f64,
    _Vertices:  Buff< [f64; 3]>,
}

impl CsgSolid
{
    pub fn  Frame( &self) -> Frame3 { self._Frame }

    pub fn  Units( &self) -> &str { &self._Units }

    pub fn  Volume( &self) -> f64 { self._Volume }

    pub fn  Vertices( &self) -> Arr< '_, [f64; 3]> { self._Vertices.Arr() }

    // Beyond the outer planes, including a wrapped negative index, lies empty space.
    fn  Filled( &self, p: [u32; 3]) -> bool
    {
        AXES.Span( |i| p[i as usize] < self._Size[i as usize]) && self._Inside[Index( p, self._Size)]
    }
}

//-------------------------------------------------------------------------------------------------

/// Read a solid's local partition and classify points strictly between its boundary planes.
trait IOrthogonal
{
    fn  Placement( &self) -> Frame3;

    fn  LengthUnit( &self) -> &str;

    fn  Planes( &self, emit: &mut dyn FnMut( usize, f64)) -> Result< (), CsgError>;

    fn  Contains( &self, p: [f64; 3]) -> bool;

    fn  SectionCost( &self) -> u32 { 0 }
}

impl IOrthogonal for Extrusion
{
    fn  Placement( &self) -> Frame3 { self.Frame() }

    fn  LengthUnit( &self) -> &str { self.Units() }

    fn  SectionCost( &self) -> u32 { self.Section().Size() }

    // Require exact horizontal or vertical profile edges, including every inner loop.
    fn  Planes( &self, emit: &mut dyn FnMut( usize, f64)) -> Result< (), CsgError>
    {
        if self.IsFaceted() || !self.Loops().Span( |ring| {
            let     pts = self.Section().Slice( ring.first, ring.count);
            ring.circle.is_none() && pts.USeg().Span( |i| {
                let     a = pts[i];
                let     b = pts[( i + 1) % ring.count];
                if a._X == b._X
                {
                    emit( 0, a._X);
                }
                else if a._Y == b._Y
                {
                    emit( 1, a._Y);
                }
                else
                {
                    return false;
                }
                true
            })
        })
        {
            return Err( CsgError::UnsupportedProfile);
        }
        emit( 2, 0.0);
        emit( 2, self.Depth());
        Ok(())
    }

    // Even-odd containment handles separate outlines, holes and islands.
    fn  Contains( &self, [x, y, z]: [f64; 3]) -> bool
    {
        if z <= self.Depth().min( 0.0) || z >= self.Depth().max( 0.0)
        {
            return false;
        }
        let mut material = false;
        self.Loops().Traverse( |ring| {
            let     pts = self.Section().Slice( ring.first, ring.count);
            material ^= super::extrusion::Inside( pts, SketchPoint::New( x, y));
        });
        material
    }
}

impl IOrthogonal for CsgSolid
{
    fn  Placement( &self) -> Frame3 { self.Frame() }

    fn  LengthUnit( &self) -> &str { self.Units() }

    // Reuse physical planes for later operations, independent of display normalization.
    fn  Planes( &self, emit: &mut dyn FnMut( usize, f64)) -> Result< (), CsgError>
    {
        AXES.Traverse( |i| self._Cuts[i as usize].Traverse( |&v| emit( i as usize, v)));
        Ok(())
    }

    // Each interior point has one enclosing interval per axis.
    fn  Contains( &self, p: [f64; 3]) -> bool
    {
        let     cell = std::array::from_fn( |i| {
            let     cuts = &self._Cuts[i];
            let     at = cuts.USeg().BinarySearch( |j| cuts[j].total_cmp( &p[i])).unwrap_or_else( |j| j);
            at.wrapping_sub( 1)
        });
        self.Filled( cell)
    }
}

//-------------------------------------------------------------------------------------------------

/// A signed permutation and translation from the second operand to the first.
struct Placement
{
    _Origin:    [f64; 3],
    _Axes:      [usize; 3],
    _Signs:     [f64; 3],
}

impl Placement
{
    // Reject any tilt that would cut across a cell instead of lying on its boundary.
    fn  New( target: Frame3, source: Frame3) -> Result< Self, CsgError>
    {
        let mut map = Self { _Origin: target.ToLocal( source.Origin()).into(), _Axes: [0; 3], _Signs: [1.0; 3] };
        let     basis = [source.X(), source.Y(), source.Z()];
        let     aligned = AXES.Span( |i| {
            let     i = i as usize;
            let     v = target.ToLocalVector( basis[i]);
            let     components = [v.X(), v.Y(), v.Z()];
            let     axis = if v.X().abs() > 0.5 { 0 } else if v.Y().abs() > 0.5 { 1 } else { 2 };
            map._Axes[i] = axis;
            map._Signs[i] = components[axis].signum();
            AXES.Span( |j| {
                let     j = j as usize;
                let     expected = if j == axis { map._Signs[i] } else { 0.0 };
                ( components[j] - expected).abs() <= 64.0 * f64::EPSILON
            })
        });
        if !aligned
        {
            return Err( CsgError::IncompatibleAxes);
        }
        Ok( map)
    }

    // Express a cell centre in the second operand's local coordinates.
    fn  Local( &self, point: [f64; 3]) -> [f64; 3]
    {
        std::array::from_fn( |i| {
            let     j = self._Axes[i];
            self._Signs[i] * ( point[j] - self._Origin[j])
        })
    }
}

// Sort and deduplicate coincident planes. Refuse ambiguous slivers instead of deleting them.
fn  SortedCuts( mut values: Stash< f64>) -> Result< Buff< f64>, CsgError>
{
    if values.Size() > MAX_PLANES_PER_AXIS
    {
        return Err( CsgError::WorkLimit);
    }
    values.MutArr().QSort( |a, b| a < b);
    let mut cuts = Stash::New();
    if !values.Arr().Span( |&value| {
        if !value.is_finite()
        {
            return false;
        }
        if let Some( last) = cuts.Top()
        {
            if value == last
            {
                return true;
            }
            let     width: f64 = value - last;
            if !width.is_finite() || width <= Tolerance::SKETCH.Linear()
                || !( last < last + width * 0.5 && last + width * 0.5 < value)
            {
                return false;
            }
        }
        cuts.Push( value);
        true
    }) || cuts.Size() < 2
    {
        return Err( CsgError::UnresolvedPlanes);
    }
    Ok( cuts.IntoBuff())
}

// Both cell and vertex arrays use X as the fastest varying coordinate.
fn  Index( [x, y, z]: [u32; 3], size: [u32; 3]) -> u32
{
    x + size[0] * ( y + size[1] * z)
}

// Invert the flat index without depending on traversal order.
fn  Coordinates( i: u32, size: [u32; 3]) -> [u32; 3]
{
    [i % size[0], i / size[0] % size[1], i / size[0] / size[1]]
}

// Only models with authoritative physical placement can be operands.
fn  Operand( asset: &GeometryAsset) -> Result< &dyn IOrthogonal, CsgError>
{
    if let Some( extrusion) = asset.Extrusion()
    {
        return Ok( extrusion);
    }
    asset.Csg().map( |model| model as &dyn IOrthogonal).ok_or( CsgError::MissingModel)
}

/// Boolean backends must use model coordinates, validate their output and preserve valid emptiness.
pub trait IBooleanKernel
{
    fn  Evaluate( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp)
        -> Result< Option< GeometryAsset>, CsgError>;

    /// Cancellable evaluation; checks the flag before starting work.
    fn  EvaluateChecked( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp,
                         cancelled: &std::sync::atomic::AtomicBool)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        if cancelled.load( std::sync::atomic::Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        self.Evaluate( a, b, op)
    }
}

/// Experimental orthogonal Boolean operations. Empty intersections have no display asset.
pub struct SketchCsg;

impl IBooleanKernel for SketchCsg
{
    // Use the native partition without loading any external kernel.
    fn  Evaluate( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        Self::Evaluate( a, b, op)
    }

    // Check cooperative cancellation before and during cell classification.
    fn  EvaluateChecked( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp,
                         cancelled: &std::sync::atomic::AtomicBool)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        Self::EvaluateChecked( a, b, op, cancelled)
    }
}

impl SketchCsg
{
    // Preserve the original nonempty-asset API for the example viewer.
    pub fn  Apply( a: &GeometryAsset, b: &GeometryAsset, op: CsgOp) -> Result< GeometryAsset, String>
    {
        Self::Evaluate( a, b, op).map_err( |e| format!( "Experimental Boolean failed ({e:?})"))?
            .ok_or_else( || "CSG operation yielded empty volume.".into())
    }

    /// Return Ok(None) for a valid empty result. Never classify normalized display vertices.
    pub fn  Evaluate( a: &GeometryAsset, b: &GeometryAsset, op: CsgOp) -> Result< Option< GeometryAsset>, CsgError>
    {
        let     active = std::sync::atomic::AtomicBool::new( false);
        Self::EvaluateChecked( a, b, op, &active)
    }

    /// Cancellable variant of `Evaluate`. Stops promptly before classification or meshing.
    pub fn  EvaluateChecked( a: &GeometryAsset, b: &GeometryAsset, op: CsgOp,
                             cancelled: &std::sync::atomic::AtomicBool)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        use std::sync::atomic::Ordering;
        if cancelled.load( Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        let     a = Operand( a)?;
        let     b = Operand( b)?;
        if a.LengthUnit() != b.LengthUnit()
        {
            return Err( CsgError::UnitMismatch);
        }
        let     map = Placement::New( a.Placement(), b.Placement())?;
        let mut values: [Stash< f64>; 3] = std::array::from_fn( |_| Stash::New());
        a.Planes( &mut |axis, value| values[axis].Push( value))?;
        let mut resolved = true;
        b.Planes( &mut |i, value| {
            let     axis = map._Axes[i];
            let     projected = map._Origin[axis] + map._Signs[i] * value;
            let     recovered = map._Signs[i] * ( projected - map._Origin[axis]);
            resolved &= ( recovered - value).abs() <= Tolerance::SKETCH.Linear() * 0.25;
            values[axis].Push( projected);
        })?;
        if !resolved
        {
            return Err( CsgError::UnresolvedPlanes);
        }
        let     [x, y, z] = values;
        let     cuts = [SortedCuts( x)?, SortedCuts( y)?, SortedCuts( z)?];
        let     size = std::array::from_fn( |i| cuts[i].Size() - 1);
        let     count = size[0].checked_mul( size[1]).and_then( |n| n.checked_mul( size[2]))
            .filter( |&n| n <= MAX_CELLS).ok_or( CsgError::WorkLimit)?;
        if u64::from( count) * ( u64::from( a.SectionCost()) + u64::from( b.SectionCost())) > MAX_SECTION_TESTS
        {
            return Err( CsgError::WorkLimit);
        }

        let mut volume = 0.0;
        let mut aborted = false;
        let     inside = Buff::FromDispenser( count, |index| {
            if aborted || ( index & 255 == 0 && cancelled.load( Ordering::Acquire))
            {
                aborted = true;
                return false;
            }
            let     cell = Coordinates( index, size);
            let     lo: [f64; 3] = std::array::from_fn( |i| cuts[i][cell[i]]);
            let     span: [f64; 3] = std::array::from_fn( |i| cuts[i][cell[i] + 1] - lo[i]);
            let     p = std::array::from_fn( |i| lo[i] + span[i] * 0.5);
            let     first = a.Contains( p);
            let     second = b.Contains( map.Local( p));
            let     keep = match op
            {
                CsgOp::Union => first || second,
                CsgOp::Difference => first && !second,
                CsgOp::Intersection => first && second,
            };
            if keep
            {
                volume += span[0] * span[1] * span[2];
            }
            keep
        });
        if aborted || cancelled.load( Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        if volume == 0.0
        {
            return Ok( None);
        }
        if !volume.is_finite()
        {
            return Err( CsgError::UnresolvedPlanes);
        }
        let     model = CsgSolid {
            _Frame: a.Placement(), _Units: a.LengthUnit().into(), _Cuts: cuts, _Size: size,
            _Inside: inside, _Volume: volume, _Vertices: Buff::New(),
        };
        model.Mesh().map( Some)
    }
}

//-------------------------------------------------------------------------------------------------

impl CsgSolid
{
    // The eight cells meeting at a vertex. Bit zero is the cell extending in all positive directions.
    // Octant numbers use one bit per axis to select the neighbour on its negative side.
    fn  Neighbours( &self, p: [u32; 3]) -> u8
    {
        let mut mask = 0;
        USeg::FromLen( 8).Traverse( |octant| {
            let     cell = std::array::from_fn( |i| p[i].wrapping_sub( ( octant >> i) & 1));
            if self.Filled( cell)
            {
                mask |= 1 << octant;
            }
        });
        mask
    }

    // Share a single vertex at each boundary grid point. Adjacent quads then agree on every split.
    fn  Mesh( mut self) -> Result< GeometryAsset, CsgError>
    {
        let     size = self._Size.map( |n| n + 1);
        let     stride = [1, size[0], size[0] * size[1]];
        let mut vertices = Stash::New();
        let mut resolved = true;
        let     nodes = Buff::FromDispenser( size[0] * size[1] * size[2], |i| {
            let     p = Coordinates( i, size);
            let     mask = self.Neighbours( p);
            if mask == 0 || mask == u8::MAX
            {
                return ( mask, u32::MAX);
            }
            let     point = Point3::New( self._Cuts[0][p[0]], self._Cuts[1][p[1]], self._Cuts[2][p[2]]);
            let     id = vertices.Size();
            let     world = self._Frame.ToWorld( point);
            // A large translation can erase a small feature even in double precision.
            resolved &= self._Frame.ToLocal( world).Distance( point) <= Tolerance::SKETCH.Linear() * 0.25;
            vertices.Push( <[f64; 3]>::from( world));
            ( mask, id)
        });
        if !resolved
        {
            return Err( CsgError::UnresolvedPlanes);
        }
        let mut edges = Stash::New();
        let mut faces = Stash::New();
        let     valid = nodes.USeg().Span( |i| {
            let     ( mask, a) = nodes[i];
            if a == u32::MAX
            {
                return true;
            }
            // Two opposite octants of material or void touch at a single point.
            let     pair = if mask.count_ones() == 6 { !mask } else { mask };
            if matches!( pair, 0x81 | 0x42 | 0x24 | 0x18)
            {
                return false;
            }
            let     filled = |octant: usize| mask & ( 1 << octant) != 0;
            AXES.Span( |axis| {
                let     u = axis as usize;
                let     v = ( u + 1) % 3;
                let     w = ( u + 2) % 3;
                // Around the positive U edge, alternating material gives four incident faces.
                // One or three occupied cells give a visible crease. Two adjacent cells are flat.
                let     opposite = filled( ( 1 << v) | ( 1 << w));
                let     side = filled( 1 << v);
                let     other = filled( 1 << w);
                if filled( 0) == opposite && side == other && side != opposite
                {
                    return false;
                }
                if filled( 0) ^ opposite ^ side ^ other
                {
                    edges.Push( [a, nodes[i + stride[u]].1]);
                }
                // A cyclic V,W face points along +U. Reverse it if material is on the positive side.
                if filled( 0) != filled( 1 << u)
                {
                    let mut b = nodes[i + stride[v]].1;
                    let     c = nodes[i + stride[v] + stride[w]].1;
                    let mut d = nodes[i + stride[w]].1;
                    if filled( 0)
                    {
                        std::mem::swap( &mut b, &mut d);
                    }
                    faces.Push( [a, b, c]);
                    faces.Push( [a, c, d]);
                }
                true
            })
        });
        if !valid
        {
            return Err( CsgError::NonManifoldContact);
        }
        self._Vertices = vertices.IntoBuff();
        let     bounds = SketchExtrude::ComputeBoundsF64( self.Vertices());
        let     colors = Buff::FromDispenser( self._Vertices.Size(), |_| [0.76, 0.81, 0.89, 1.0]);
        let     asset = GeometryAsset::FromMeshF64( self.Vertices(), colors.Arr(), faces.IntoBuff(),
                                                    edges.IntoBuff(), Buff::New(), bounds)
            .map_err( CsgError::InvalidMesh)?;
        Ok( asset.WithCsg( self))
    }
}

//-------------------------------------------------------------------------------------------------
