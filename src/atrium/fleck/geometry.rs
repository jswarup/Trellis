// geometry.rs ------------------------------------------------------------------------------------
//! Validated, normalized 3D geometry representation and conversion algorithms in `fleck`.
//! Completely independent of UI presentation (`fenst`, `fascia`) or hardware rendering engines.

use crate::fleck::{PtsCloud, WaveObjModel};
use crate::silo::{Arr, Buff, IArr, IArrMut, USeg};

// Validated geometry assets, normalized vertices, labels, samples, and conversion helpers.

mod boundary;
mod recipe;
pub use boundary::{ FaceHistoryEntry, FaceHistoryStatus };
pub use recipe::{ BooleanRecipe, BooleanStep };

//-------------------------------------------------------------------------------------------------

/// Position and display-color record for a normalized geometry vertex.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GeometryVertex
{
    _Position:  [f32; 3],
    _Intensity: f32,
    _Color:     [f32; 4],
}

impl GeometryVertex
{
    // Construct GeometryVertex
    pub fn New(position: [f32; 3], color: [f32; 4]) -> Self
    {
        Self {
            _Position:  position,
            _Intensity: 0.5,
            _Color:     color,
        }
    }

    // Construct with intensity
    pub fn WithIntensity(mut self, intensity: f32) -> Self
    {
        self._Intensity = intensity;
        self
    }

    pub fn Position(&self) -> [f32; 3]
    {
        self._Position
    }

    pub fn Color(&self) -> [f32; 4]
    {
        self._Color
    }

    pub fn Intensity(&self) -> f32
    {
        self._Intensity
    }
}

//-------------------------------------------------------------------------------------------------

/// Vertex record used to position and render geometry labels.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LabelVertex
{
    _Position: [f32; 3],
    _Uv:       [f32; 2],
}

impl LabelVertex
{
    // Construct LabelVertex
    pub fn New(position: [f32; 3], uv: [f32; 2]) -> Self
    {
        Self {
            _Position: position,
            _Uv:       uv,
        }
    }

