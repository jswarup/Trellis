//-- mod.rs ------------------------------------------------------------------------------------------------------------------------
pub mod e57;
pub use e57::{ E57Point, E57Reader, E57ScanInfo };
pub mod geometry;
pub mod hinge;
mod crank_slider;
pub use crank_slider::{ CrankSlider, CrankSliderSample };
mod trajectory;
mod trajectory_recording;
pub use trajectory::{ AtomCoord, Trajectory, TrajectoryFrame };
pub use hinge::{ CoupledLinkage, HingeError, HingeLink, HingePose, LinkSpec };
pub mod point;
pub mod sketch;
pub mod sketch_constraint;
pub mod sketch_dimension;
pub mod sketch_edit;
pub mod sketch_fillet;
pub mod sketch_flux;
pub use geometry::{FleckGeometryAssetExt, GeometryAsset, GeometryLabels, GeometrySamples, GeometryVertex, LabelVertex};
pub mod ptio;
mod extrusion;
pub use extrusion::{ Extrusion, ExtrusionEdge, ExtrusionFace, ExtrusionLoop, TrimmedCurve, WallEvidence };
mod wall_check;
mod bore_edit;
pub use bore_edit::BoreProposal;
pub use wall_check::{ WallCheck, WallReport, WallStatus };
pub mod sketch_extrude;
pub mod sketch_revolve;
pub mod sketch_sweep;
pub mod sketch_loft;
pub mod sketch_csg;
pub mod sketch_geometry;
pub mod sketch_io;
pub mod sketch_mesh;
pub mod sketch_query;
pub mod sketch_tessellate;
pub mod vex;
pub mod waveobjio;
pub use point::{ BBox3f, Dir3f, Pt3f, WPt2f, WPt3f };
pub use ptio::{ ParsePts, ParsePtsBytes, ParsePtsStream, PtsCloud, PtsGrammar, PtsParseCtx, PtsPoint, PtsShard };
pub use sketch::{
    Circle, CircularArc, Ellipse, LineSegment, PolylineHeader, SketchBounds, SketchDocument,
    SketchEntity, SketchGroup, SketchLayer, SketchPlane, SketchPoint, SketchPrimitive, SketchStyle,
};
pub use sketch_constraint::{
    ConstraintMapping, ConstraintSolveError, ConstraintSolveSlot, ConstraintSolver, GeometricConstraintKind,
    PointTarget, SolverResult, SolverStatus,
};
pub use sketch_dimension::{DimensionKind, SketchDimension};
pub use sketch_edit::{SketchHistory, SketchPatch, SketchPatchBuilder};
pub use sketch_fillet::SketchFillet;
pub use sketch_extrude::SketchExtrude;
pub use sketch_flux::SketchFlux;
pub use sketch_revolve::{RevolveAxis, SketchRevolve, SketchRevolveOptions};
pub use sketch_sweep::SketchSweep;
pub use sketch_loft::{LoftSection, SketchLoft};
pub use sketch_csg::{ CsgError, CsgOp, CsgSolid, IBooleanKernel, SketchCsg };
pub use sketch_geometry::SketchGeometry;
pub use sketch_io::SketchIo;
pub use sketch_mesh::{Sketch3dProjection, Sketch3dProjectionOptions};
pub use sketch_query::{SketchQuery, SnapCandidate, SnapKind};
pub use sketch_tessellate::SketchTessellate;
pub use vex::*;
pub use waveobjio::{ Face, FaceVertex, ParseWaveObj, ParseWaveObjBytes, ParseWaveObjStream, WaveObjGrammar, WaveObjModel, WaveObjParserCtx, WaveObjShard };

// Geometry primitives, asset services, sketch algorithms, and import DTO exports.

#[cfg( feature = "tests")]
pub mod _tests;

//---------------------------------------------------------------------------------------------------------------------------------

/// Transfer record carrying imported PTS coordinates, count, and bounds.
#[derive( Clone, Debug, Default, PartialEq)]
pub struct PtsPointsDto
{
    pub _Points:     crate::silo::Buff< [f32; 3]>,
    pub _Count:      usize,
    pub _BboxMin:    [f32; 3],
    pub _BboxMax:    [f32; 3],
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Transfer record carrying imported mesh coordinates, topology, normals, and bounds.
#[derive( Clone, Debug, Default, PartialEq)]
pub struct WaveObjMeshDto
{
    pub _Points:        crate::silo::Buff< [f32; 3]>,
    pub _Triangles:     crate::silo::Buff< [u32; 3]>,
    pub _Edges:         crate::silo::Buff< [u32; 2]>,
    pub _Normals:       crate::silo::Buff< [f32; 3]>,
    pub _VertexCount:   usize,
    pub _FaceCount:     usize,
    pub _BboxMin:       [f32; 3],
    pub _BboxMax:       [f32; 3],
}

//---------------------------------------------------------------------------------------------------------------------------------
