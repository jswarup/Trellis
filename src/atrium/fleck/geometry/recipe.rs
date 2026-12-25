// recipe.rs --------------------------------------------------------------------------------------
//! Bounded recipes for replaying Boolean edits from physical geometry.

use super::GeometryAsset;
use crate::fleck::{ CsgError, CsgOp, Extrusion };
use crate::silo::{ Arr, Buff, IArr, Stash };

// Steps are stored in evaluation order. Both inputs of an operation precede it in the same buffer.

mod recording;

const MAX_STEPS: u32 = 63;
const MAX_POINTS: u32 = 16_384;
const MAX_LOOPS: u32 = 128;

//-------------------------------------------------------------------------------------------------

/// A source owns a snapshot of an extrusion. A pending operation has no measured volume yet.
#[derive( Clone)]
pub enum BooleanStep
{
    Source( Box< Extrusion>),
    Apply { op: CsgOp, left: u32, right: u32, volume: Option< f64> },
}

impl BooleanStep
{
    pub fn  Volume( &self) -> Option< f64>
    {
        match self
        {
            Self::Source( model) => Some( model.Volume()),
            Self::Apply { volume, .. } => *volume,
        }
    }
}

/// A private candidate for a new boundary. Only a successful replay publishes the steps.
pub struct BooleanRecipe
{
    _Steps:             Buff< BooleanStep>,
    _Curved:            bool,
    _ExpectedBounds:    Option< ( [f64; 3], [f64; 3])>,
}

impl BooleanRecipe
{
    pub fn  Steps( &self) -> Arr< '_, BooleanStep> { self._Steps.Arr() }

    pub fn  Curved( &self) -> bool { self._Curved }

    pub fn  Units( &self) -> &str
    {
        let BooleanStep::Source( model) = &self._Steps[0] else { unreachable!() };
        model.Units()
    }

    // Validate each source before cloning it. Never retain a display mesh or a backend handle.
    fn  CheckSource( model: &Extrusion) -> Result< (), CsgError>
    {
        if model.IsFaceted()
        {
            return Err( CsgError::UnsupportedProfile);
        }
        if model.Section().Size() > MAX_POINTS || model.Loops().Size() > MAX_LOOPS
        {
            return Err( CsgError::WorkLimit);
        }
        Ok(())
    }

    // Accumulate work across both branches, including repeated uses of the same input.
    fn  Checked( steps: Buff< BooleanStep>) -> Result< Self, CsgError>
    {
        let mut points = 0;
        let mut loops = 0;
        let mut curved = false;
        let     fits = steps.Span( |step| {
            if let BooleanStep::Source( model) = step
            {
                points += model.Section().Size();
                loops += model.Loops().Size();
                curved |= model.Loops().Any( |ring| ring.circle.is_some());
            }
            points <= MAX_POINTS && loops <= MAX_LOOPS
        });
        if !fits
        {
            return Err( CsgError::WorkLimit);
        }
        Ok( Self { _Steps: steps, _Curved: curved, _ExpectedBounds: None })
    }

    // Copy an owned branch into its new position, rebasing references to its earlier steps.
    fn  Append( steps: &mut Stash< BooleanStep>, asset: &GeometryAsset) -> Result< u32, CsgError>
    {
        let     base = steps.Size();
        if let Some( model) = asset.Extrusion()
        {
            Self::CheckSource( model)?;
            steps.Push( BooleanStep::Source( Box::new( model.clone())));
        }
        else
        {
            let     branch = asset.BooleanSteps();
            if branch.IsEmpty()
            {
                return Err( CsgError::MissingModel);
            }
            branch.Traverse( |step| {
                let mut copy = step.clone();
                if let BooleanStep::Apply { left, right, .. } = &mut copy
                {
                    *left += base;
                    *right += base;
                }
                steps.Push( copy);
            });
        }
        Ok( steps.Size() - 1)
    }

