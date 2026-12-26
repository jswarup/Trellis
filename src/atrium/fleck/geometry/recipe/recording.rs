// recording.rs -----------------------------------------------------------------------------------
//! Flux persistence of validated Boolean inputs, operations and measurements.

use super::{ BooleanRecipe, BooleanStep, MAX_LOOPS, MAX_POINTS, MAX_STEPS };
use crate::fleck::extrusion::Profile;
use crate::fleck::geometry::SolidModel;
use crate::fleck::{ Circle, CsgOp, Extrusion, ExtrusionFace, ExtrusionLoop, GeometryAsset, SketchFlux };
use crate::flux::{ FluxFile, FluxReadLimits, FluxValue as V };
use crate::silo::{ Buff, IArr, Stash, USeg };
use std::path::Path;

// Only original model-space inputs cross the file boundary. The kernel regenerates the display mesh.

const SCHEMA: &str = "trellis.boolean-recipe";

type Bounds = ( [f64; 3], [f64; 3]);

//-------------------------------------------------------------------------------------------------

// Compare placement in model units. A large translation must not inflate the allowed error.
pub(super) fn  BoundsAgree( expected: Bounds, actual: Bounds) -> bool
{
    USeg::FromLen( 3).Span( |i| {
        let     i = i as usize;
        let     tolerance = 1e-8 * ( expected.1[i] - expected.0[i]).max( 1.0);
        ( expected.0[i] - actual.0[i]).abs() <= tolerance && ( expected.1[i] - actual.1[i]).abs() <= tolerance
    })
}

// Retain the distinction between a polyline and a loop made of individual sketch lines.
fn  Contour( model: &Extrusion, ring: ExtrusionLoop) -> V
{
    let     id = V::U64( ring.source.into());
    if let Some( circle) = ring.circle
    {
        return V::Record( crate::Buff![
            ( "Source", id), ( "Kind", V::String( "circle".into())),
            ( "Center", SketchFlux::Point( circle._Center)), ( "Radius", V::F64( circle._Radius)),
            ( "Samples", V::U64( ring.count.into())),
        ]);
    }
    let     points = Buff::FromDispenser( ring.count, |i| SketchFlux::Point( model.Section()[ring.first + i]));
    let mut segments = Stash::New();
    ring.edges.Traverse( |i| {
        if let ExtrusionFace::Wall { source, edge: 0 } = model.Edges()[i].wall
        {
            segments.Push( V::U64( source.into()));
        }
    });
    let     ids = if segments.Size() == ring.count { segments.IntoBuff() } else { Buff::New() };
    V::Record( crate::Buff![
        ( "Source", id), ( "Kind", V::String( "polygon".into())),
        ( "Points", V::Array( points)), ( "Segments", V::Array( ids)),
    ])
}

// A published result has a measurement for every operation, including intermediate cuts.
fn  Step( step: &BooleanStep) -> V
{
    match step
    {
        BooleanStep::Source( model) => V::Record( crate::Buff![
            ( "Operation", V::String( "extrude".into())),
            ( "Volume", V::F64( model.Volume())),
            ( "Revision", V::U64( model.Revision())),
            ( "Plane", SketchFlux::Plane( &model.Frame().into())),
            ( "Depth", V::F64( model.Depth())),
            ( "Contours", V::Array( Buff::FromDispenser( model.Loops().Size(), |i| Contour( model, model.Loops()[i])))),
        ]),
        BooleanStep::Apply { op, left, right, volume } => V::Record( crate::Buff![
            ( "Operation", V::String( op.Name().into())),
            ( "Left", V::U64( ( *left).into())), ( "Right", V::U64( ( *right).into())),
            ( "Volume", V::F64( volume.expect( "published step"))),
        ]),
    }
}

impl GeometryAsset
{
    /// Build a self-contained recording only from a successfully evaluated recipe.
    pub fn  BooleanFile( &self) -> Result< FluxFile, String>
    {
        let     steps = self.BooleanSteps();
        if steps.IsEmpty()
        {
            return Err( "This asset has no completed Boolean recipe".into());
        }
        let     ( min, max) = self.WorldBounds().ok_or( "Missing solid bounds")?;
        let     data = V::Object( crate::Buff![
            ( "Units".into(), V::String( self.ModelUnits().ok_or( "Missing solid units")?.into())),
            ( "Min".into(), SketchFlux::Vector( min)),
            ( "Max".into(), SketchFlux::Vector( max)),
            ( "Steps".into(), V::Array( Buff::FromDispenser( steps.Size(), |i| Step( &steps[i])))),
        ]);
        Ok( FluxFile::New( SCHEMA, 1, data)?)
    }
}