    pub fn Position(&self) -> [f32; 3]
    {
        self._Position
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns label vertices, atlas pixels, dimensions, and hierarchy levels for a geometry asset.
#[derive(Clone)]
pub struct GeometryLabels
{
    _Vertices: Buff<LabelVertex>,
    _Pixels:   Buff<u8>,
    _Size:     [u32; 2],
    _Levels:   Buff<u32>,
}

impl GeometryLabels
{
    // Construct GeometryLabels
    pub fn New(
        vertices: Buff<LabelVertex>,
        pixels: Buff<u8>,
        size: [u32; 2],
        levels: Buff<u32>,
    ) -> Result<Self, String>
    {
        let mut valid = !size.contains(&0)
            && u64::from(size[0]) * u64::from(size[1]) == u64::from(pixels.Size());
        let mut previous = 0;
        levels.Arr().Traverse(|count| {
            valid &= *count >= previous && *count <= vertices.Size() && *count % 6 == 0;
            previous = *count;
        });
        valid &= previous == vertices.Size();
        vertices.Arr().Traverse(|v| {
            valid &= v._Position
                .iter()
                .chain(v._Uv.iter())
                .all(|n| n.is_finite());
        });
        if !valid {
            return Err("Invalid label atlas.".into());
        }
        Ok(Self {
            _Vertices: vertices,
            _Pixels:   pixels,
            _Size:     size,
            _Levels:   levels,
        })
    }

    pub fn Vertices(&self) -> Arr<'_, LabelVertex>
    {
        self._Vertices.Arr()
    }

    pub fn Pixels(&self) -> Arr<'_, u8>
    {
        self._Pixels.Arr()
    }

    pub fn Size(&self) -> [u32; 2]
    {
        self._Size
    }

    // Count the indices used by the selected render mode
    pub fn DrawCount(&self, depth: u32) -> u32
    {
        if self._Levels.IsEmpty() {
            return 0;
        }
        self._Levels[depth.clamp(1, self._Levels.Size()) - 1]
    }
}

//-------------------------------------------------------------------------------------------------

/// Owns sampled geometry data used for inspection and display.
#[derive(Clone)]
pub struct GeometrySamples
{
    _Vertices: Buff<GeometryVertex>,
    _Levels:   Buff<u32>,
}

impl GeometrySamples
{
    pub fn Vertices(&self) -> Arr<'_, GeometryVertex>
    {
        self._Vertices.Arr()
    }

    // Count the indices used by the selected render mode
    pub fn DrawCount(&self, depth: u32) -> u32
    {
        self._Levels[depth.clamp(1, self._Levels.Size()) - 1]
    }
}

//-------------------------------------------------------------------------------------------------

/// Model-space provenance is independent of the mesh used by the viewport.
#[derive( Clone)]
enum SolidModel
{
    Extrusion( super::Extrusion),
    Boolean( super::CsgSolid),
    Boundary( boundary::Boundary),
}

/// Owns validated geometry buffers and the metadata needed to inspect and render them.
#[derive(Clone)]
pub struct GeometryAsset
{
    _Labels:      Option<GeometryLabels>,
    _Samples:     Option<GeometrySamples>,
    _Vertices:    Buff<GeometryVertex>,
    _Triangles:   Buff<[u32; 3]>,
    _Edges:       Buff<[u32; 2]>,
    _Bounds:      ([f32; 3], [f32; 3]),
    _Faces:       u32,
    _PointCloud:  bool,
    _Levels:      Buff<[u32; 3]>,
    _WorldBounds: Option<([f64; 3], [f64; 3])>,
    _Solid:       Option< Box< SolidModel>>,
}

impl std::fmt::Debug for GeometryAsset
{
    // Format mesh vertex and face information for debugging
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        f.debug_struct("GeometryAsset")
            .field("vertices", &self.VertexCount())
            .field("faces", &self._Faces)
            .finish()
    }
}

impl GeometryAsset
{
    // Attach model-space provenance only after the mesh has passed validation
    pub(super) fn  WithExtrusion( mut self, model: super::Extrusion) -> Self
    {
        self._Solid = Some( Box::new( SolidModel::Extrusion( model)));
        self
    }

    pub fn  Extrusion( &self) -> Option< &super::Extrusion>
    {
        let SolidModel::Extrusion( model) = self._Solid.as_deref()? else { return None; };
        Some( model)
    }

    // Publish the physical Boolean result alongside its validated display mesh.
    pub(super) fn  WithCsg( mut self, model: super::CsgSolid) -> Self
    {
        self._Solid = Some( Box::new( SolidModel::Boolean( model)));
        self
    }

    pub fn  Csg( &self) -> Option< &super::CsgSolid>
    {
        let SolidModel::Boolean( model) = self._Solid.as_deref()? else { return None; };
        Some( model)
    }

    // Return the authoritative model measurement, including analytic curved faces.
    pub fn  ModelVolume( &self) -> Option< f64>
    {
        Some( match self._Solid.as_deref()?
        {
            SolidModel::Extrusion( model) => model.Volume(),
            SolidModel::Boolean( model) => model.Volume(),
            SolidModel::Boundary( model) => model.Volume(),
        })
    }

    pub fn  ModelUnits( &self) -> Option< &str>
    {
        Some( match self._Solid.as_deref()?
        {
            SolidModel::Extrusion( model) => model.Units(),
            SolidModel::Boolean( model) => model.Units(),
            SolidModel::Boundary( model) => model.Units(),
        })
    }

    // Use the model's own coordinates when the display asset has solid provenance.
    pub fn  ModelVertex( &self, index: u32) -> Option< crate::xeom::Point3>
    {
        match self._Solid.as_deref()?
        {
            SolidModel::Extrusion( model) => model.Vertex( index),
            SolidModel::Boolean( model) => model.Vertices().Get( index).copied().map( Into::into),
            SolidModel::Boundary( model) => model.Vertex( index),
        }
    }

