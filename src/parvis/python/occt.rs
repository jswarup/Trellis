// occt.rs ----------------------------------------------------------------------------------------
//! Optional Open CASCADE backend. Loading the Python module is an explicit caller decision.

use crate::fleck::geometry::{ BooleanRecipe, BooleanStep };
use crate::fleck::{ CsgError, CsgOp, Extrusion, ExtrusionLoop, GeometryAsset, IBooleanKernel };
use crate::silo::{ Buff, Stash };
use crate::xeom::Point3;
use pyo3::prelude::*;
use pyo3::ffi::c_str;
use pyo3::types::PyList;
use std::sync::atomic::{ AtomicBool, Ordering };

// Keep foreign shapes inside the call. The result owns all coordinates, indices and measurements.

//-------------------------------------------------------------------------------------------------

/// Holds the callable for one Python interpreter. No CAD objects are cached between evaluations.
pub struct OcctKernel
{
    _Evaluate: Py< PyAny>,
}

impl OcctKernel
{
    // Compile the bundled adapter once. Import errors must never switch the selected solver.
    pub fn  New( py: Python< '_>) -> Result< Self, CsgError>
    {
        let     script = c_str!( include_str!( "occt.py"));
        let     module = PyModule::from_code( py, script, c"occt.py", c"_trellis_occt")
            .and_then( |module| module.getattr( "evaluate"))
            .map_err( |error| CsgError::KernelUnavailable( error.to_string()))?;
        Ok( Self { _Evaluate: module.unbind() })
    }
}

// Pass only numeric values into the adapter. A circular wall retains its centre and radius.
fn  Ring< 'py>( py: Python< 'py>, model: &Extrusion, ring: ExtrusionLoop)
    -> PyResult< ( f64, Bound< 'py, PyList>)>
{
    let     points = PyList::empty( py);
    if let Some( circle) = ring.circle
    {
        let     centre = Point3::New( circle._Center._X, circle._Center._Y, 0.0);
        points.append( <[f64; 3]>::from( model.Frame().ToWorld( centre)))?;
        return Ok( ( circle._Radius, points));
    }
    let mut i = 0;
    while i < ring.count
    {
        points.append( <[f64; 3]>::from( model.Vertex( ring.first + i).unwrap()))?;
        i += 1;
    }
    Ok( ( 0.0, points))
}

// Group each material contour with just its own cuts, preserving islands as separate bodies.
fn  Operand< 'py>( py: Python< 'py>, model: &Extrusion)
    -> PyResult< ( [f64; 3], Bound< 'py, PyList>, f64)>
{
    let     direction = model.Frame().Z() * model.Depth();
    let     groups = PyList::empty( py);
    let     rings = model.Loops();
    let     holes = Buff::FromDispenser( rings.Size(), |_| PyList::empty( py));
    let mut i = 0;
    while i < rings.Size()
    {
        let     ring = rings[i];
        if ring.hole
        {
            holes[ring.shell].append( Ring( py, model, ring)?)?;
        }
        else
        {
            groups.append( ( Ring( py, model, ring)?, &holes[i]))?;
        }
        i += 1;
    }
    Ok( ( [direction.X(), direction.Y(), direction.Z()], groups, model.Volume()))
}

// Bound foreign output before allocating its owned Trellis copy.
fn  ReadArray< 'py, T: FromPyObject< 'py>>( list: &Bound< 'py, PyList>, limit: u32)
    -> Result< Buff< T>, CsgError>
{
    if list.len() > limit as usize
    {
        return Err( CsgError::WorkLimit);
    }
    let mut values = Stash::WithCapacity( list.len() as u32);
    while values.Size() < list.len() as u32
    {
        let     item = list.get_item( values.Size() as usize).and_then( |value| value.extract())
            .map_err( |e| CsgError::InvalidMesh( e.to_string()))?;
        values.Push( item);
    }
    Ok( values.IntoBuff())
}

//-------------------------------------------------------------------------------------------------

impl OcctKernel
{
    /// Evaluate a candidate in order, returning only measured steps and a validated final mesh.
    pub fn  Replay( &self, recipe: BooleanRecipe) -> Result< Option< GeometryAsset>, CsgError>
    {
        let     active = AtomicBool::new( false);
        self.ReplayChecked( recipe, &active)
    }

    /// Cancellable variant of `Replay`. Checks cancellation before and after the Python call and during validation.
    pub fn  ReplayChecked( &self, recipe: BooleanRecipe, cancelled: &AtomicBool)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        if cancelled.load( Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        let     failure = |e: PyErr| CsgError::KernelFailure( e.to_string());
        let     ( volumes, mesh) = Python::with_gil( |py| {
            let     steps = PyList::empty( py);
            let mut i = 0;
            while i < recipe.Steps().Size()
            {
                if cancelled.load( Ordering::Acquire)
                {
                    return Err( CsgError::Cancelled);
                }
                match &recipe.Steps()[i]
                {
                    BooleanStep::Source( model) => {
                        steps.append( ( "extrude", Operand( py, model).map_err( failure)?)).map_err( failure)?;
                    }
                    BooleanStep::Apply { op, left, right, .. } => {
                        steps.append( ( op.Name(), *left, *right)).map_err( failure)?;
                    }
                }
                i += 1;
            }
            let     result = self._Evaluate.bind( py).call1( ( steps,)).map_err( failure)?;
            if cancelled.load( Ordering::Acquire)
            {
                return Err( CsgError::Cancelled);
            }
            let     ( values, boundary): ( Bound< '_, PyList>, Option< Bound< '_, PyAny>>) =
                result.extract().map_err( failure)?;
            let     volumes = ReadArray::< f64>( &values, recipe.Steps().Size())?;
            let Some( boundary) = boundary else {
                return Ok::< _, CsgError>( ( volumes, None));
            };
            let     ( bounds, points, faces): ( _, Bound< '_, PyList>, Bound< '_, PyList>) =
                boundary.extract().map_err( failure)?;
            Ok( ( volumes, Some( ( bounds, ReadArray( &points, 600_000)?, ReadArray( &faces, 200_000)?))))
        })?;
        let     asset = if let Some( ( bounds, points, faces)) = mesh
        {
            let     last = recipe.Steps().Size() - 1;
            let     volume = *volumes.Arr().Get( last).ok_or( CsgError::ReplayMismatch( last))?;
            Some( GeometryAsset::FromKernelBoundaryChecked(
                recipe.Units(), volume, bounds, points, faces, recipe.Curved(), cancelled)?)
        }
        else
        {
            None
        };
        if cancelled.load( Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        recipe.Finish( asset, volumes.Arr())
    }
}

impl IBooleanKernel for OcctKernel
{
    // Rebuild both branches from their model snapshots, including any previous Boolean operations.
    fn  Evaluate( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        self.Replay( BooleanRecipe::Join( a, b, op)?)
    }

    // Check cancellation before acquiring the GIL and throughout replay validation.
    fn  EvaluateChecked( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp, cancelled: &AtomicBool)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        if cancelled.load( Ordering::Acquire)
        {
            return Err( CsgError::Cancelled);
        }
        self.ReplayChecked( BooleanRecipe::Join( a, b, op)?, cancelled)
    }
}

//-------------------------------------------------------------------------------------------------
