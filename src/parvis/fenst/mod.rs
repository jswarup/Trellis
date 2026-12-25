// mod.rs --------------------------------------------------------------------------------------
//-- fenst/mod.rs ----------------------------------------------------------------------------------------------------
//! Provider-neutral explorer data model for filesystem and virtual workspace views.
#[cfg(feature = "tests")]
pub mod _tests;
pub mod cask;
pub mod cask2d;
pub mod cask_scene;
pub mod circuit_layout;
pub mod example;
pub mod fresco_document;
pub mod fresco_properties;
pub mod fresco_resource;
pub mod fsxplr;
pub mod geometry;
pub mod host;
pub mod math_layout;
pub mod provider;
pub mod rube_resource;
pub mod settings;
pub mod sketch;
pub mod sketch_constraint;
pub mod sketch_dimension;
pub mod sketch_edit;
pub mod sketch_fillet;
pub mod sketch_xplr;
pub mod waveform;
pub mod xplr;
pub use cask::*;
pub use cask2d::{
    Cask2dColorScheme, Cask2dLayout, Cask2dLayoutMode, Cask2dNode, Cask2dOptions, Cask2dPinNode,
    Cask2dWire, DecideSubmodulePortSides, LayoutXplr2d, LayoutXplrUri, XplrToCask,
};
pub use example::{
    ExampleBranch, ExampleItemXplr, ExampleNode, ExampleOperationReview, ExampleProvider,
    ExampleSuiteXplr, ExampleText, ExamplesRootXplr, XplrExample, XplrExampleResult,
};
pub use fresco_document::{
    AllocateDocumentId, FrescoDocError, FrescoDocLimits, FrescoDocument, FrescoRoot, FrescoRootKind,
    TensorOpIntent,
};
pub use fresco_properties::{
    EvalRequest, EvalResponse, FrescoEvalController, FrescoProperties, FrescoTermProperties,
    FrescoTermValue, StaleEvalError,
};
pub use fresco_resource::{
    FRESCO_EXAMPLE_DESCRIPTION, FRESCO_EXAMPLE_TITLE, FRESCO_EXAMPLE_URI, FrescoExampleXplr,
    FrescoTextLeaf, OpenFrescoExample,
};
pub use fsxplr::{FsBranch, FsDriveBranch, FsLeaf, FsRootsBranch};
pub use geometry::{
    GeometryAsset, GeometryLabels, GeometryProvider, GeometrySamples, GeometryVertex, LabelVertex,
    LoadGeometry, RegisterGeometryProvider,
};
pub use math_layout::{
    DelimiterKind, IMathFontMetrics, MathBox, MathBoxKind, MathColor, MathCoordinates,
    MathDrawCommand, MathExportOptions, MathLayout, MathLayoutBuilder, MathLayoutLimits,
    MathOccurrence, MathTextMetrics, MockFontMetrics,
};
pub use provider::{FsProvider, XplrProvider, XplrRegistry};
pub use settings::{SettingsBranch, SettingsLeaf, SettingsProvider};
pub use sketch::{
    Circle, CircularArc, Ellipse, LineSegment, PolylineHeader, SketchBounds, SketchDocument,
    SketchEntity, SketchGroup, SketchLayer, SketchPlane, SketchPoint, SketchPrimitive, SketchStyle,
};
pub use sketch_constraint::{
    ConstraintMapping, ConstraintSolver, GeometricConstraintKind, PointTarget, SolverResult, SolverStatus,
};
pub use sketch_dimension::{DimensionKind, SketchDimension};
pub use sketch_edit::{SketchChangeSet, SketchHistory, SketchPatch};
pub use sketch_fillet::{ChamferResult, FilletResult, SketchFillet};
pub use sketch_xplr::{
    SketchEntitiesBranch, SketchEntityLeaf, SketchGroupLeaf, SketchGroupsBranch,
    SketchLayerLeaf, SketchLayersBranch, SketchXplr,
};
pub use waveform::{
    CursorMarker, ParseWaveform, RegisterWaveformProvider, WaveformModel, WaveformProvider,
    WaveformRadix, WaveformSignal,
};
pub use xplr::{
    BranchXplr, CircuitXplr, LeafXplr, PortDescriptor, PortDirection, PortSide, StreamChunk,
    TraverseDepth, TraverseDepthRoots, WireDescriptor, Xplr, XplrNodeInfo,
};

// Backend-neutral explorer, document, geometry, layout, and waveform exports.

//-------------------------------------------------------------------------------------------------