    /// Attaches an independent point stream in source units, with matching depth prefixes.
    pub fn WithSamples(
        mut self,
        mut vertices: Buff<GeometryVertex>,
        levels: Buff<u32>,
    ) -> Result<Self, String>
    {
        let mut valid = !vertices.IsEmpty()
            && !levels.IsEmpty()
            && levels.Size() == self._Levels.Size();
        let mut previous = 0;
        levels.Arr().Traverse(|count| {
            valid &= *count >= previous && *count <= vertices.Size();
            previous = *count;
        });
        valid &= previous == vertices.Size();
        vertices.Arr().Traverse(|vertex| valid &= Self::ValidVertex(vertex, self._Bounds));
        if !valid {
            return Err("Invalid point samples or depth ranges.".into());
        }
        let (center, scale) = Self::Normalization(self._Bounds)?;
        vertices.MutArr().TraverseMut(|vertex| {
            vertex._Position = Self::Local(vertex._Position, center, scale);
        });
        self._Samples = Some(GeometrySamples {
            _Vertices: vertices,
            _Levels:   levels,
        });
        Ok(self)
    }

    pub fn Samples(&self) -> Option<&GeometrySamples>
    {
        self._Samples.as_ref()
    }

    pub fn PointCount(&self) -> u32
    {
        self._Samples
            .as_ref()
            .map_or(self.VertexCount(), |samples| samples._Vertices.Size())
    }

    // Resolve the draw count for the requested sample depth
    pub fn PointDrawCount(&self, depth: u32) -> u32
    {
        self._Samples.as_ref().map_or_else(
            || self.DrawCounts(depth)[0],
            |samples| samples.DrawCount(depth),
        )
    }

    // Valid vertex
    fn ValidVertex(vertex: &GeometryVertex, bounds: ([f32; 3], [f32; 3])) -> bool
    {
        let mut valid = vertex._Color.iter().all(|value| value.is_finite());
        USeg::FromLen(3).Traverse(|axis| {
            let axis = axis as usize;
            let value = vertex._Position[axis];
            valid &= value.is_finite() && value >= bounds.0[axis] && value <= bounds.1[axis];
        });
        valid
    }

    // Construct with labels
    pub fn WithLabels(mut self, mut labels: GeometryLabels) -> Result<Self, String>
    {
        if labels._Levels.Size() != self._Levels.Size() {
            return Err("Label depth ranges differ from geometry.".into());
        }
        let (center, scale) = Self::Normalization(self._Bounds)?;
        labels
            ._Vertices
            .MutArr()
            .TraverseMut(|v| v._Position = Self::Local(v._Position, center, scale));
        self._Labels = Some(labels);
        Ok(self)
    }

    pub fn Labels(&self) -> Option<&GeometryLabels>
    {
        self._Labels.as_ref()
    }

    /// Constructs normalized generated geometry with cumulative per-level draw counts.
    pub fn FromMesh(
        mut vertices: Buff<GeometryVertex>,
        triangles: Buff<[u32; 3]>,
        edges: Buff<[u32; 2]>,
        levels: Buff<[u32; 3]>,
        bounds: ([f32; 3], [f32; 3]),
    ) -> Result<Self, String>
    {
        let (center, scale) = Self::Normalization(bounds)?;
        let count = vertices.Size();
        let mut valid = count > 0;
        vertices.Arr().Traverse(|vertex| valid &= Self::ValidVertex(vertex, bounds));
        if levels.IsEmpty() {
            triangles.Arr().Traverse(|face| valid &= face.iter().all(|index| *index < count));
            edges.Arr().Traverse(|edge| valid &= edge.iter().all(|index| *index < count));
        }
        let mut previous = [0; 3];
        levels.Arr().Traverse(|level| {
            let ordered = level[0] >= previous[0]
                && level[0] <= count
                && level[1] >= previous[1]
                && level[1] <= triangles.Size()
                && level[2] >= previous[2]
                && level[2] <= edges.Size();
            valid &= ordered;
            if ordered {
                USeg::WithLen(previous[1], level[1] - previous[1]).Traverse(|index| {
                    valid &= triangles[index].iter().all(|vertex| *vertex < level[0]);
                });
                USeg::WithLen(previous[2], level[2] - previous[2]).Traverse(|index| {
                    valid &= edges[index].iter().all(|vertex| *vertex < level[0]);
                });
            }
            previous = *level;
        });
        valid &= levels.IsEmpty() || previous == [count, triangles.Size(), edges.Size()];
        if !valid {
            return Err("Invalid generated mesh or depth ranges.".into());
        }
        vertices.MutArr().TraverseMut(|vertex| {
            vertex._Position = Self::Local(vertex._Position, center, scale);
        });
        Ok(Self {
            _Labels:      None,
            _Samples:     None,
            _Faces:       triangles.Size(),
            _Vertices:    vertices,
            _Triangles:   triangles,
            _Edges:       edges,
            _Bounds:      bounds,
            _PointCloud:  false,
            _Levels:      levels,
            _WorldBounds: None,
            _Solid:       None,
        })
    }