    /// Prepare a new operation using either original extrusions or validated prior results.
    pub fn  Join( a: &GeometryAsset, b: &GeometryAsset, op: CsgOp) -> Result< Self, CsgError>
    {
        if a.ModelUnits().ok_or( CsgError::MissingModel)? != b.ModelUnits().ok_or( CsgError::MissingModel)?
        {
            return Err( CsgError::UnitMismatch);
        }
        let     size = |asset: &GeometryAsset| asset.BooleanSteps().Size().max( 1);
        let     count = size( a) + size( b) + 1;
        if count > MAX_STEPS
        {
            return Err( CsgError::WorkLimit);
        }
        let mut steps = Stash::WithCapacity( count);
        let     left = Self::Append( &mut steps, a)?;
        let     right = Self::Append( &mut steps, b)?;
        steps.Push( BooleanStep::Apply { op, left, right, volume: None });
        Self::Checked( steps.IntoBuff())
    }

    /// Replace just one source occurrence. Keep all measurements on independent branches.
    pub fn  Replace( asset: &GeometryAsset, index: u32, source: &GeometryAsset) -> Result< Self, CsgError>
    {
        let     original = asset.BooleanSteps();
        let Some( BooleanStep::Source( old)) = original.Get( index) else {
            return Err( CsgError::InvalidSourceStep( index));
        };
        let     model = source.Extrusion().ok_or( CsgError::MissingModel)?;
        if model.Units() != old.Units()
        {
            return Err( CsgError::UnitMismatch);
        }
        Self::CheckSource( model)?;
        let mut changed = [false; MAX_STEPS as usize];
        changed[index as usize] = true;
        let     steps = Buff::FromDispenser( original.Size(), |i| {
            if i == index
            {
                return BooleanStep::Source( Box::new( model.clone()));
            }
            let mut step = original[i].clone();
            if let BooleanStep::Apply { left, right, volume, .. } = &mut step
                && ( changed[*left as usize] || changed[*right as usize])
            {
                changed[i as usize] = true;
                *volume = None;
            }
            step
        });
        Self::Checked( steps)
    }

    // Even an edited step must respect the possible range of its two measured inputs.
    fn  Possible( op: CsgOp, a: f64, b: f64, value: f64) -> bool
    {
        const TOLERANCE: f64 = 1e-8;
        let     ( low, high) = match op
        {
            CsgOp::Union => ( a.max( b) * ( 1.0 - TOLERANCE), a + b),
            // Scale the tolerance before subtraction when the two volumes are nearly equal.
            CsgOp::Difference => ( a * ( 1.0 - TOLERANCE) - b, a),
            CsgOp::Intersection => ( 0.0, a.min( b)),
        };
        value >= low && value <= high * ( 1.0 + TOLERANCE)
    }

    /// Match replay measurements to the snapshot and the validated boundary before publication.
    pub fn  Finish( mut self, asset: Option< GeometryAsset>, volumes: Arr< '_, f64>)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        let     last = self._Steps.Size() - 1;
        if volumes.Size() != self._Steps.Size()
        {
            return Err( CsgError::InvalidMesh( "Missing or extra recipe measurements".into()));
        }
        if let Some( bounds) = self._ExpectedBounds
        {
            let     actual = asset.as_ref().and_then( GeometryAsset::WorldBounds);
            if !actual.is_some_and( |pair| recording::BoundsAgree( bounds, pair))
            {
                return Err( CsgError::ReplayMismatch( last));
            }
        }
        let     agrees = match &asset
        {
            Some( solid) => solid.ModelUnits() == Some( self.Units()) && solid.ModelVolume() == Some( volumes[last]),
            None => volumes[last] == 0.0,
        };
        if !agrees
        {
            return Err( CsgError::InvalidMesh( "Recipe and boundary measurements disagree".into()));
        }
        let mut i = 0;
        while i < volumes.Size()
        {
            let     measured = volumes[i];
            let     step = &mut self._Steps[i];
            if !measured.is_finite() || ( measured <= 0.0 && ( i != last || asset.is_some()))
                || step.Volume().is_some_and( |v| ( measured - v).abs() > 1e-8 * v)
            {
                return Err( CsgError::ReplayMismatch( i));
            }
            if let BooleanStep::Apply { op, left, right, volume } = step
            {
                if !Self::Possible( *op, volumes[*left], volumes[*right], measured)
                {
                    return Err( CsgError::ReplayMismatch( i));
                }
                *volume = Some( measured);
            }
            i += 1;
        }
        asset.map( |solid| solid.WithBooleanSteps( self._Steps)).transpose()
    }
}

//-------------------------------------------------------------------------------------------------
