//-- sketch.rs -------------------------------------------------------------------------------------
//--------------------------------------------------------------------------------------------------

use crate::fenst::sketch::SketchDocument;
use crate::fenst::sketch_constraint::ConstraintSolver;
use crate::fleck::sketch_extrude::SketchExtrude;
use crate::python::geometry::PyGeometryAsset;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

// Python sketch-document construction, editing, constraints, and geometry export.

//--------------------------------------------------------------------------------------------------
/// Python wrapper around 2D CAD SketchDocument.
#[pyclass( name = "SketchDocument")]
pub struct PySketchDocument
{
    pub(crate) _Inner: SketchDocument,
}

impl Default for PySketchDocument {
    // Construct the default PySketchDocument
    fn  default() -> Self
    {
        Self::new()
    }
}

#[pymethods]
impl PySketchDocument
{
    // Construct PySketchDocument
    #[new]
    pub fn  new() -> Self
    {
        Self {
            _Inner: SketchDocument::New(),
        }
    }

    // Add line
    pub fn  add_line( &mut self, x1: f64, y1: f64, x2: f64, y2: f64) -> PyResult< u32>
    {
        self._Inner.AddLine( [x1, y1].into(), [x2, y2].into())
            .map_err( PyValueError::new_err)
    }

    // Add circle
    pub fn  add_circle( &mut self, cx: f64, cy: f64, r: f64) -> PyResult< u32>
    {
        self._Inner.AddCircle( [cx, cy].into(), r)
            .map_err( PyValueError::new_err)
    }

    // Add arc
    pub fn  add_arc(
        &mut self, cx: f64, cy: f64, r: f64, start: f64, sweep: f64,
    ) -> PyResult< u32>
    {
        self._Inner.AddArc( [cx, cy].into(), r, start, sweep)
            .map_err( PyValueError::new_err)
    }

    #[getter]
    pub fn  entity_count( &self) -> u32
    {
        self._Inner.Entities().Size()
    }

    // Keep the iteration-count API for existing scripts.
    #[pyo3( signature = ( max_iterations = 100))]
    pub fn  solve_constraints( &mut self, max_iterations: u32) -> PyResult< u32>
    {
        self.solve_constraints_report( max_iterations).map( |( _, iterations, _)| iterations)
    }

    // Return status, iteration count and whether any sketch geometry changed.
    #[pyo3( signature = ( max_iterations = 100))]
    pub fn  solve_constraints_report( &mut self, max_iterations: u32) -> PyResult< ( String, u32, bool)>
    {
        let     ( mut solver, mapping) = ConstraintSolver::ExtractFromDocument( &self._Inner);
        let     result = solver.Solve( max_iterations, 1e-6);
        let     changed = result._Converged && solver.CommitToDocument(
            &mut self._Inner, &mapping, &mut crate::fleck::SketchHistory::New( 1)
        ).map_err( PyValueError::new_err)?;
        Ok( ( format!( "{:?}", result._Status), result._Iterations, changed))
    }

    // Build an extruded solid from the sketch
    pub fn  extrude( &self, depth: f64) -> PyResult< PyGeometryAsset>
    {
        let     asset = SketchExtrude::ExtrudeDocument( &self._Inner, depth)
            .map_err( PyValueError::new_err)?;
        Ok( PyGeometryAsset::new( asset))
    }
}

//-------------------------------------------------------------------------------------------------
