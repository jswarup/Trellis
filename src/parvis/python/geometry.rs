// geometry.rs ----------------------------------------------------------------------------------

//! # Python Geometry Binding
//!
//! Provides `GeometryAsset` and `GeometryService` bindings for manipulating
//! 3D meshes and point clouds from Python.

use std::path::Path;
use pyo3::prelude::*;
use pyo3::exceptions::{PyFileNotFoundError, PyValueError};
use crate::fleck::geometry::{ BooleanRecipe, BooleanStep, FleckGeometryAssetExt, GeometryAsset };
use crate::fleck::{ CsgOp, IBooleanKernel, ParsePts, ParseWaveObj, SketchCsg };
use crate::silo::IArr;

// Python geometry-asset access and file-loading service wrappers.

//-------------------------------------------------------------------------------------------------

/// Represents a validated, normalized 3D geometry asset (mesh or point cloud).
#[pyclass(name = "GeometryAsset")]
pub struct PyGeometryAsset
{
    pub(crate) inner: GeometryAsset,
}

impl PyGeometryAsset
{
    // Construct PyGeometryAsset
    pub fn new( inner: GeometryAsset) -> Self
    {
        return Self { inner };
    }
}

#[pymethods]
impl PyGeometryAsset
{
    /// Total number of vertices in the asset.
    #[getter]
    pub fn vertex_count(&self) -> u32
    {
        return self.inner.VertexCount();
    }

    /// Total number of polygonal/triangular faces in the asset.
    #[getter]
    pub fn face_count(&self) -> u32
    {
        return self.inner.FaceCount();
    }

    /// Total number of points in the asset.
    #[getter]
    pub fn point_count(&self) -> u32
    {
        return self.inner.PointCount();
    }

    /// True if the asset is a point cloud, false if it is a polygonal mesh.
    #[getter]
    pub fn is_point_cloud(&self) -> bool
    {
        return self.inner.IsPointCloud();
    }

    /// Axis-aligned bounding box of the geometry before normalization: ((min_x, min_y, min_z), (max_x, max_y, max_z)).
    #[getter]
    pub fn bounds(&self) -> ([f32; 3], [f32; 3])
    {
        return self.inner.Bounds();
    }

    /// Physical volume in cubic model units, when backed by a measured solid.
    #[getter]
    pub fn  model_volume( &self) -> Option< f64> { self.inner.ModelVolume() }

    #[getter]
    pub fn  model_units( &self) -> Option< &str> { self.inner.ModelUnits() }