    /// Constructs normalized generated geometry from f64 world positions, preserving precision at large origins.
    pub fn FromMeshF64(
        positions: Arr<'_, [f64; 3]>,
        colors: Arr<'_, [f32; 4]>,
        triangles: Buff<[u32; 3]>,
        edges: Buff<[u32; 2]>,
        levels: Buff<[u32; 3]>,
        bounds: ([f64; 3], [f64; 3]),
    ) -> Result<Self, String>
    {
        if !bounds.0.iter().chain(bounds.1.iter()).all(|n| n.is_finite())
            || bounds.0.iter().zip(bounds.1.iter()).any(|(min, max)| min > max)
        {
            return Err("Geometry bounds must be finite.".into());
        }
        let count = positions.Size();
        if count == 0 {
            return Err("Geometry must have at least one vertex.".into());
        }
        let     ( center, scale) = Self::DisplayTransform( bounds);

        let vertices = Buff::FromDispenser(count, |i| {
            let p = *positions.Get(i).unwrap();
            let c = *colors.Get(i).unwrap();
            let local_pos = [
                ((p[0] - center[0]) * scale) as f32,
                ((p[1] - center[1]) * scale) as f32,
                ((p[2] - center[2]) * scale) as f32,
            ];
            GeometryVertex::New(local_pos, c)
        });

        let bounds_f32 = (
            [bounds.0[0] as f32, bounds.0[1] as f32, bounds.0[2] as f32],
            [bounds.1[0] as f32, bounds.1[1] as f32, bounds.1[2] as f32],
        );

        let mut valid = true;
        if levels.IsEmpty() {
            triangles.Arr().Traverse(|face| valid &= face.iter().all(|index| *index < count));
            edges.Arr().Traverse(|edge| valid &= edge.iter().all(|index| *index < count));
        }
        let mut previous = [0; 3];
        levels.Arr().Traverse(|level| {
            let ordered = level[0] >= previous[0]
                && level[0] <= count
                && level[1] >= previous[1]
                && level[1] <= triangles.Size()
                && level[2] >= previous[2]
                && level[2] <= edges.Size();
            valid &= ordered;
            if ordered {
                USeg::WithLen(previous[1], level[1] - previous[1]).Traverse(|index| {
                    valid &= triangles[index].iter().all(|vertex| *vertex < level[0]);
                });
                USeg::WithLen(previous[2], level[2] - previous[2]).Traverse(|index| {
                    valid &= edges[index].iter().all(|vertex| *vertex < level[0]);
                });
            }
            previous = *level;
        });
        valid &= levels.IsEmpty() || previous == [count, triangles.Size(), edges.Size()];
        if !valid {
            return Err("Invalid generated mesh or depth ranges.".into());
        }

        Ok(Self {
            _Labels:      None,
            _Samples:     None,
            _Faces:       triangles.Size(),
            _Vertices:    vertices,
            _Triangles:   triangles,
            _Edges:       edges,
            _Bounds:      bounds_f32,
            _PointCloud:  false,
            _Levels:      levels,
            _WorldBounds: Some(bounds),
            _Solid:       None,
        })
    }

