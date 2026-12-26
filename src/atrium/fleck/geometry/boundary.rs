// boundary.rs ------------------------------------------------------------------------------------
//! Check a solid kernel's tessellation before publishing its measurement and display asset.

use super::{ BooleanStep, GeometryAsset, SolidModel };
use crate::fleck::{ CsgError, SketchExtrude };
use crate::silo::{ Arr, Buff, USeg };
use crate::xeom::{ ICrossProduct, IInnerProductSpace, Point3 };

// Keep the kernel's volume separate from the approximation displayed by the viewer.

//-------------------------------------------------------------------------------------------------

/// Role of a solid face across a Boolean or feature modeling step.
#[derive( Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceHistoryStatus
{
    Preserved,
    Modified,
    Generated,
    Deleted,
}

/// Lineage entry mapping an output face ID back to its parent face IDs.
#[derive( Clone, Debug, PartialEq, Eq)]
pub struct FaceHistoryEntry
{
    pub face_id:    u32,
    pub status:     FaceHistoryStatus,
    pub parents:    Buff< u32>,
}

/// A measured boundary owns world vertices and optional face lineage, with no foreign kernel handles.
#[derive( Clone)]
pub(super) struct Boundary
{
    _Units:         String,
    _Volume:        f64,
    _Points:        Buff< [f64; 3]>,
    _History:       Buff< FaceHistoryEntry>,
    _TriangleFaces: Buff< u32>,
    _Steps:         Buff< BooleanStep>,
}

impl Boundary
{
    pub(super) fn  Volume( &self) -> f64 { self._Volume }

    pub(super) fn  Units( &self) -> &str { &self._Units }

    pub(super) fn  History( &self) -> Arr< '_, FaceHistoryEntry> { self._History.Arr() }

    pub(super) fn  TriangleFace( &self, triangle: u32) -> Option< u32>
    {
        self._TriangleFaces.Arr().Get( triangle).copied()
    }

    pub(super) fn  Vertex( &self, i: u32) -> Option< Point3>
    {
        self._Points.Arr().Get( i).copied().map( Into::into)
    }
}

//-------------------------------------------------------------------------------------------------

// The next directed edge of the same triangle.
fn  Next( edge: u32) -> u32
{
    edge / 3 * 3 + ( edge + 1) % 3
}