    /// Run the requested backend explicitly. A valid empty result becomes Python None.
    #[pyo3( signature = ( other, operation, *, backend = "native"))]
    pub fn  boolean( &self, py: Python< '_>, other: &PyGeometryAsset, operation: &str, backend: &str)
        -> PyResult< Option< PyGeometryAsset>>
    {
        let     op = CsgOp::FromName( operation)
            .ok_or_else( || PyValueError::new_err( "Expected union, difference or intersection"))?;
        let     run = |kernel: &dyn IBooleanKernel| kernel.Evaluate( &self.inner, &other.inner, op);
        let     result = match backend
        {
            "native" => run( &SketchCsg),
            "occt" => super::OcctKernel::New( py).and_then( |kernel| run( &kernel)),
            _ => return Err( PyValueError::new_err( "Expected native or occt backend")),
        };
        result.map( |asset| asset.map( Self::new))
            .map_err( |e| PyValueError::new_err( format!( "{backend} {operation} failed ({e:?})")))
    }

    /// Save the completed physical recipe and its measurements to a binary or text Flux file.
    pub fn  save_boolean( &self, py: Python< '_>, path: &str) -> PyResult< ()>
    {
        py.allow_threads( || {
            let     file = self.inner.BooleanFile().map_err( PyValueError::new_err)?;
            file.Save( Path::new( path)).map_err( |error| PyValueError::new_err( error.to_string()))
        })
    }

    /// Rebuild a saved recipe through Open CASCADE and publish only a matching solid.
    #[staticmethod]
    pub fn  open_boolean( py: Python< '_>, path: &str) -> PyResult< Self>
    {
        let     recipe = py.allow_threads( || BooleanRecipe::Open( Path::new( path)))
            .map_err( PyValueError::new_err)?;
        let     asset = super::OcctKernel::New( py).and_then( |kernel| kernel.Replay( recipe))
            .map_err( |e| PyValueError::new_err( format!( "Boolean replay failed ({e:?})")))?;
        asset.map( Self::new).ok_or_else( || PyValueError::new_err( "Saved solid replayed as empty"))
    }

    /// Inspect the local step IDs, inputs and physical measurements of an Open CASCADE result.
    pub fn  boolean_steps< 'py>( &self, py: Python< 'py>) -> PyResult< Bound< 'py, pyo3::types::PyList>>
    {
        let     result = pyo3::types::PyList::empty( py);
        let     steps = self.inner.BooleanSteps();
        let mut i = 0;
        while i < steps.Size()
        {
            let     row = pyo3::types::PyDict::new( py);
            row.set_item( "step", i)?;
            row.set_item( "model_volume", steps[i].Volume())?;
            row.set_item( "model_units", self.inner.ModelUnits())?;
            match &steps[i]
            {
                BooleanStep::Source( model) => {
                    row.set_item( "operation", "extrude")?;
                    row.set_item( "depth", model.Depth())?;
                    row.set_item( "revision", model.Revision())?;
                    if model.Loops().Size() == 1 && let Some( circle) = model.Loops()[0].circle
                    {
                        let     centre = crate::xeom::Point3::New( circle._Center._X, circle._Center._Y, 0.0);
                        row.set_item( "center", <[f64; 3]>::from( model.Frame().ToWorld( centre)))?;
                        row.set_item( "radius", circle._Radius)?;
                    }
                }
                BooleanStep::Apply { op, left, right, .. } => {
                    row.set_item( "operation", op.Name())?;
                    row.set_item( "inputs", ( left, right))?;
                }
            }
            result.append( row)?;
            i += 1;
        }
        Ok( result)
    }

    /// Replay an Open CASCADE result with one replacement extrusion. The original stays intact.
    pub fn  replace_boolean_source( &self, py: Python< '_>, step: u32, source: &PyGeometryAsset)
        -> PyResult< Option< PyGeometryAsset>>
    {
        BooleanRecipe::Replace( &self.inner, step, &source.inner)
            .and_then( |recipe| super::OcctKernel::New( py)?.Replay( recipe))
            .map( |asset| asset.map( Self::new))
            .map_err( |e| PyValueError::new_err( format!( "occt replacement at step {step} failed ({e:?})")))
    }

    /// Returns a list of vertex 3D positions in local normalized coordinates [-1.0, 1.0].
    pub fn vertex_positions(&self) -> Vec<[f32; 3]>
    {
        let vertices = self.inner.Vertices();
        let mut list = Vec::with_capacity( vertices.Size() as usize);
        vertices.Traverse(|v| {
            list.push( v.Position());
        });
        return list;
    }

    /// Returns a list of vertex colors as RGBA floats [0.0, 1.0].
    pub fn vertex_colors(&self) -> Vec<[f32; 4]>
    {
        let vertices = self.inner.Vertices();
        let mut list = Vec::with_capacity( vertices.Size() as usize);
        vertices.Traverse(|v| {
            list.push( v.Color());
        });
        return list;
    }

    /// Returns a list of triangular face vertex indices `[i0, i1, i2]`.
    pub fn faces(&self) -> Vec<[u32; 3]>
    {
        let triangles = self.inner.Triangles();
        let mut list = Vec::with_capacity( triangles.Size() as usize);
        triangles.Traverse(|t| {
            list.push( *t);
        });
        return list;
    }

    // Build a Python representation identifying point-cloud or mesh geometry
    fn __repr__(&self) -> String
    {
        if self.inner.IsPointCloud()
        {
            return format!(
                "<GeometryAsset type=point_cloud points={}>",
                self.inner.PointCount()
            );
        }
        else
        {
            return format!(
                "<GeometryAsset type=mesh vertices={} faces={}>",
                self.inner.VertexCount(),
                self.inner.FaceCount()
            );
        }
    }

    // Use the same concise Python representation for string conversion
    fn __str__(&self) -> String
    {
        return self.__repr__();
    }
}

//-------------------------------------------------------------------------------------------------

/// Service for loading and parsing 3D geometry assets from Python.
#[pyclass(name = "GeometryService")]
#[derive(Clone, Copy, Default)]
pub struct PyGeometryService;

#[pymethods]
impl PyGeometryService
{
    // Construct PyGeometryService
    #[new]
    pub fn new() -> Self
    {
        return Self;
    }

    /// Parses Wavefront OBJ content string into a `GeometryAsset`.
    pub fn parse_obj(&self, py: Python<'_>, data: &str) -> PyResult<PyGeometryAsset>
    {
        let data_str = data.to_string();
        let result: Result<GeometryAsset, String> = py.allow_threads(move || {
            let model = ParseWaveObj( &data_str)?;
            let asset = GeometryAsset::FromObj( model)?;
            return Ok( asset);
        });

        match result
        {
            Ok( asset) => return Ok( PyGeometryAsset::new( asset)),
            Err( err) => return Err( PyValueError::new_err( format!( "OBJ parse error: {}", err))),
        }
    }

    /// Parses PTS point cloud content string into a `GeometryAsset`.
    pub fn parse_pts(&self, py: Python<'_>, data: &str) -> PyResult<PyGeometryAsset>
    {
        let data_str = data.to_string();
        let result: Result<GeometryAsset, String> = py.allow_threads(move || {
            let cloud = ParsePts( &data_str)?;
            let asset = GeometryAsset::FromPts( cloud)?;
            return Ok( asset);
        });

        match result
        {
            Ok( asset) => return Ok( PyGeometryAsset::new( asset)),
            Err( err) => return Err( PyValueError::new_err( format!( "PTS parse error: {}", err))),
        }
    }

    /// Loads a 3D geometry file (.obj, .pts, or .e57) from the given path.
    pub fn load(&self, py: Python<'_>, path: &str) -> PyResult<PyGeometryAsset>
    {
        let path_obj = Path::new( path);
        if !path_obj.exists()
        {
            return Err( PyFileNotFoundError::new_err( format!( "File not found: {}", path)));
        }

        let extension = path_obj
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let path_buf = path_obj.to_path_buf();
        if extension == "e57"
        {
            let asset = py.allow_threads(move || {
                let cancelled = std::sync::atomic::AtomicBool::new( false);
                return crate::fleck::E57Reader::Open( &path_buf)?
                    .IntoGeometry( 4 * 1024 * 1024, &cancelled);
            }).map_err(|e| PyValueError::new_err( format!( "E57 load error: {}", e)))?;
            return Ok( PyGeometryAsset { inner: asset });
        }

        let content = py.allow_threads(move || {
            return std::fs::read_to_string( &path_buf);
        }).map_err(|e| PyValueError::new_err( format!( "Failed to read file '{}': {}", path, e)))?;

        match extension.as_str()
        {
            "obj" => return self.parse_obj( py, &content),
            "pts" => return self.parse_pts( py, &content),
            other => return Err( PyValueError::new_err( format!(
                "Unsupported geometry format '.{}'. Supported formats: .obj, .pts, .e57",
                other
            ))),
        }
    }

    // Build the Python geometry-service representation
    fn __repr__(&self) -> String
    {
        return "<GeometryService>".to_string();
    }

    // Use the same concise Python representation for string conversion
    fn __str__(&self) -> String
    {
        return self.__repr__();
    }
}

//-------------------------------------------------------------------------------------------------