    /// Constructs a point cloud geometry asset directly from vertices and bounds.
    pub fn FromPointCloudData(
        vertices: Buff<GeometryVertex>,
        bounds: ([f32; 3], [f32; 3]),
    ) -> Self
    {
        Self {
            _Labels:      None,
            _Samples:     None,
            _Vertices:    vertices,
            _Triangles:   Buff::New(),
            _Edges:       Buff::New(),
            _Bounds:      bounds,
            _Faces:       0,
            _PointCloud:  true,
            _Levels:      Buff::New(),
            _WorldBounds: None,
            _Solid:       None,
        }
    }

    // Apply exactly the normalization used to upload model-space vertices.
    pub fn  DisplayPosition( &self, point: crate::xeom::Point3) -> Option< [f32; 3]>
    {
        let     ( center, scale) = Self::DisplayTransform( self._WorldBounds?);
        let     p = <[f64; 3]>::from( point);
        Some( std::array::from_fn( |i| ( ( p[i] - center[i]) * scale) as f32))
    }

    // Compute the common model-to-display transform for the mesh and its annotations.
    fn  DisplayTransform( bounds: ( [f64; 3], [f64; 3])) -> ( [f64; 3], f64)
    {
        let     center = std::array::from_fn( |i| ( bounds.0[i] + bounds.1[i]) * 0.5);
        let     [x, y, z] = std::array::from_fn( |i| bounds.1[i] - bounds.0[i]);
        let     radius = ( x * x + y * y + z * z).sqrt() * 0.5;
        ( center, if radius > 0.0 { 1.0 / radius } else { 1.0 })
    }

    /// Normalizes bounding box to a center point and scale factor.
    pub fn Normalization(bounds: ([f32; 3], [f32; 3])) -> Result<([f64; 3], f64), String>
    {
        if !bounds
            .0
            .iter()
            .chain(bounds.1.iter())
            .all(|n| n.is_finite())
            || bounds.0.iter().zip(bounds.1.iter()).any(|(min, max)| min > max)
        {
            return Err("Geometry bounds must be finite.".into());
        }
        let center =
            std::array::from_fn(|i| (f64::from(bounds.0[i]) + f64::from(bounds.1[i])) * 0.5);
        let extent: [f64; 3] =
            std::array::from_fn(|i| f64::from(bounds.1[i]) - f64::from(bounds.0[i]));
        let radius =
            (extent[0] * extent[0] + extent[1] * extent[1] + extent[2] * extent[2]).sqrt() * 0.5;
        Ok((center, if radius > 0.0 { 1.0 / radius } else { 1.0 }))
    }

    /// Converts world coordinates to normalized unit-volume local coordinates.
    pub fn Local(point: [f32; 3], center: [f64; 3], scale: f64) -> [f32; 3]
    {
        std::array::from_fn(|i| ((f64::from(point[i]) - center[i]) * scale) as f32)
    }

    pub fn Vertices(&self) -> Arr<'_, GeometryVertex>
    {
        self._Vertices.Arr()
    }

    pub fn Triangles(&self) -> Arr<'_, [u32; 3]>
    {
        self._Triangles.Arr()
    }

    pub fn Edges(&self) -> Arr<'_, [u32; 2]>
    {
        self._Edges.Arr()
    }

    pub fn VertexCount(&self) -> u32
    {
        self._Vertices.Size()
    }

    pub fn FaceCount(&self) -> u32
    {
        self._Faces
    }

    pub fn Bounds(&self) -> ([f32; 3], [f32; 3])
    {
        self._Bounds
    }

    pub fn WorldBounds(&self) -> Option<([f64; 3], [f64; 3])>
    {
        self._WorldBounds
    }

    pub fn IsPointCloud(&self) -> bool
    {
        self._PointCloud
    }

    // Max depth
    pub fn MaxDepth(&self) -> u32
    {
        self._Levels.Size().max(1)
    }

    // Count vertices and indices for the selected render mode
    pub fn DrawCounts(&self, depth: u32) -> [u32; 3]
    {
        if self._Levels.IsEmpty() {
            return [self.VertexCount(), self._Triangles.Size(), self._Edges.Size()];
        }
        self._Levels[depth.clamp(1, self._Levels.Size()) - 1]
    }
}

//-------------------------------------------------------------------------------------------------

/// Extension trait providing OBJ and PTS construction for `GeometryAsset`.
pub trait FleckGeometryAssetExt
{
    // Construct from PTS
    fn FromPts(cloud: PtsCloud) -> Result<GeometryAsset, String>;