//-------------------------------------------------------------------------------------------------

// Narrow a field only after checking the file's integer representation.
fn  Index( value: &V) -> Result< u32, String>
{
    u32::try_from( value.UInt()?).map_err( |_| "Recipe index exceeds u32".into())
}

/// Remaining input capacity shared by every branch in one import.
struct Budget
{
    _Points:    u32,
    _Loops:     u32,
}

impl Budget
{
    // Reject oversized tables before allocating or regenerating their section points.
    fn  ReadContour( &mut self, row: &V) -> Result< Profile, String>
    {
        let     source = Index( row.Get( "Source")?)?;
        match row.Get( "Kind")?.Text()?
        {
            "circle" => {
                let     center = SketchFlux::ReadPoint( row.Get( "Center")?)?;
                let     radius = row.Get( "Radius")?.Real()?;
                let     count = Index( row.Get( "Samples")?)?;
                if !radius.is_finite() || radius <= 0.0 || count.clamp( 16, 2048) != count || count > self._Points
                {
                    return Err( "Invalid circle radius or sample count".into());
                }
                self._Points -= count;
                let     circle = Circle::New( center, radius);
                let     angle = std::f64::consts::TAU / f64::from( count);
                let mut profile = Profile::New( source, Buff::FromDispenser( count, |i| circle.Evaluate( f64::from( i) * angle)));
                profile.circle = Some( circle);
                Ok( profile)
            }
            "polygon" => {
                let     points = row.Get( "Points")?.Items()?;
                let     ids = row.Get( "Segments")?.Items()?;
                if points.Size() < 3 || points.Size() > self._Points || ( !ids.IsEmpty() && ids.Size() != points.Size())
                {
                    return Err( "Invalid polygon size or segment count".into());
                }
                self._Points -= points.Size();
                let mut vertices = Stash::WithCapacity( points.Size());
                let mut segments = Stash::WithCapacity( ids.Size());
                let mut i = 0;
                while i < points.Size()
                {
                    vertices.Push( SketchFlux::ReadPoint( &points[i])?);
                    if !ids.IsEmpty()
                    {
                        segments.Push( Index( &ids[i])?);
                    }
                    i += 1;
                }
                let mut profile = Profile::New( source, vertices.IntoBuff());
                profile.segments = segments.IntoBuff();
                Ok( profile)
            }
            _ => Err( "Unsupported Boolean contour".into()),
        }
    }

    // A line chain names each wall individually. Its contour key is the least of those IDs.
    fn  CheckSources( profiles: &Stash< Profile>) -> Result< (), String>
    {
        let mut ids = Stash::New();
        let     valid = profiles.Arr().Span( |profile| {
            if profile.segments.IsEmpty()
            {
                ids.Push( profile.source);
                return true;
            }
            let mut first = u32::MAX;
            profile.segments.Traverse( |&id| {
                first = first.min( id);
                ids.Push( id);
            });
            first == profile.source
        });
        ids.MutArr().QSort( |a, b| a < b);
        if !valid || !ids.Arr().USeg().Span( |i| i == 0 || ids[i - 1] != ids[i])
        {
            return Err( "Invalid or duplicate source entity in extrusion".into());
        }
        Ok(())
    }

    // Use the normal extrusion checks to classify nesting and validate the full workplane.
    fn  ReadSource( &mut self, row: &V, units: &str, volume: f64) -> Result< BooleanStep, String>
    {
        let     plane = SketchFlux::ReadPlane( row.Get( "Plane")?)?;
        let     frame = crate::xeom::Frame3::Restore( plane._Origin.into(), plane._U.into(), plane._V.into(),
                                                    plane._Normal.into())
            .map_err( |e| format!( "Invalid recorded workplane ({e:?})"))?;
        let     depth = row.Get( "Depth")?.Real()?;
        let     revision = row.Get( "Revision")?.UInt()?;
        let     rings = row.Get( "Contours")?.Items()?;
        if rings.IsEmpty() || rings.Size() > self._Loops
        {
            return Err( "Invalid Boolean contour count".into());
        }
        self._Loops -= rings.Size();
        let mut profiles = Stash::WithCapacity( rings.Size());
        let mut i = 0;
        while i < rings.Size()
        {
            profiles.Push( self.ReadContour( &rings[i])?);
            i += 1;
        }
        Self::CheckSources( &profiles)?;
        let     asset = Extrusion::BuildInFrame( profiles.Arr(), frame, depth, units, revision)?;
        let SolidModel::Extrusion( model) = *asset._Solid.ok_or( "Missing rebuilt extrusion")? else {
            return Err( "Expected a rebuilt extrusion".into());
        };
        if ( model.Volume() - volume).abs() > 1e-8 * volume
        {
            return Err( "Saved volume disagrees with extrusion geometry".into());
        }
        Ok( BooleanStep::Source( Box::new( model)))
    }