// Match opposite directed edges and require a single connected fan around each vertex.
fn  ClosedEdges( faces: Arr< '_, [u32; 3]>, points: u32) -> Result< Buff< [u32; 2]>, CsgError>
{
    let     count = faces.Size() * 3;
    let     start = |i: u32| faces[i / 3][( i % 3) as usize];
    let mut order = Buff::FromDispenser( count, |i| {
        let     a = start( i);
        let     b = start( Next( i));
        ( [a.min( b), a.max( b)], i)
    });
    order.MutArr().QSort( |a, b| a.0 < b.0);
    let mut around = Buff::FromDispenser( count, |_| u32::MAX);
    let     paired = USeg::FromLen( count / 2).Span( |i| {
        let     ( key, a) = order[2 * i];
        let     ( other, b) = order[2 * i + 1];
        if key != other || start( a) == start( b) || ( i > 0 && order[2 * i - 1].0 == key)
        {
            return false;
        }
        around[a] = Next( b);
        around[b] = Next( a);
        true
    });
    if !paired || !count.is_multiple_of( 2)
    {
        return Err( CsgError::InvalidMesh( "Expected two opposite triangles at every edge".into()));
    }
    let mut seen = Buff::FromDispenser( points, |_| false);
    let     connected = USeg::FromLen( count).Span( |first| {
        if around[first] == u32::MAX
        {
            return true;
        }
        let     point = start( first);
        if seen[point]
        {
            return false;
        }
        seen[point] = true;
        let mut edge = first;
        loop
        {
            edge = std::mem::replace( &mut around[edge], u32::MAX);
            if edge == first
            {
                return true;
            }
        }
    });
    if !connected || !seen.Span( |&used| used)
    {
        return Err( CsgError::NonManifoldContact);
    }
    Ok( Buff::FromDispenser( count / 2, |i| order[2 * i].0))
}

//-------------------------------------------------------------------------------------------------

impl GeometryAsset
{
    /// Publish a trusted kernel's analytic bounds and volume only after checking the returned mesh.
    /// This checks consistency of the tessellation. The kernel must validate the source solid itself.
    pub fn  FromKernelBoundary( units: &str, volume: f64, bounds: ( [f64; 3], [f64; 3]),
                                vertices: Buff< [f64; 3]>, faces: Buff< [u32; 3]>, curved: bool)
        -> Result< Self, CsgError>
    {
        let     active = std::sync::atomic::AtomicBool::new( false);
        Self::FromKernelBoundaryChecked( units, volume, bounds, vertices, faces, curved, &active)
    }

    /// Cancellable variant of `FromKernelBoundary` for background solid-kernel imports.
    pub fn  FromKernelBoundaryChecked( units: &str, volume: f64, bounds: ( [f64; 3], [f64; 3]),
                                       vertices: Buff< [f64; 3]>, faces: Buff< [u32; 3]>, curved: bool,
                                       cancelled: &std::sync::atomic::AtomicBool)
        -> Result< Self, CsgError>
    {
        if cancelled.load( std::sync::atomic::Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        if faces.Size() > 200_000 || vertices.Size() > 600_000
        {
            return Err( CsgError::WorkLimit);
        }
        if vertices.IsEmpty() || faces.IsEmpty() || !volume.is_finite() || volume <= 0.0
            || !vertices.Span( |v| v.iter().all( |x| x.is_finite()))
        {
            return Err( CsgError::InvalidMesh( "Missing or non-finite solid data".into()));
        }
        let     measured = SketchExtrude::ComputeBoundsF64( vertices.Arr());
        let     extent = |i: usize| bounds.1[i] - bounds.0[i];
        let     size = extent( 0).max( extent( 1)).max( extent( 2));
        let     deviation = if curved { size * 0.0002 } else { 1e-8 };
        if !USeg::FromLen( 3).Span( |i| {
            let     i = i as usize;
            extent( i).is_finite() && extent( i) > 0.0
                && ( measured.0[i] - bounds.0[i]).abs() <= deviation
                && ( measured.1[i] - bounds.1[i]).abs() <= deviation
        })
        {
            return Err( CsgError::InvalidMesh( "Tessellation disagrees with the solid bounds".into()));
        }

        let     origin = Point3::from( vertices[0]);
        let mut sixVolume = 0.0;
        if !faces.Span( |tri| {
            if tri.iter().any( |&i| i >= vertices.Size())
            {
                return false;
            }
            let     [a, b, c] = tri.map( |i| Point3::from( vertices[i]));
            let     normal = ( b - a).Cross( &( c - a));
            sixVolume += ( a - origin).Dot( &normal);
            normal.Dot( &normal) > 0.0
        })
        {
            return Err( CsgError::InvalidMesh( "Degenerate or invalid triangle".into()));
        }
        let     tolerance = if curved { 0.005 } else { 1e-8 };
        if !sixVolume.is_finite() || ( sixVolume / 6.0 - volume).abs() > volume * tolerance
        {
            return Err( CsgError::InvalidMesh( "Signed triangle volume disagrees with the solid".into()));
        }
        let     edges = ClosedEdges( faces.Arr(), vertices.Size())?;
        let     colors = Buff::FromDispenser( vertices.Size(), |_| [0.76, 0.81, 0.89, 1.0]);
        let mut asset = Self::FromMeshF64( vertices.Arr(), colors.Arr(), faces, edges, Buff::New(), bounds)
            .map_err( CsgError::InvalidMesh)?;
        let     model = Boundary {
            _Units:         units.into(),
            _Volume:        volume,
            _Points:        vertices,
            _History:       Buff::New(),
            _TriangleFaces: Buff::New(),
            _Steps:         Buff::New(),
        };
        asset._Solid = Some( Box::new( SolidModel::Boundary( model)));
        Ok( asset)
    }

    /// Borrow the recorded steps in execution order. An ordinary display mesh has no recipe.
    pub fn  BooleanSteps( &self) -> Arr< '_, BooleanStep>
    {
        match self._Solid.as_deref()
        {
            Some( SolidModel::Boundary( boundary)) => boundary._Steps.Arr(),
            _ => Arr::Empty(),
        }
    }

    // Only a completed recipe may publish the source snapshots with a validated boundary.
    pub(super) fn  WithBooleanSteps( mut self, steps: Buff< BooleanStep>) -> Result< Self, CsgError>
    {
        let Some( SolidModel::Boundary( boundary)) = self._Solid.as_deref_mut() else {
            return Err( CsgError::MissingModel);
        };
        boundary._Steps = steps;
        Ok( self)
    }

    /// Attach validated face lineage entries onto a boundary solid asset.
    /// Rejects duplicate face IDs and `Preserved`/`Modified` entries missing parent IDs.
    pub fn  WithFaceHistory( mut self, history: Buff< FaceHistoryEntry>) -> Result< Self, CsgError>
    {
        let     Some( SolidModel::Boundary( boundary)) = self._Solid.as_deref_mut() else {
            return Err( CsgError::MissingModel);
        };
        let mut seen = std::collections::BTreeSet::new();
        let     valid = history.Span( |entry| {
            if !seen.insert( entry.face_id)
            {
                return false;
            }
            if matches!( entry.status, FaceHistoryStatus::Preserved | FaceHistoryStatus::Modified)
                && entry.parents.IsEmpty()
            {
                return false;
            }
            true
        });
        if !valid
        {
            return Err( CsgError::InvalidMesh( "Invalid or duplicate face history entry".into()));
        }
        boundary._History = history;
        Ok( self)
    }

    /// Borrow any recorded face lineage entries for a boundary solid.
    pub fn  FaceHistory( &self) -> Arr< '_, FaceHistoryEntry>
    {
        match self._Solid.as_deref()
        {
            Some( SolidModel::Boundary( boundary)) => boundary.History(),
            _ => Arr::Empty(),
        }
    }

    /// Map each display triangle to a persistent boundary face ID.
    /// Rejects length mismatches and (when face history is attached) unknown face IDs.
    pub fn  WithTriangleFaces( mut self, faceIds: Buff< u32>) -> Result< Self, CsgError>
    {
        let     expected = self.Triangles().Size();
        let Some( SolidModel::Boundary( boundary)) = self._Solid.as_deref_mut() else {
            return Err( CsgError::MissingModel);
        };
        if faceIds.Size() != expected
        {
            return Err( CsgError::InvalidMesh( "Triangle face ID count disagrees with mesh".into()));
        }
        if !boundary._History.IsEmpty()
        {
            let mut known = Buff::FromDispenser( boundary._History.Size(), |i| boundary._History[i].face_id);
            known.MutArr().QSort( |a, b| a < b);
            let     allKnown = faceIds.Span( |id| known.USeg().BinarySearch( |i| known[i].cmp( id)).is_ok());
            if !allKnown
            {
                return Err( CsgError::InvalidMesh( "Triangle references unknown boundary face ID".into()));
            }
        }
        boundary._TriangleFaces = faceIds;
        Ok( self)
    }

    /// Look up the boundary face ID owning the given display triangle.
    pub fn  BoundaryFaceForTriangle( &self, triangle: u32) -> Option< u32>
    {
        match self._Solid.as_deref()
        {
            Some( SolidModel::Boundary( boundary)) => boundary.TriangleFace( triangle),
            _ => None,
        }
    }

    /// Find the lineage entry for a boundary face ID, if recorded.
    pub fn  FaceHistoryFor( &self, faceId: u32) -> Option< &FaceHistoryEntry>
    {
        let     history = self.FaceHistory();
        let mut found = None;
        history.USeg().Span( |i| {
            if history[i].face_id == faceId
            {
                found = Some( i);
                return false;
            }
            true
        });
        match self._Solid.as_deref()
        {
            Some( SolidModel::Boundary( boundary)) => boundary._History.Arr().Get( found?),
            _ => None,
        }
    }

    /// Resolve a previously selected boundary face ID across a rebuild using `FaceHistory`.
    /// Prefers a `Preserved` descendant over a `Modified` descendant; returns `None` if deleted.
    pub fn  ResolveFaceAfterRebuild( &self, previousFaceId: u32) -> Option< u32>
    {
        let     history = self.FaceHistory();
        let mut modified = None;
        let mut preserved = None;
        history.USeg().Span( |i| {
            let     entry = &history[i];
            let     matchesParent = !entry.parents.Span( |&p| p != previousFaceId);
            if matchesParent
            {
                match entry.status
                {
                    FaceHistoryStatus::Preserved => {
                        preserved = Some( entry.face_id);
                        return false;
                    }
                    FaceHistoryStatus::Modified if modified.is_none() => {
                        modified = Some( entry.face_id);
                    }
                    _ => {}
                }
            }
            true
        });
        preserved.or( modified)
    }
}

//-------------------------------------------------------------------------------------------------
