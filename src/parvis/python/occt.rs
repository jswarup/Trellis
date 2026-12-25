// occt.rs ----------------------------------------------------------------------------------------
//! Optional Open CASCADE backend. Loading the Python module is an explicit caller decision.

use crate::fleck::{ CsgError, CsgOp, Extrusion, ExtrusionLoop, GeometryAsset, IBooleanKernel };
use crate::silo::{ Buff, IArr, Stash };
use crate::xeom::Point3;
use pyo3::prelude::*;
use pyo3::ffi::c_str;
use pyo3::types::PyList;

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

impl IBooleanKernel for OcctKernel
{
    // Use physical extrusions only. Display meshes and sampled curves cannot define a precise operand.
    fn  Evaluate( &self, a: &GeometryAsset, b: &GeometryAsset, op: CsgOp)
        -> Result< Option< GeometryAsset>, CsgError>
    {
        let     a = a.Extrusion().ok_or( CsgError::MissingModel)?;
        let     b = b.Extrusion().ok_or( CsgError::MissingModel)?;
        if a.Units() != b.Units()
        {
            return Err( CsgError::UnitMismatch);
        }
        if a.IsFaceted() || b.IsFaceted()
        {
            return Err( CsgError::UnsupportedProfile);
        }
        if a.Section().Size().saturating_add( b.Section().Size()) > 16_384
            || a.Loops().Size().saturating_add( b.Loops().Size()) > 128
        {
            return Err( CsgError::WorkLimit);
        }
        let     curved = a.Loops().Any( |ring| ring.circle.is_some()) || b.Loops().Any( |ring| ring.circle.is_some());
        let     operation = match op
        {
            CsgOp::Union => "union",
            CsgOp::Intersection => "intersection",
            CsgOp::Difference => "difference",
        };
        let     failure = |e: PyErr| CsgError::KernelFailure( e.to_string());
        let     result = Python::with_gil( |py| {
            let     first = Operand( py, a).map_err( failure)?;
            let     second = Operand( py, b).map_err( failure)?;
            let     result = self._Evaluate.bind( py).call1( ( first, second, operation)).map_err( failure)?;
            if result.is_none()
            {
                return Ok( None);
            }
            let     ( volume, bounds, points, faces): ( f64, _, Bound< '_, PyList>, Bound< '_, PyList>) =
                result.extract().map_err( failure)?;
            Ok( Some( ( volume, bounds, ReadArray( &points, 600_000)?, ReadArray( &faces, 200_000)?)))
        })?;
        let Some( ( volume, bounds, points, faces)) = result else {
            return Ok( None);
        };
        GeometryAsset::FromKernelBoundary( a.Units(), volume, bounds, points, faces, curved).map( Some)
    }
}

//-------------------------------------------------------------------------------------------------