    // Pop exactly the two branch roots consumed by this operation. No dangling or reused inputs.
    fn  ReadStep( &mut self, row: &V, units: &str, roots: &mut Stash< ( u32, f64)>)
        -> Result< BooleanStep, String>
    {
        let     name = row.Get( "Operation")?.Text()?;
        let     volume = row.Get( "Volume")?.Real()?;
        if !volume.is_finite() || volume <= 0.0
        {
            return Err( "Invalid volume".into());
        }
        if name == "extrude"
        {
            return self.ReadSource( row, units, volume);
        }
        let     op = CsgOp::FromName( name).ok_or( "Unknown operation")?;
        let     left = Index( row.Get( "Left")?)?;
        let     right = Index( row.Get( "Right")?)?;
        let     ( b, volumeB) = roots.Pop().ok_or( "Missing right input")?;
        let     ( a, volumeA) = roots.Pop().ok_or( "Missing left input")?;
        if ( left, right) != ( a, b)
        {
            return Err( format!( "Expected inputs {a} and {b}, found {left} and {right}"));
        }
        if !BooleanRecipe::Possible( op, volumeA, volumeB, volume)
        {
            return Err( format!( "Impossible {name} volume {volume} for inputs {volumeA} and {volumeB}"));
        }
        Ok( BooleanStep::Apply { op, left, right, volume: Some( volume) })
    }
}

//-------------------------------------------------------------------------------------------------

impl BooleanRecipe
{
    /// Read a bounded Flux file. Replay still has to confirm the saved measurements.
    pub fn  Open( path: &Path) -> Result< Self, String>
    {
        let     limits = FluxReadLimits::Strict().WithMaxTotalValues( 100_000).WithMaxDepth( 12);
        Self::FromFile( &FluxFile::ReadWithLimits( path, limits)?)
    }

    /// Reconstruct a single ordered expression. Both child steps must be unconsumed branch roots.
    pub fn  FromFile( file: &FluxFile) -> Result< Self, String>
    {
        let     meta = file.Metadata();
        if meta.Get( "Schema")?.Text()? != SCHEMA || meta.Get( "SchemaVersion")?.UInt()? != 1
        {
            return Err( "Expected a trellis.boolean-recipe version 1 file".into());
        }
        let     data = file.Payload();
        let     units = data.Get( "Units")?.Text()?;
        let     min = SketchFlux::ReadVector( data.Get( "Min")?)?;
        let     max = SketchFlux::ReadVector( data.Get( "Max")?)?;
        if !USeg::FromLen( 3).Span( |i| {
            let     i = i as usize;
            min[i] < max[i] && ( max[i] - min[i]).is_finite()
        })
        {
            return Err( "Invalid recorded solid bounds".into());
        }
        let     rows = data.Get( "Steps")?.Items()?;
        if rows.Size() < 3 || rows.Size() > MAX_STEPS || rows.Size().is_multiple_of( 2)
        {
            return Err( "Invalid Boolean step count".into());
        }
        let mut budget = Budget { _Points: MAX_POINTS, _Loops: MAX_LOOPS };
        let mut steps = Stash::WithCapacity( rows.Size());
        let mut roots = Stash::WithCapacity( rows.Size());
        let mut i = 0;
        while i < rows.Size()
        {
            let     step = budget.ReadStep( &rows[i], units, &mut roots)
                .map_err( |e| format!( "Invalid Boolean step {i} ({e})"))?;
            roots.Push( ( i, step.Volume().ok_or( "Missing recorded measurement")?));
            steps.Push( step);
            i += 1;
        }
        if roots.Size() != 1
        {
            return Err( "Unconsumed Boolean branches".into());
        }
        let mut recipe = Self::Checked( steps.IntoBuff()).map_err( |e| format!( "Invalid Boolean recipe ({e:?})"))?;
        recipe._ExpectedBounds = Some( ( min, max));
        Ok( recipe)
    }
}

//-------------------------------------------------------------------------------------------------
