// sketch_tool/types.rs ---------------------------------------------------------------------------
//! Input events, tool kinds, grip descriptors, and draft preview geometry for `SketchToolController`.

use crate::fenst::sketch::{CircularArc, LineSegment, SketchPoint};
use crate::fleck::sketch_query::SnapCandidate;
use crate::silo::Buff;

// Drafting-tool state machine with snapping, selection, grips, and edit actions.


#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyModifiers
{
    pub shift: bool,
    pub ctrl:  bool,
    pub alt:   bool,
}

impl KeyModifiers
{
    // Construct KeyModifiers
    pub fn New(shift: bool, ctrl: bool, alt: bool) -> Self { Self { shift, ctrl, alt } }
}

//-------------------------------------------------------------------------------------------------

/// Pointer mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton
{
    Left,
    Middle,
    Right,
}

//-------------------------------------------------------------------------------------------------

/// Active sketch tool kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SketchToolKind
{
    #[default]
    Select,
    Line,
    Polyline,
    Circle,
    Arc,
    Ellipse,
    EllipticalArc,
    Fillet,
    Chamfer,
    Dimension,
    Move,
}

//-------------------------------------------------------------------------------------------------

/// Numeric HUD field target for direct dimension entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumericFieldKind
{
    #[default]
    Primary,
    Secondary,
}

//-------------------------------------------------------------------------------------------------

/// Grip handle classification for direct manipulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GripKind
{
    LineStart,
    LineEnd,
    LineMidpoint,
    CircleCenter,
    CircleRadius,
    ArcCenter,
    ArcStart,
    ArcEnd,
    ArcMidpoint,
    EllipseCenter,
    EllipseMajor,
    EllipseMinor,
    PolylineVertex(u32),
}

//-------------------------------------------------------------------------------------------------

/// Interactive grip handle record.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GripInfo
{
    pub kind:      GripKind,
    pub pos:       SketchPoint,
    pub entity_id: u32,
}

impl GripInfo
{
    // Construct GripInfo
    pub fn New(kind: GripKind, pos: SketchPoint, entity_id: u32) -> Self
    {
        Self { kind,
               pos,
               entity_id }
    }
}

//-------------------------------------------------------------------------------------------------

/// Ephemeral draft primitive being constructed or previewed.
#[derive(Clone, Debug, PartialEq)]
pub enum DraftPrimitive
{
    Line
    {
        start: SketchPoint,
        end:   SketchPoint,
    },
    Circle
    {
        center: SketchPoint,
        radius: f64,
    },
    Arc
    {
        center:      SketchPoint,
        radius:      f64,
        start_angle: f64,
        sweep_angle: f64,
    },
    Ellipse
    {
        center:      SketchPoint,
        semi_major:  f64,
        semi_minor:  f64,
        rotation:    f64,
        start_angle: f64,
        sweep_angle: f64,
    },
    Polyline
    {
        points: Buff<SketchPoint>,
        closed: bool,
    },
    FilletPreview
    {
        trimmed_l1: LineSegment,
        trimmed_l2: LineSegment,
        arc:        CircularArc,
    },
    ChamferPreview
    {
        trimmed_l1:   LineSegment,
        trimmed_l2:   LineSegment,
        chamfer_line: LineSegment,
    },
    DimensionPreview(crate::fenst::sketch_dimension::SketchDimension),
}

//-------------------------------------------------------------------------------------------------

/// Ephemeral draft geometry rendered on the interactive canvas layer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftGeometry
{
    pub primitive:       Option<DraftPrimitive>,
    pub snap_candidate:  Option<SnapCandidate>,
    pub dimension_badge: Option<String>,
    pub dimension_pos:   Option<SketchPoint>,
    pub marquee:         Option<(SketchPoint, SketchPoint)>,
}

//-------------------------------------------------------------------------------------------------

/// Decoupled input event consumed by the headless tool controller.
#[derive(Clone, Debug, PartialEq)]
pub enum SketchInputEvent
{
    PointerDown
    {
        pos:       SketchPoint,
        button:    PointerButton,
        modifiers: KeyModifiers,
    },
    PointerMove
    {
        pos:       SketchPoint,
        modifiers: KeyModifiers,
    },
    PointerUp
    {
        pos:       SketchPoint,
        button:    PointerButton,
        modifiers: KeyModifiers,
    },
    KeyDown
    {
        key_escape: bool,
        key_enter:  bool,
        key_delete: bool,
        modifiers:  KeyModifiers,
    },
    Numeric
    {
        field: NumericFieldKind,
        value: f64,
    },
    Cancel,
}