    // Construct from OBJ
    fn FromObj(model: WaveObjModel) -> Result<GeometryAsset, String>;
}

impl FleckGeometryAssetExt for GeometryAsset
{
    // Construct from PTS
    fn FromPts(cloud: PtsCloud) -> Result<GeometryAsset, String>
    {
        GeometryAssetFromPts(cloud)
    }

    // Construct from OBJ
    fn FromObj(model: WaveObjModel) -> Result<GeometryAsset, String>
    {
        GeometryAssetFromObj(model)
    }
}

// Convert a PTS cloud into a validated geometry asset
pub fn GeometryAssetFromPts(cloud: PtsCloud) -> Result<GeometryAsset, String>
{
    if cloud.IsEmpty() {
        return Err("The file contains no points.".into());
    }
    let bounds = cloud.BoundingBox();
    let (center, scale) = GeometryAsset::Normalization(bounds)?;
    let mut valid = true;
    let mut intensity_min = f32::INFINITY;
    let mut intensity_max = f32::NEG_INFINITY;
    cloud.Points().Arr().Traverse(|p| {
        valid &= p._Pos.Pos().iter().all(|n| n.is_finite());
        if let Some(value) = p._Intensity.filter(|v| v.is_finite()) {
            intensity_min = intensity_min.min(value);
            intensity_max = intensity_max.max(value);
        }
    });
    if !valid {
        return Err("Point coordinates must be finite.".into());
    }
    let vertices = Buff::FromDispenser(cloud.Count(), |i| {
        let p = cloud.Points()[i];
        let color = p
            ._Color
            .map(|c| {
                [
                    f32::from(c._R) / 255.0,
                    f32::from(c._G) / 255.0,
                    f32::from(c._B) / 255.0,
                    1.0,
                ]
            })
            .unwrap_or([0.35, 0.76, 0.94, 1.0]);
        let intensity = p
            ._Intensity
            .filter(|v| v.is_finite())
            .map(|v| {
                if intensity_max > intensity_min {
                    ((f64::from(v) - f64::from(intensity_min))
                        / (f64::from(intensity_max) - f64::from(intensity_min))) as f32
                } else {
                    0.5
                }
            })
            .unwrap_or(0.5);
        GeometryVertex::New(
            GeometryAsset::Local(p._Pos.Pos(), center, scale),
            color,
        ).WithIntensity(intensity)
    });
    Ok(GeometryAsset::FromPointCloudData(vertices, bounds))
}

// Convert an OBJ model into a validated geometry asset
pub fn GeometryAssetFromObj(model: WaveObjModel) -> Result<GeometryAsset, String>
{
    if model.VertexCount() == 0 {
        return Err("The file contains no vertices.".into());
    }
    let bounds = model.BoundingBox();
    let _ = GeometryAsset::Normalization(bounds)?;
    let mut valid = true;
    model._Vertices.Arr().Traverse(|v| {
        valid &= v._X.is_finite() && v._Y.is_finite() && v._Z.is_finite();
    });
    model._Faces.Arr().Traverse(|face| {
        valid &= face.Len() >= 3;
        face._Vertices.Arr().Traverse(|v| {
            valid &= v._VertexIdx > 0 && v._VertexIdx <= model.VertexCount();
        });
    });
    if !valid {
        return Err("Invalid OBJ coordinates or face vertex indices.".into());
    }
    let mesh = model.ToMeshDto();
    let vertices = Buff::FromDispenser(model.VertexCount(), |i| {
        GeometryVertex::New(
            mesh._Points[i],
            [0.65, 0.72, 0.85, 1.0],
        )
    });
    GeometryAsset::FromMesh(vertices, mesh._Triangles, mesh._Edges, Buff::New(), bounds)
}

//-------------------------------------------------------------------------------------------------
