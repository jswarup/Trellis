//-- sketch_tool.rs -------------------------------------------------------------------------------------------------
use crate::fenst::sketch::{
    Circle, CircularArc, Ellipse, LineSegment, PolylineHeader, SketchDocument, SketchEntity,
    SketchPoint, SketchPrimitive,
};
use crate::fenst::sketch_edit::{SketchPatch, SketchPatchBuilder};
use crate::fleck::sketch_geometry::SketchGeometry;
use crate::fleck::sketch_query::{SketchQuery, SnapCandidate};
use crate::silo::{Arr, Buff, IArr, Stash};

// Drafting-tool state machine with snapping, selection, grips, and edit actions.

//-------------------------------------------------------------------------------------------------

/// Keyboard modifier keys held during an input event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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

//-------------------------------------------------------------------------------------------------

/// Headless FSM tool controller managing interaction state, drafting, snapping, and transactions.
pub struct SketchToolController
{
    _ToolKind:             SketchToolKind,
    _Zoom:                 f64,
    _AnchorPoint:          Option<SketchPoint>,
    _SecondaryAnchor:      Option<SketchPoint>,
    _ArcRadius:            f64,
    _ArcStartAngle:        f64,
    _PolylinePoints:       Stash<SketchPoint>,
    _CurrentCursor:        SketchPoint,
    _ActiveSnap:           Option<SnapCandidate>,
    _Draft:                Option<DraftGeometry>,
    _SelectedEntityId:     u32,
    _ActiveGrip:           Option<GripInfo>,
    _DragStart:            Option<SketchPoint>,
    _OriginalEntityOnDrag: Option<SketchEntity>,
    _CommittedPatch:       Option<SketchPatch>,
    _NextEntityId:         u32,
    _ActiveLayerId:        u32,
    _FilletRadius:         f64,
    _ChamferDistance:      f64,
    _FirstLineId:          u32,
    _DimensionTarget:      u32,
    _CommittedDimension:   Option<crate::fenst::sketch_dimension::SketchDimension>,
    _LengthLock:           Option<f64>,
    _AngleLock:            Option<f64>,
    _RadiusLock:           Option<f64>,
    _SelectedDimensionId:  u32,
    _LastError:            Option<String>,
    _SnapCandidates:       Stash<SnapCandidate>,
}

impl SketchToolController
{
    // Construct SketchToolController
    pub fn New() -> Self
    {
        Self { _ToolKind:             SketchToolKind::Select,
               _Zoom:                 1.0,
               _AnchorPoint:          None,
               _SecondaryAnchor:      None,
               _ArcRadius:            0.0,
               _ArcStartAngle:        0.0,
               _PolylinePoints:       Stash::New(),
               _CurrentCursor:        SketchPoint::New(0.0, 0.0),
               _ActiveSnap:           None,
               _Draft:                None,
               _SelectedEntityId:     u32::MAX,
               _ActiveGrip:           None,
               _DragStart:            None,
               _OriginalEntityOnDrag: None,
               _CommittedPatch:       None,
               _NextEntityId:         1000,
               _ActiveLayerId:        0,
               _FilletRadius:         5.0,
               _ChamferDistance:      5.0,
               _FirstLineId:          u32::MAX,
               _DimensionTarget:      u32::MAX,
               _CommittedDimension:   None,
               _LengthLock:           None,
               _AngleLock:            None,
               _RadiusLock:           None,
               _SelectedDimensionId:  u32::MAX,
               _LastError:            None,
               _SnapCandidates:       Stash::New(), }
    }

    pub fn Tool(&self) -> SketchToolKind { self._ToolKind }

    // Set tool
    pub fn SetTool(&mut self, tool: SketchToolKind)
    {
        self.ResetDraft();
        self._ToolKind = tool;
    }

    pub fn Zoom(&self) -> f64 { self._Zoom }

    // Set zoom
    pub fn SetZoom(&mut self, zoom: f64)
    {
        if zoom.is_finite() && zoom > 0.0 {
            self._Zoom = zoom.clamp(0.0001, 500.0);
        }
    }

    pub fn ActiveLayerId(&self) -> u32 { self._ActiveLayerId }

    pub fn SetActiveLayerId(&mut self, id: u32) { self._ActiveLayerId = id; }

    pub fn SelectedEntityId(&self) -> u32 { self._SelectedEntityId }

    // Set selected entity id
    pub fn SetSelectedEntityId(&mut self, id: u32)
    {
        self.ResetDraft();
        self._SelectedEntityId = id;
    }

    // Find the layer and check whether it is both visible and unlocked
    pub fn IsLayerEditable(doc: &SketchDocument, id: u32) -> bool
    {
        let mut editable = false;
        doc.Layers().Traverse(|layer| {
                        if layer.Id() == id {
                            editable = layer.IsVisible() && !layer.IsLocked();
                        }
                    });
        return editable;
    }

    pub fn DraftGeometry(&self) -> Option<&DraftGeometry> { self._Draft.as_ref() }

    pub fn ActiveSnap(&self) -> Option<&SnapCandidate> { self._ActiveSnap.as_ref() }

    // Take committed patch
    pub fn TakeCommittedPatch(&mut self) -> Option<SketchPatch> { self._CommittedPatch.take() }

    // Take committed dimension
    pub fn TakeCommittedDimension(&mut self)
                                  -> Option<crate::fenst::sketch_dimension::SketchDimension>
    {
        self._CommittedDimension.take()
    }

    pub fn FilletRadius(&self) -> f64 { self._FilletRadius }

    // Set fillet radius
    pub fn SetFilletRadius(&mut self, r: f64) { self._FilletRadius = r.max(0.1); }

    pub fn ChamferDistance(&self) -> f64 { self._ChamferDistance }

    // Set chamfer distance
    pub fn SetChamferDistance(&mut self, d: f64) { self._ChamferDistance = d.max(0.1); }

    // Reset draft
    pub fn ResetDraft(&mut self)
    {
        self._AnchorPoint = None;
        self._SecondaryAnchor = None;
        self._ArcRadius = 0.0;
        self._ArcStartAngle = 0.0;
        self._PolylinePoints = Stash::New();
        self._ActiveSnap = None;
        self._Draft = None;
        self._ActiveGrip = None;
        self._DragStart = None;
        self._OriginalEntityOnDrag = None;
        self._FirstLineId = u32::MAX;
        self._DimensionTarget = u32::MAX;
        self._LengthLock = None;
        self._AngleLock = None;
        self._RadiusLock = None;
    }

    pub fn LengthLock(&self) -> Option<f64> { self._LengthLock }

    pub fn AngleLock(&self) -> Option<f64> { self._AngleLock }

    pub fn RadiusLock(&self) -> Option<f64> { self._RadiusLock }

    pub fn SelectedDimensionId(&self) -> u32 { self._SelectedDimensionId }

    // Set selected dimension id
    pub fn SetSelectedDimensionId(&mut self, id: u32)
    {
        self.ResetDraft();
        self._SelectedDimensionId = id;
        self._SelectedEntityId = u32::MAX;
    }

    pub fn LastError(&self) -> Option<&str> { self._LastError.as_deref() }

    // Take last error
    pub fn TakeLastError(&mut self) -> Option<String> { self._LastError.take() }

    /// Evaluates if a dimension was clicked/hit within tolerance.
    pub fn HitTestDimension(&self, doc: &SketchDocument, pos: SketchPoint, tol_px: f64) -> u32
    {
        let tol_model = tol_px / self._Zoom;
        let mut hit_id = u32::MAX;
        doc.Dimensions().Traverse(|dim| {
                            if dim.HitTest(pos, tol_model) {
                                hit_id = dim._Id;
                            }
                        });
        hit_id
    }

    /// Evaluates snapping candidate with 8px acquisition / 12px release hysteresis.
    pub fn EvaluateSnap(&mut self, doc: &SketchDocument, raw_pos: SketchPoint) -> SketchPoint
    {
        let acquisitionModel = 8.0 / self._Zoom;
        let releaseModel = 12.0 / self._Zoom;

        // Check hysteresis release on existing active snap
        if let Some(active) = &self._ActiveSnap {
            let dx = raw_pos._X - active._Point._X;
            let dy = raw_pos._Y - active._Point._Y;
            let dist = dx.hypot(dy);
            if dist < releaseModel {
                return active._Point;
            }
            self._ActiveSnap = None;
        }

        // Search new snap candidates within acquisition radius using spatial broad phase
        let snap_query_box = crate::fenst::sketch::SketchBounds::FromPoints(raw_pos, raw_pos).Expanded(acquisitionModel);
        self._SnapCandidates.Clear();
        let arena = doc.PointArena();
        let selected_id = self._SelectedEntityId;
        let is_dragging = self._DragStart.is_some() || self._ActiveGrip.is_some();
        let candidates = &mut self._SnapCandidates;
        doc.Entities().Traverse(|entity| {
                          if entity.Id() == selected_id && is_dragging {
                              return;
                          }
                          if !entity.CachedBounds().IntersectsBounds(snap_query_box) {
                              return;
                          }
                          let mut available = false;
                          doc.Layers().Traverse(|layer| {
                                          if layer.Id() == entity.LayerId() {
                                              available = layer.IsVisible() && !layer.IsLocked();
                                          }
                                      });
                          if !available {
                              return;
                          }
                          SketchQuery::CollectSnapCandidates(entity.Primitive(),
                                                             entity.Id(),
                                                             arena,
                                                             candidates);
                      });

        if self._SnapCandidates.Len() > 0 {
            let mut best: Option<SnapCandidate> = None;
            let mut bestDist = acquisitionModel;
            self._SnapCandidates.Arr().Traverse(|cand| {
                                          let dx = raw_pos._X - cand._Point._X;
                                          let dy = raw_pos._Y - cand._Point._Y;
                                          let d = dx.hypot(dy);
                                          if d < bestDist {
                                              bestDist = d;
                                              best = Some(*cand);
                                          }
                                      });
            if let Some(snap) = best {
                self._ActiveSnap = Some(snap);
                return snap._Point;
            }
        }

        raw_pos
    }

    /// Collects active grip handles for the currently selected entity.
    pub fn ActiveGrips(&self, doc: &SketchDocument) -> Buff<GripInfo>
    {
        if self._SelectedEntityId == u32::MAX {
            return Buff::New();
        }

        let mut grips = Stash::New();
        if let Some(entity) = doc.FindEntity(self._SelectedEntityId) {
            if !Self::IsLayerEditable(doc, entity.LayerId()) {
                return Buff::New();
            }
            let id = entity.Id();
            match entity.Primitive() {
                SketchPrimitive::Line(LineSegment { _Start, _End }) => {
                    grips.Push(GripInfo::New(GripKind::LineStart, *_Start, id));
                    grips.Push(GripInfo::New(GripKind::LineEnd, *_End, id));
                    let mid =
                        SketchPoint::New((_Start._X + _End._X) * 0.5, (_Start._Y + _End._Y) * 0.5);
                    grips.Push(GripInfo::New(GripKind::LineMidpoint, mid, id));
                }
                SketchPrimitive::Circle(Circle { _Center, _Radius }) => {
                    grips.Push(GripInfo::New(GripKind::CircleCenter, *_Center, id));
                    let radPt = SketchPoint::New(_Center._X + _Radius, _Center._Y);
                    grips.Push(GripInfo::New(GripKind::CircleRadius, radPt, id));
                }
                SketchPrimitive::Arc(CircularArc { _Center,
                                                   _Radius,
                                                   _StartAngle,
                                                   _SweepAngle, }) => {
                    grips.Push(GripInfo::New(GripKind::ArcCenter, *_Center, id));
                    let startPt = SketchPoint::New(_Center._X + _Radius * _StartAngle.cos(),
                                                   _Center._Y + _Radius * _StartAngle.sin());
                    grips.Push(GripInfo::New(GripKind::ArcStart, startPt, id));
                    let endAng = _StartAngle + _SweepAngle;
                    let endPt = SketchPoint::New(_Center._X + _Radius * endAng.cos(),
                                                 _Center._Y + _Radius * endAng.sin());
                    grips.Push(GripInfo::New(GripKind::ArcEnd, endPt, id));
                    let midAng = _StartAngle + _SweepAngle * 0.5;
                    let midPt = SketchPoint::New(_Center._X + _Radius * midAng.cos(),
                                                 _Center._Y + _Radius * midAng.sin());
                    grips.Push(GripInfo::New(GripKind::ArcMidpoint, midPt, id));
                }
                SketchPrimitive::Ellipse(ellipse) => {
                    grips.Push(GripInfo::New(GripKind::EllipseCenter, ellipse._Center, id));
                    let majPt = SketchGeometry::RotatePoint(SketchPoint::New(ellipse._Center._X
                                                                             + ellipse._SemiMajor,
                                                                             ellipse._Center._Y),
                                                            ellipse._Center,
                                                            ellipse._Rotation);
                    grips.Push(GripInfo::New(GripKind::EllipseMajor, majPt, id));
                    let minPt = SketchGeometry::RotatePoint(SketchPoint::New(ellipse._Center._X,
                                                                             ellipse._Center._Y
                                                                             + ellipse._SemiMinor),
                                                            ellipse._Center,
                                                            ellipse._Rotation);
                    grips.Push(GripInfo::New(GripKind::EllipseMinor, minPt, id));
                    if !ellipse.IsClosed() {
                        grips.Push(GripInfo::New(GripKind::ArcStart,
                                                 ellipse.Evaluate(ellipse._StartAngle),
                                                 id));
                        grips.Push(GripInfo::New(GripKind::ArcEnd,
                                                 ellipse.Evaluate(ellipse._StartAngle
                                                                  + ellipse._SweepAngle),
                                                 id));
                    }
                }
                SketchPrimitive::Polyline(PolylineHeader { _PointOffset,
                                                           _PointCount,
                                                           .. }) => {
                    let pts = doc.PolylinePoints(*_PointOffset, *_PointCount);
                    let mut vIdx = 0u32;
                    pts.Traverse(|pt| {
                           grips.Push(GripInfo::New(GripKind::PolylineVertex(vIdx), *pt, id));
                           vIdx += 1;
                       });
                }
            }
        }
        grips.IntoBuff()
    }

    /// Hit-tests active grips against cursor within given screen pixel tolerance.
    pub fn HitTestGrip(&self, grips: Arr<GripInfo>, cursor: SketchPoint, tolerancePx: f64)
                       -> Option<GripInfo>
    {
        let tolModel = tolerancePx / self._Zoom;
        let mut hit: Option<GripInfo> = None;
        let mut hitDist = tolModel;
        grips.Traverse(|grip| {
                 let dx = cursor._X - grip.pos._X;
                 let dy = cursor._Y - grip.pos._Y;
                 let dist = dx.hypot(dy);
                 if dist < hitDist {
                     hitDist = dist;
                     hit = Some(*grip);
                 }
             });
        hit
    }

    /// Hit-tests entities in `doc` against cursor within given screen pixel tolerance.
    pub fn HitTestEntity(&self, doc: &SketchDocument, cursor: SketchPoint, tolerancePx: f64)
                         -> u32
    {
        let tolModel = tolerancePx / self._Zoom;
        let query_box =
            crate::fenst::sketch::SketchBounds::FromPoints(cursor, cursor).Expanded(tolModel);
        let mut hitId = u32::MAX;
        let mut hitDist = tolModel;
        let arena = doc.PointArena();

        doc.Entities().Traverse(|entity| {
                          if !entity.CachedBounds().IntersectsBounds(query_box) {
                              return;
                          }
                          let mut available = false;
                          doc.Layers().Traverse(|layer| {
                                          if layer.Id() == entity.LayerId() {
                                              available = layer.IsVisible() && !layer.IsLocked();
                                          }
                                      });
                          if !available {
                              return;
                          }
                          let dist = SketchQuery::PointToPrimitiveDistance(cursor,
                                                                           entity.Primitive(),
                                                                           arena);
                          if dist < hitDist {
                              hitDist = dist;
                              hitId = entity.Id();
                          }
                      });

        hitId
    }

    /// Primary event dispatch loop.
    pub fn ProcessEvent(&mut self, doc: &SketchDocument, event: SketchInputEvent)
    {
        match &event {
            SketchInputEvent::PointerDown { pos, .. }
            | SketchInputEvent::PointerMove { pos, .. }
            | SketchInputEvent::PointerUp { pos, .. }
                if !pos.IsFinite() =>
            {
                return;
            }
            SketchInputEvent::Numeric { value, .. } if !value.is_finite() => return,
            _ => {}
        }
        if let Some(entity) = doc.FindEntity(self._SelectedEntityId)
           && !Self::IsLayerEditable(doc, entity.LayerId())
        {
            self.SetSelectedEntityId(u32::MAX);
        }
        match event {
            SketchInputEvent::PointerDown { pos,
                                            button,
                                            modifiers, } => {
                if button == PointerButton::Left {
                    self.HandlePointerDownLeft(doc, pos, modifiers);
                } else if button == PointerButton::Right {
                    self.ResetDraft();
                }
            }
            SketchInputEvent::PointerMove { pos, modifiers } => {
                self.HandlePointerMove(doc, pos, modifiers);
            }
            SketchInputEvent::PointerUp { pos,
                                          button,
                                          modifiers, } => {
                if button == PointerButton::Left {
                    self.HandlePointerUpLeft(doc, pos, modifiers);
                }
            }
            SketchInputEvent::KeyDown { key_escape,
                                        key_enter,
                                        key_delete,
                                        .. } => {
                if key_escape {
                    self.ResetDraft();
                    self._SelectedEntityId = u32::MAX;
                } else if key_delete {
                    self.HandleDelete(doc);
                } else if key_enter {
                    self.HandleEnter(doc);
                }
            }
            SketchInputEvent::Numeric { field, value } => {
                self.HandleNumeric(doc, field, value);
            }
            SketchInputEvent::Cancel => {
                self.ResetDraft();
            }
        }
    }

    // Apply the Shift angle constraint relative to the current line anchor
    fn ConstrainLinePoint(&self, pos: SketchPoint, modifiers: KeyModifiers) -> SketchPoint
    {
        if self._ToolKind == SketchToolKind::Line
           && modifiers.shift
           && let Some(start) = self._AnchorPoint
        {
            let dx = pos._X - start._X;
            let dy = pos._Y - start._Y;
            let radius = dx.hypot(dy);
            let step = std::f64::consts::PI / 12.0;
            let angle = (dy.atan2(dx) / step).round() * step;
            return SketchPoint::New(start._X + radius * angle.cos(),
                                    start._Y + radius * angle.sin());
        }
        return pos;
    }

    // Handle pointer down left
    fn HandlePointerDownLeft(&mut self, doc: &SketchDocument, rawPos: SketchPoint,
                             modifiers: KeyModifiers)
    {
        if self._ToolKind != SketchToolKind::Select
           && self._ToolKind != SketchToolKind::Move
           && !Self::IsLayerEditable(doc, self._ActiveLayerId)
        {
            self.ResetDraft();
            return;
        }
        let snapped = self.EvaluateSnap(doc, rawPos);
        let pos = self.ConstrainLinePoint(snapped, modifiers);
        self._CurrentCursor = pos;

        match self._ToolKind {
            SketchToolKind::Select => {
                let grips = self.ActiveGrips(doc);
                if let Some(grip) = self.HitTestGrip(grips.Arr(), rawPos, 8.0) {
                    self._ActiveGrip = Some(grip);
                    self._DragStart = Some(pos);
                    if let Some(entity) = doc.FindEntity(grip.entity_id) {
                        self._OriginalEntityOnDrag = Some(entity.clone());
                    }
                    return;
                }

                let hit_dim = self.HitTestDimension(doc, pos, 8.0);
                if hit_dim != u32::MAX {
                    self._SelectedDimensionId = hit_dim;
                    self._SelectedEntityId = u32::MAX;
                    self._DragStart = None;
                    self._ActiveGrip = None;
                    return;
                }

                let hit = self.HitTestEntity(doc, rawPos, 8.0);
                if hit != u32::MAX {
                    self._SelectedDimensionId = u32::MAX;
                    self._SelectedEntityId = hit;
                    self._DragStart = Some(pos);
                    if let Some(entity) = doc.FindEntity(hit) {
                        self._OriginalEntityOnDrag = Some(entity.clone());
                    }
                } else {
                    self._SelectedDimensionId = u32::MAX;
                    self._SelectedEntityId = u32::MAX;
                    self._DragStart = Some(rawPos);
                }
            }
            SketchToolKind::Line => {
                if self._AnchorPoint.is_none() {
                    self._AnchorPoint = Some(pos);
                    self._Draft = Some(DraftGeometry { primitive:
                                                           Some(DraftPrimitive::Line { start: pos,
                                                                                       end:   pos, }),
                                                       snap_candidate:  self._ActiveSnap,
                                                       dimension_badge:
                                                           Some("L: 0.00mm".to_string()),
                                                       dimension_pos:   Some(pos),
                                                       marquee:         None, });
                } else {
                    let start = self._AnchorPoint.take().unwrap();
                    let mut end = pos;
                    if let (Some(len), Some(ang)) = (self._LengthLock, self._AngleLock) {
                        end = SketchPoint::New(start._X + len * ang.cos(),
                                               start._Y + len * ang.sin());
                    } else if let Some(len) = self._LengthLock {
                        let dx = end._X - start._X;
                        let dy = end._Y - start._Y;
                        let cur_len = dx.hypot(dy);
                        if cur_len > 1e-6 {
                            end = SketchPoint::New(start._X + (dx / cur_len) * len,
                                                   start._Y + (dy / cur_len) * len);
                        } else {
                            end = SketchPoint::New(start._X + len, start._Y);
                        }
                    } else if let Some(ang) = self._AngleLock {
                        let dx = end._X - start._X;
                        let dy = end._Y - start._Y;
                        let cur_len = dx.hypot(dy);
                        end = SketchPoint::New(start._X + cur_len * ang.cos(),
                                               start._Y + cur_len * ang.sin());
                    }
                    let len = (end._X - start._X).hypot(end._Y - start._Y);
                    if len > 1e-4 {
                        self.CommitPrimitive(doc,
                                             SketchPrimitive::Line(LineSegment::New(start, end)));
                    }
                    self.ResetDraft();
                }
            }
            SketchToolKind::Circle => {
                if self._AnchorPoint.is_none() {
                    self._AnchorPoint = Some(pos);
                    self._Draft =
                        Some(DraftGeometry { primitive:
                                                 Some(DraftPrimitive::Circle { center: pos,
                                                                               radius: 0.0, }),
                                             snap_candidate:  self._ActiveSnap,
                                             dimension_badge: Some("R: 0.00mm".to_string()),
                                             dimension_pos:   Some(pos),
                                             marquee:         None, });
                } else {
                    let center = self._AnchorPoint.take().unwrap();
                    let radius = if let Some(locked_r) = self._RadiusLock {
                        locked_r
                    } else {
                        (pos._X - center._X).hypot(pos._Y - center._Y)
                    };
                    if radius > 1e-4 {
                        self.CommitPrimitive(doc,
                                             SketchPrimitive::Circle(Circle::New(center, radius)));
                    }
                    self.ResetDraft();
                }
            }
            SketchToolKind::Arc => {
                if self._AnchorPoint.is_none() {
                    self._AnchorPoint = Some(pos);
                } else if self._SecondaryAnchor.is_none() {
                    let center = self._AnchorPoint.unwrap();
                    let r = (pos._X - center._X).hypot(pos._Y - center._Y);
                    if r > 1e-4 {
                        self._SecondaryAnchor = Some(pos);
                        self._ArcRadius = r;
                        self._ArcStartAngle = (pos._Y - center._Y).atan2(pos._X - center._X);
                    }
                } else {
                    let center = self._AnchorPoint.unwrap();
                    let r = self._ArcRadius;
                    let startAng = self._ArcStartAngle;
                    let curAng = (pos._Y - center._Y).atan2(pos._X - center._X);
                    let mut sweep = curAng - startAng;
                    if sweep <= 0.0 {
                        sweep += std::f64::consts::TAU;
                    }
                    if sweep > 1e-4 && r > 1e-4 {
                        self.CommitPrimitive(doc,
                                             SketchPrimitive::Arc(CircularArc::New(center, r,
                                                                                   startAng,
                                                                                   sweep)));
                    }
                    self.ResetDraft();
                }
            }
            SketchToolKind::Ellipse | SketchToolKind::EllipticalArc => {
                if self._AnchorPoint.is_none() {
                    self._AnchorPoint = Some(pos);
                } else if self._SecondaryAnchor.is_none() {
                    let center = self._AnchorPoint.unwrap();
                    let a = (pos._X - center._X).hypot(pos._Y - center._Y);
                    if a > 1e-4 {
                        self._SecondaryAnchor = Some(pos);
                    }
                } else {
                    let center = self._AnchorPoint.unwrap();
                    let pMajor = self._SecondaryAnchor.unwrap();
                    let a = (pMajor._X - center._X).hypot(pMajor._Y - center._Y);
                    let rot = (pMajor._Y - center._Y).atan2(pMajor._X - center._X);

                    // Minor radius is projection distance perpendicular to major axis
                    let rel = SketchPoint::New(pos._X - center._X, pos._Y - center._Y);
                    let unrot = SketchGeometry::RotatePoint(rel, SketchPoint::New(0.0, 0.0), -rot);
                    let b = unrot._Y.abs().min(a).max(0.001);

                    if a > 1e-4 && b > 1e-4 {
                        self.CommitPrimitive(
                            doc,
                            SketchPrimitive::Ellipse(Ellipse::New(center, a, b, rot).WithArc(0.0, if self._ToolKind == SketchToolKind::EllipticalArc { std::f64::consts::FRAC_PI_2 } else { std::f64::consts::TAU })),
                        );
                    }
                    self.ResetDraft();
                }
            }
            SketchToolKind::Polyline => {
                if self._PolylinePoints.Len() == 0 {
                    self._PolylinePoints.Push(pos);
                } else {
                    let first = *self._PolylinePoints.Arr().Get(0).unwrap();
                    let dFirst = (pos._X - first._X).hypot(pos._Y - first._Y);
                    if dFirst < 8.0 / self._Zoom && self._PolylinePoints.Len() >= 3 {
                        // Close polyline and commit
                        self.CommitPolyline(doc, true);
                        self.ResetDraft();
                        return;
                    }
                    self._PolylinePoints.Push(pos);
                }
            }
            SketchToolKind::Fillet => {
                let hit = self.HitTestEntity(doc, rawPos, 8.0);
                if hit != u32::MAX {
                    if self._FirstLineId != u32::MAX {
                        let first_id = self._FirstLineId;
                        if first_id != hit {
                            match crate::fenst::sketch_fillet::SketchFillet::BuildFilletPatch(
                                doc,
                                first_id,
                                hit,
                                self._FilletRadius,
                            ) {
                                Ok(patch) => {
                                    self._CommittedPatch = Some(patch);
                                    self._FirstLineId = u32::MAX;
                                    self._Draft = None;
                                }
                                Err(e) => {
                                    self._LastError = Some(e);
                                }
                            }
                        }
                    } else if let Some(ent) = doc.FindEntity(hit)
                              && matches!(ent.Primitive(), SketchPrimitive::Line(_))
                    {
                        self._FirstLineId = hit;
                        self._SelectedEntityId = hit;
                    }
                }
            }
            SketchToolKind::Chamfer => {
                let hit = self.HitTestEntity(doc, rawPos, 8.0);
                if hit != u32::MAX {
                    if self._FirstLineId != u32::MAX {
                        let first_id = self._FirstLineId;
                        if first_id != hit {
                            match crate::fenst::sketch_fillet::SketchFillet::BuildChamferPatch(
                                doc,
                                first_id,
                                hit,
                                self._ChamferDistance,
                            ) {
                                Ok(patch) => {
                                    self._CommittedPatch = Some(patch);
                                    self._FirstLineId = u32::MAX;
                                    self._Draft = None;
                                }
                                Err(e) => {
                                    self._LastError = Some(e);
                                }
                            }
                        }
                    } else if let Some(ent) = doc.FindEntity(hit)
                              && matches!(ent.Primitive(), SketchPrimitive::Line(_))
                    {
                        self._FirstLineId = hit;
                        self._SelectedEntityId = hit;
                    }
                }
            }
            SketchToolKind::Dimension => {
                if self._AnchorPoint.is_none() {
                    let hit = self.HitTestEntity(doc, rawPos, 8.0);
                    if hit != u32::MAX
                       && let Some(ent) = doc.FindEntity(hit)
                    {
                        match ent.Primitive() {
                            SketchPrimitive::Line(l) => {
                                self._AnchorPoint = Some(l._Start);
                                self._SecondaryAnchor = Some(l._End);
                                self._DimensionTarget = hit;
                                return;
                            }
                            SketchPrimitive::Circle(c) => {
                                let dx = pos._X - c._Center._X;
                                let dy = pos._Y - c._Center._Y;
                                let dist = dx.hypot(dy);
                                let rim = if dist > 1e-4 {
                                    SketchPoint::New(c._Center._X + (dx / dist) * c._Radius,
                                                     c._Center._Y + (dy / dist) * c._Radius)
                                } else {
                                    SketchPoint::New(c._Center._X + c._Radius, c._Center._Y)
                                };
                                let dim = crate::fenst::sketch_dimension::SketchDimension::New(
                                    0,
                                    crate::fenst::sketch_dimension::DimensionKind::Radial,
                                    c._Center,
                                    rim,
                                    0.0,
                                    hit,
                                );
                                self._CommittedDimension = Some(dim);
                                self.ResetDraft();
                                return;
                            }
                            SketchPrimitive::Arc(a) => {
                                let dx = pos._X - a._Center._X;
                                let dy = pos._Y - a._Center._Y;
                                let dist = dx.hypot(dy);
                                let rim = if dist > 1e-4 {
                                    SketchPoint::New(a._Center._X + (dx / dist) * a._Radius,
                                                     a._Center._Y + (dy / dist) * a._Radius)
                                } else {
                                    SketchPoint::New(a._Center._X + a._Radius * a._StartAngle.cos(),
                                                     a._Center._Y + a._Radius * a._StartAngle.sin())
                                };
                                let dim = crate::fenst::sketch_dimension::SketchDimension::New(
                                    0,
                                    crate::fenst::sketch_dimension::DimensionKind::Radial,
                                    a._Center,
                                    rim,
                                    0.0,
                                    hit,
                                );
                                self._CommittedDimension = Some(dim);
                                self.ResetDraft();
                                return;
                            }
                            _ => {}
                        }
                    }
                    self._AnchorPoint = Some(pos);
                } else if self._SecondaryAnchor.is_none() {
                    self._SecondaryAnchor = Some(pos);
                } else {
                    let p1 = self._AnchorPoint.take().unwrap();
                    let p2 = self._SecondaryAnchor.take().unwrap();
                    let dx = p2._X - p1._X;
                    let dy = p2._Y - p1._Y;
                    let len = (dx * dx + dy * dy).sqrt();
                    let offset = if len > 1e-6 {
                        let nx = -dy / len;
                        let ny = dx / len;
                        (pos._X - p1._X) * nx + (pos._Y - p1._Y) * ny
                    } else {
                        15.0
                    };
                    let dim = crate::fenst::sketch_dimension::SketchDimension::New(
                        0,
                        crate::fenst::sketch_dimension::DimensionKind::LinearAligned,
                        p1,
                        p2,
                        offset,
                        self._DimensionTarget,
                    );
                    self._CommittedDimension = Some(dim);
                    self.ResetDraft();
                }
            }
            SketchToolKind::Move => {
                if self._SelectedEntityId != u32::MAX {
                    self._DragStart = Some(pos);
                    if let Some(entity) = doc.FindEntity(self._SelectedEntityId) {
                        self._OriginalEntityOnDrag = Some(entity.clone());
                    }
                }
            }
        }
    }

    // Handle pointer move
    fn HandlePointerMove(&mut self, doc: &SketchDocument, rawPos: SketchPoint,
                         modifiers: KeyModifiers)
    {
        let pos = self.EvaluateSnap(doc, rawPos);
        self._CurrentCursor = pos;

        match self._ToolKind {
            SketchToolKind::Select => {
                if let Some(grip) = self._ActiveGrip
                   && let Some(orig) = self._OriginalEntityOnDrag.clone()
                {
                    self.UpdateGripReshapeDraft(doc, &orig, grip.kind, pos);
                } else if let Some(dragStart) = self._DragStart
                          && self._SelectedEntityId != u32::MAX
                          && let Some(orig) = self._OriginalEntityOnDrag.clone()
                {
                    let dx = pos._X - dragStart._X;
                    let dy = pos._Y - dragStart._Y;
                    self.UpdateEntityTranslateDraft(doc, &orig, dx, dy);
                } else if let Some(dragStart) = self._DragStart
                          && self._SelectedEntityId == u32::MAX
                {
                    self._Draft = Some(DraftGeometry { primitive:       None,
                                                       snap_candidate:  None,
                                                       dimension_badge: None,
                                                       dimension_pos:   None,
                                                       marquee:         Some((dragStart, rawPos)), });
                }
            }
            SketchToolKind::Line => {
                if let Some(start) = self._AnchorPoint {
                    let mut end = self.ConstrainLinePoint(pos, modifiers);
                    if let (Some(len), Some(ang)) = (self._LengthLock, self._AngleLock) {
                        end = SketchPoint::New(start._X + len * ang.cos(),
                                               start._Y + len * ang.sin());
                    } else if let Some(len) = self._LengthLock {
                        let dx = end._X - start._X;
                        let dy = end._Y - start._Y;
                        let cur_len = dx.hypot(dy);
                        if cur_len > 1e-6 {
                            end = SketchPoint::New(start._X + (dx / cur_len) * len,
                                                   start._Y + (dy / cur_len) * len);
                        } else {
                            end = SketchPoint::New(start._X + len, start._Y);
                        }
                    } else if let Some(ang) = self._AngleLock {
                        let dx = end._X - start._X;
                        let dy = end._Y - start._Y;
                        let cur_len = dx.hypot(dy);
                        end = SketchPoint::New(start._X + cur_len * ang.cos(),
                                               start._Y + cur_len * ang.sin());
                    }

                    let len = (end._X - start._X).hypot(end._Y - start._Y);
                    let angDeg = (end._Y - start._Y).atan2(end._X - start._X).to_degrees();
                    let badge = format!("L: {:.2}mm  ∠: {:.1}°", len, angDeg);

                    self._Draft = Some(DraftGeometry { primitive:
                                                           Some(DraftPrimitive::Line { start, end }),
                                                       snap_candidate:  self._ActiveSnap,
                                                       dimension_badge: Some(badge),
                                                       dimension_pos:   Some(end),
                                                       marquee:         None, });
                }
            }
            SketchToolKind::Circle => {
                if let Some(center) = self._AnchorPoint {
                    let r = if let Some(locked_r) = self._RadiusLock {
                        locked_r
                    } else {
                        (pos._X - center._X).hypot(pos._Y - center._Y)
                    };
                    let badge = format!("R: {:.2}mm  (D: {:.2}mm)", r, r * 2.0);
                    self._Draft =
                        Some(DraftGeometry { primitive:
                                                 Some(DraftPrimitive::Circle { center, radius: r }),
                                             snap_candidate:  self._ActiveSnap,
                                             dimension_badge: Some(badge),
                                             dimension_pos:   Some(pos),
                                             marquee:         None, });
                }
            }
            SketchToolKind::Arc => {
                if let Some(center) = self._AnchorPoint {
                    if self._SecondaryAnchor.is_none() {
                        let r = (pos._X - center._X).hypot(pos._Y - center._Y);
                        let badge = format!("R: {:.2}mm", r);
                        self._Draft =
                            Some(DraftGeometry { primitive:
                                                     Some(DraftPrimitive::Line { start: center,
                                                                                 end:   pos, }),
                                                 snap_candidate:  self._ActiveSnap,
                                                 dimension_badge: Some(badge),
                                                 dimension_pos:   Some(pos),
                                                 marquee:         None, });
                    } else {
                        let r = self._ArcRadius;
                        let startAng = self._ArcStartAngle;
                        let curAng = (pos._Y - center._Y).atan2(pos._X - center._X);
                        let mut sweep = curAng - startAng;
                        if sweep <= 0.0 {
                            sweep += std::f64::consts::TAU;
                        }
                        let badge = format!("R: {:.2}mm  Sweep: {:.1}°", r, sweep.to_degrees());
                        self._Draft =
                            Some(DraftGeometry { primitive:
                                                     Some(DraftPrimitive::Arc { center,
                                                                                radius: r,
                                                                                start_angle:
                                                                                    startAng,
                                                                                sweep_angle:
                                                                                    sweep }),
                                                 snap_candidate:  self._ActiveSnap,
                                                 dimension_badge: Some(badge),
                                                 dimension_pos:   Some(pos),
                                                 marquee:         None, });
                    }
                }
            }
            SketchToolKind::Ellipse | SketchToolKind::EllipticalArc => {
                if let Some(center) = self._AnchorPoint {
                    if let Some(pMajor) = self._SecondaryAnchor {
                        let a = (pMajor._X - center._X).hypot(pMajor._Y - center._Y);
                        let rot = (pMajor._Y - center._Y).atan2(pMajor._X - center._X);
                        let rel = SketchPoint::New(pos._X - center._X, pos._Y - center._Y);
                        let unrot =
                            SketchGeometry::RotatePoint(rel, SketchPoint::New(0.0, 0.0), -rot);
                        let b = unrot._Y.abs().min(a).max(0.001);
                        let badge =
                            format!("A: {:.2}mm  B: {:.2}mm  ∠: {:.1}°", a, b, rot.to_degrees());
                        self._Draft = Some(DraftGeometry {
                            primitive:       Some(DraftPrimitive::Ellipse {
                                center,
                                semi_major: a,
                                semi_minor: b,
                                rotation: rot,
                                start_angle: 0.0,
                                sweep_angle: if self._ToolKind == SketchToolKind::EllipticalArc { std::f64::consts::FRAC_PI_2 } else { std::f64::consts::TAU },
                            }),
                            snap_candidate:  self._ActiveSnap,
                            dimension_badge: Some(badge),
                            dimension_pos:   Some(pos),
                            marquee:         None,
                        });
                    } else {
                        let a = (pos._X - center._X).hypot(pos._Y - center._Y);
                        let rot = (pos._Y - center._Y).atan2(pos._X - center._X);
                        let badge = format!("A: {:.2}mm  ∠: {:.1}°", a, rot.to_degrees());
                        self._Draft =
                            Some(DraftGeometry { primitive:
                                                     Some(DraftPrimitive::Line { start: center,
                                                                                 end:   pos, }),
                                                 snap_candidate:  self._ActiveSnap,
                                                 dimension_badge: Some(badge),
                                                 dimension_pos:   Some(pos),
                                                 marquee:         None, });
                    }
                }
            }
            SketchToolKind::Polyline => {
                if self._PolylinePoints.Len() > 0 {
                    let mut draftPts = Stash::New();
                    self._PolylinePoints.Arr().Traverse(|pt| {
                                                  draftPts.Push(*pt);
                                              });
                    draftPts.Push(pos);
                    let count = draftPts.Len();
                    self._Draft = Some(DraftGeometry {
                        primitive:       Some(DraftPrimitive::Polyline {
                            points: draftPts.IntoBuff(),
                            closed: false,
                        }),
                        snap_candidate:  self._ActiveSnap,
                        dimension_badge: Some(format!("Points: {}", count)),
                        dimension_pos:   Some(pos),
                        marquee:         None,
                    });
                }
            }
            SketchToolKind::Fillet => {
                if self._FirstLineId != u32::MAX {
                    let first_id = self._FirstLineId;
                    let hit = self.HitTestEntity(doc, rawPos, 8.0);
                    if hit != u32::MAX
                        && hit != first_id
                        && let (Some(e1), Some(e2)) = (doc.FindEntity(first_id), doc.FindEntity(hit))
                        && let (SketchPrimitive::Line(l1), SketchPrimitive::Line(l2)) = (e1.Primitive(), e2.Primitive())
                        && let Ok(res) = crate::fenst::sketch_fillet::SketchFillet::ComputeFillet(
                            l1,
                            l2,
                            self._FilletRadius,
                        )
                    {
                        self._Draft = Some(DraftGeometry {
                            primitive: Some(DraftPrimitive::FilletPreview {
                                trimmed_l1: res.trimmed_l1,
                                trimmed_l2: res.trimmed_l2,
                                arc: res.arc,
                            }),
                            snap_candidate: self._ActiveSnap,
                            dimension_badge: Some(format!("R: {:.2} mm", self._FilletRadius)),
                            dimension_pos: Some(pos),
                            marquee: None,
                        });
                    } else {
                        self._Draft = None;
                    }
                }
            }
            SketchToolKind::Chamfer => {
                if self._FirstLineId != u32::MAX {
                    let first_id = self._FirstLineId;
                    let hit = self.HitTestEntity(doc, rawPos, 8.0);
                    if hit != u32::MAX
                        && hit != first_id
                        && let (Some(e1), Some(e2)) = (doc.FindEntity(first_id), doc.FindEntity(hit))
                        && let (SketchPrimitive::Line(l1), SketchPrimitive::Line(l2)) = (e1.Primitive(), e2.Primitive())
                        && let Ok(res) = crate::fenst::sketch_fillet::SketchFillet::ComputeChamfer(
                            l1,
                            l2,
                            self._ChamferDistance,
                            self._ChamferDistance,
                        )
                    {
                        self._Draft = Some(DraftGeometry {
                            primitive: Some(DraftPrimitive::ChamferPreview {
                                trimmed_l1: res.trimmed_l1,
                                trimmed_l2: res.trimmed_l2,
                                chamfer_line: res.chamfer_line,
                            }),
                            snap_candidate: self._ActiveSnap,
                            dimension_badge: Some(format!("C: {:.2} mm", self._ChamferDistance)),
                            dimension_pos: Some(pos),
                            marquee: None,
                        });
                    } else {
                        self._Draft = None;
                    }
                }
            }
            SketchToolKind::Dimension => {
                if let Some(p1) = self._AnchorPoint {
                    let (p2, offset) = if let Some(p2) = self._SecondaryAnchor {
                        let dx = p2._X - p1._X;
                        let dy = p2._Y - p1._Y;
                        let len = (dx * dx + dy * dy).sqrt();
                        let off = if len > 1e-6 {
                            let nx = -dy / len;
                            let ny = dx / len;
                            (pos._X - p1._X) * nx + (pos._Y - p1._Y) * ny
                        } else {
                            15.0
                        };
                        (p2, off)
                    } else {
                        (pos, 15.0)
                    };
                    let dim = crate::fenst::sketch_dimension::SketchDimension::New(
                        0,
                        crate::fenst::sketch_dimension::DimensionKind::LinearAligned,
                        p1,
                        p2,
                        offset,
                        self._DimensionTarget,
                    );
                    let val = dim.Value();
                    self._Draft =
                        Some(DraftGeometry { primitive:
                                                 Some(DraftPrimitive::DimensionPreview(dim)),
                                             snap_candidate:  self._ActiveSnap,
                                             dimension_badge: Some(format!("{:.2} mm", val)),
                                             dimension_pos:   Some(pos),
                                             marquee:         None, });
                }
            }
            SketchToolKind::Move => {
                if let Some(dragStart) = self._DragStart
                   && let Some(orig) = self._OriginalEntityOnDrag.clone()
                {
                    let dx = pos._X - dragStart._X;
                    let dy = pos._Y - dragStart._Y;
                    self.UpdateEntityTranslateDraft(doc, &orig, dx, dy);
                }
            }
        }
    }

    // Handle pointer up left
    fn HandlePointerUpLeft(&mut self, doc: &SketchDocument, rawPos: SketchPoint,
                           modifiers: KeyModifiers)
    {
        let snapped = self.EvaluateSnap(doc, rawPos);
        let pos = self.ConstrainLinePoint(snapped, modifiers);

        // Drag-release gesture support for Line and Circle tools
        if self._ToolKind == SketchToolKind::Line
           && let Some(start) = self._AnchorPoint
        {
            let dist = (pos._X - start._X).hypot(pos._Y - start._Y);
            if dist * self._Zoom >= 6.0 {
                self.CommitPrimitive(doc, SketchPrimitive::Line(LineSegment::New(start, pos)));
                self.ResetDraft();
                return;
            }
        }

        if self._ToolKind == SketchToolKind::Circle
           && let Some(center) = self._AnchorPoint
        {
            let r = (pos._X - center._X).hypot(pos._Y - center._Y);
            if r * self._Zoom >= 6.0 {
                self.CommitPrimitive(doc, SketchPrimitive::Circle(Circle::New(center, r)));
                self.ResetDraft();
                return;
            }
        }

        if let Some(grip) = self._ActiveGrip.take()
           && let Some(orig) = self._OriginalEntityOnDrag.take()
        {
            if let (SketchPrimitive::Polyline(header), GripKind::PolylineVertex(index)) =
                (orig.Primitive(), grip.kind)
            {
                let mut points = doc.PolylinePoints(header._PointOffset, header._PointCount);
                if index < points.Size() && points[index] != pos {
                    points[index] = pos;
                    let mut updated = orig.clone();
                    updated.SetPrimitive(SketchPrimitive::Polyline(PolylineHeader::New(doc.PointArena().Size(), points.Size(), header._IsClosed)));
                    let mut builder = SketchPatchBuilder::New();
                    builder.AppendPoints(doc.PointArena().Size(), points.Arr());
                    builder.ReplaceEntity(orig, updated);
                    self._CommittedPatch = Some(builder.Build());
                }
                self.ResetDraft();
                return;
            }
            if let Some(modified) = self.ComputeReshapedEntity(doc, &orig, grip.kind, pos) {
                if modified == orig {
                    self.ResetDraft();
                    return;
                }
                let mut builder = SketchPatchBuilder::New();
                builder.ReplaceEntity(orig, modified);
                self._CommittedPatch = Some(builder.Build());
            }
            self.ResetDraft();
            return;
        }

        if let Some(dragStart) = self._DragStart.take()
           && let Some(orig) = self._OriginalEntityOnDrag.take()
        {
            let dx = pos._X - dragStart._X;
            let dy = pos._Y - dragStart._Y;
            if dx.hypot(dy) > 1e-4
               && let Some(mut translated) = self.ComputeTranslatedEntity(doc, &orig, dx, dy)
            {
                let mut builder = SketchPatchBuilder::New();
                if let SketchPrimitive::Polyline(header) = orig.Primitive() {
                    let points = doc.PolylinePoints(header._PointOffset, header._PointCount);
                    let moved = Buff::FromDispenser(points.Size(), |i| {
                        SketchPoint::New(points[i]._X + dx, points[i]._Y + dy)
                    });
                    builder.AppendPoints(doc.PointArena().Size(), moved.Arr());
                    translated.SetPrimitive(SketchPrimitive::Polyline(PolylineHeader::New(doc.PointArena().Size(), moved.Size(), header._IsClosed)));
                }
                builder.ReplaceEntity(orig, translated);
                self._CommittedPatch = Some(builder.Build());
            }
            self.ResetDraft();
            return;
        }

        // Marquee selection check
        if let Some(DraftGeometry { marquee: Some((start, end)),
                                    .. }) = &self._Draft
        {
            let minX = start._X.min(end._X);
            let maxX = start._X.max(end._X);
            let minY = start._Y.min(end._Y);
            let maxY = start._Y.max(end._Y);

            let mut selected = u32::MAX;
            let arena = doc.PointArena();
            doc.Entities().Traverse(|ent| {
                              if !Self::IsLayerEditable(doc, ent.LayerId()) {
                                  return;
                              }
                              if selected == u32::MAX {
                                  let b = ent.Bounds(arena);
                                  if b._Min._X >= minX
                                     && b._Max._X <= maxX
                                     && b._Min._Y >= minY
                                     && b._Max._Y <= maxY
                                  {
                                      selected = ent.Id();
                                  }
                              }
                          });
            self._SelectedEntityId = selected;
            self.ResetDraft();
        }
    }

    // Handle delete
    fn HandleDelete(&mut self, doc: &SketchDocument)
    {
        if self._SelectedDimensionId != u32::MAX {
            let mut found = None;
            doc.Dimensions().Traverse(|d| {
                                if d._Id == self._SelectedDimensionId {
                                    found = Some(*d);
                                }
                            });
            if let Some(dim) = found {
                let mut builder = SketchPatchBuilder::New();
                builder.RemoveDimension(dim);
                self._CommittedPatch = Some(builder.Build());
            }
            self._SelectedDimensionId = u32::MAX;
            self.ResetDraft();
            return;
        }

        if self._SelectedEntityId != u32::MAX {
            if let Some(entity) = doc.FindEntity(self._SelectedEntityId) {
                let mut builder = SketchPatchBuilder::New();
                builder.RemoveEntity(entity.clone());
                self._CommittedPatch = Some(builder.Build());
            }
            self._SelectedEntityId = u32::MAX;
            self.ResetDraft();
        }
    }

    // Handle enter
    fn HandleEnter(&mut self, doc: &SketchDocument)
    {
        if self._ToolKind == SketchToolKind::Polyline && self._PolylinePoints.Len() >= 2 {
            self.CommitPolyline(doc, false);
            self.ResetDraft();
        }
    }

    // Handle numeric
    fn HandleNumeric(&mut self, _doc: &SketchDocument, field: NumericFieldKind, value: f64)
    {
        match self._ToolKind {
            SketchToolKind::Line => {
                if field == NumericFieldKind::Primary && value > 0.0 {
                    self._LengthLock = Some(value);
                } else if field == NumericFieldKind::Secondary {
                    self._AngleLock = Some(value.to_radians());
                }
            }
            SketchToolKind::Circle | SketchToolKind::Arc
                if field == NumericFieldKind::Primary && value > 0.0 =>
            {
                self._RadiusLock = Some(value);
            }
            _ => {}
        }

        if let Some(DraftGeometry { primitive: Some(prim),
                                    .. }) = &mut self._Draft
        {
            match prim {
                DraftPrimitive::Line { start, end } => {
                    if field == NumericFieldKind::Primary && value > 0.0 {
                        let ang = (end._Y - start._Y).atan2(end._X - start._X);
                        *end = SketchPoint::New(start._X + value * ang.cos(),
                                                start._Y + value * ang.sin());
                    } else if field == NumericFieldKind::Secondary {
                        let ang = value.to_radians();
                        let cur_len = (end._X - start._X).hypot(end._Y - start._Y).max(1.0);
                        *end = SketchPoint::New(start._X + cur_len * ang.cos(),
                                                start._Y + cur_len * ang.sin());
                    }
                }
                DraftPrimitive::Circle { radius, .. } => {
                    if field == NumericFieldKind::Primary && value > 0.0 {
                        *radius = value;
                    }
                }
                DraftPrimitive::Arc { radius,
                                      sweep_angle,
                                      .. } => {
                    if field == NumericFieldKind::Primary && value > 0.0 {
                        *radius = value;
                    } else if field == NumericFieldKind::Secondary && value > 0.0 {
                        *sweep_angle = value.to_radians();
                    }
                }
                DraftPrimitive::Ellipse { semi_major,
                                          semi_minor,
                                          .. } => {
                    if field == NumericFieldKind::Primary && value > 0.0 {
                        *semi_major = value;
                    } else if field == NumericFieldKind::Secondary && value > 0.0 {
                        *semi_minor = value;
                    }
                }
                _ => {}
            }
        }
    }

    // Commit primitive
    fn CommitPrimitive(&mut self, doc: &SketchDocument, prim: SketchPrimitive)
    {
        if !Self::IsLayerEditable(doc, self._ActiveLayerId) {
            return;
        }
        doc.Entities().Traverse(|entity| {
                          self._NextEntityId = self._NextEntityId.max(entity.Id().saturating_add(1))
                      });
        if self._NextEntityId == u32::MAX {
            return;
        }
        let id = self.AllocateNextId();
        self._SelectedEntityId = id;
        let entity = SketchEntity::New(id, prim).WithLayer(self._ActiveLayerId);
        let mut builder = SketchPatchBuilder::New();
        builder.AddEntity(entity);
        self._CommittedPatch = Some(builder.Build());
    }

    // Commit polyline
    fn CommitPolyline(&mut self, doc: &SketchDocument, closed: bool)
    {
        if !Self::IsLayerEditable(doc, self._ActiveLayerId) {
            return;
        }
        let count = self._PolylinePoints.Len();
        if count < 2 {
            return;
        }
        doc.Entities().Traverse(|entity| {
                          self._NextEntityId = self._NextEntityId.max(entity.Id().saturating_add(1))
                      });
        if self._NextEntityId == u32::MAX {
            return;
        }
        let id = self.AllocateNextId();
        self._SelectedEntityId = id;
        let offset = doc.PointArena().Len();
        let header = PolylineHeader::New(offset, count, closed);
        let entity =
            SketchEntity::New(id, SketchPrimitive::Polyline(header)).WithLayer(self._ActiveLayerId);

        let mut builder = SketchPatchBuilder::New();
        builder.AppendPoints(offset, self._PolylinePoints.Arr());
        builder.AddEntity(entity);
        self._CommittedPatch = Some(builder.Build());
    }

    // Allocate next id
    fn AllocateNextId(&mut self) -> u32
    {
        let id = self._NextEntityId;
        self._NextEntityId += 1;
        id
    }

    // Update grip reshape draft
    fn UpdateGripReshapeDraft(&mut self, doc: &SketchDocument, orig: &SketchEntity,
                              kind: GripKind, cursor: SketchPoint)
    {
        if let (SketchPrimitive::Polyline(header), GripKind::PolylineVertex(index)) =
            (orig.Primitive(), kind)
        {
            let mut points = doc.PolylinePoints(header._PointOffset, header._PointCount);
            if index < points.Size() {
                points[index] = cursor;
            }
            self._Draft =
                Some(DraftGeometry { primitive: Some(DraftPrimitive::Polyline { points,
                                                                                closed:
                                                                                    header._IsClosed }),
                                     ..DraftGeometry::default() });
            return;
        }
        if let Some(modified) = self.ComputeReshapedEntity(doc, orig, kind, cursor) {
            let prim = match modified.Primitive() {
                SketchPrimitive::Line(LineSegment { _Start, _End }) => {
                    DraftPrimitive::Line { start: *_Start,
                                           end:   *_End, }
                }
                SketchPrimitive::Circle(Circle { _Center, _Radius }) => {
                    DraftPrimitive::Circle { center: *_Center,
                                             radius: *_Radius, }
                }
                SketchPrimitive::Arc(CircularArc { _Center,
                                                   _Radius,
                                                   _StartAngle,
                                                   _SweepAngle, }) => {
                    DraftPrimitive::Arc { center:      *_Center,
                                          radius:      *_Radius,
                                          start_angle: *_StartAngle,
                                          sweep_angle: *_SweepAngle, }
                }
                SketchPrimitive::Ellipse(Ellipse { _Center,
                                                   _SemiMajor,
                                                   _SemiMinor,
                                                   _Rotation,
                                                   _StartAngle,
                                                   _SweepAngle, }) => {
                    DraftPrimitive::Ellipse { center:      *_Center,
                                              semi_major:  *_SemiMajor,
                                              semi_minor:  *_SemiMinor,
                                              rotation:    *_Rotation,
                                              start_angle: *_StartAngle,
                                              sweep_angle: *_SweepAngle, }
                }
                SketchPrimitive::Polyline(PolylineHeader { _PointOffset,
                                                           _PointCount,
                                                           _IsClosed, }) => {
                    let pts = doc.PolylinePoints(*_PointOffset, *_PointCount);
                    DraftPrimitive::Polyline { points: pts,
                                               closed: *_IsClosed, }
                }
            };

            self._Draft = Some(DraftGeometry { primitive:       Some(prim),
                                               snap_candidate:  self._ActiveSnap,
                                               dimension_badge: None,
                                               dimension_pos:   Some(cursor),
                                               marquee:         None, });
        }
    }

    // Update entity translate draft
    fn UpdateEntityTranslateDraft(&mut self, doc: &SketchDocument, orig: &SketchEntity, dx: f64,
                                  dy: f64)
    {
        if let Some(trans) = self.ComputeTranslatedEntity(doc, orig, dx, dy) {
            let prim = match trans.Primitive() {
                SketchPrimitive::Line(LineSegment { _Start, _End }) => {
                    DraftPrimitive::Line { start: *_Start,
                                           end:   *_End, }
                }
                SketchPrimitive::Circle(Circle { _Center, _Radius }) => {
                    DraftPrimitive::Circle { center: *_Center,
                                             radius: *_Radius, }
                }
                SketchPrimitive::Arc(CircularArc { _Center,
                                                   _Radius,
                                                   _StartAngle,
                                                   _SweepAngle, }) => {
                    DraftPrimitive::Arc { center:      *_Center,
                                          radius:      *_Radius,
                                          start_angle: *_StartAngle,
                                          sweep_angle: *_SweepAngle, }
                }
                SketchPrimitive::Ellipse(Ellipse { _Center,
                                                   _SemiMajor,
                                                   _SemiMinor,
                                                   _Rotation,
                                                   _StartAngle,
                                                   _SweepAngle, }) => {
                    DraftPrimitive::Ellipse { center:      *_Center,
                                              semi_major:  *_SemiMajor,
                                              semi_minor:  *_SemiMinor,
                                              rotation:    *_Rotation,
                                              start_angle: *_StartAngle,
                                              sweep_angle: *_SweepAngle, }
                }
                SketchPrimitive::Polyline(PolylineHeader { _PointOffset,
                                                           _PointCount,
                                                           _IsClosed, }) => {
                    let pts = doc.PolylinePoints(*_PointOffset, *_PointCount);
                    let mut moved = Stash::New();
                    pts.Traverse(|p| {
                           moved.Push(SketchPoint::New(p._X + dx, p._Y + dy));
                       });
                    DraftPrimitive::Polyline { points: moved.IntoBuff(),
                                               closed: *_IsClosed, }
                }
            };

            self._Draft = Some(DraftGeometry { primitive:       Some(prim),
                                               snap_candidate:  self._ActiveSnap,
                                               dimension_badge: Some(format!("Δ: ({:.2}, {:.2})",
                                                                             dx, dy)),
                                               dimension_pos:   Some(self._CurrentCursor),
                                               marquee:         None, });
        }
    }

    // Compute reshaped entity
    fn ComputeReshapedEntity(&self, _doc: &SketchDocument, orig: &SketchEntity, kind: GripKind,
                             cursor: SketchPoint)
                             -> Option<SketchEntity>
    {
        let mut newPrim = match (orig.Primitive(), kind) {
            (SketchPrimitive::Line(LineSegment { _End, .. }), GripKind::LineStart) => {
                if (cursor._X - _End._X).hypot(cursor._Y - _End._Y) > 1e-4 {
                    SketchPrimitive::Line(LineSegment::New(cursor, *_End))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Line(LineSegment { _Start, .. }), GripKind::LineEnd) => {
                if (cursor._X - _Start._X).hypot(cursor._Y - _Start._Y) > 1e-4 {
                    SketchPrimitive::Line(LineSegment::New(*_Start, cursor))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Line(LineSegment { _Start, _End }), GripKind::LineMidpoint) => {
                let midX = (_Start._X + _End._X) * 0.5;
                let midY = (_Start._Y + _End._Y) * 0.5;
                let dx = cursor._X - midX;
                let dy = cursor._Y - midY;
                SketchPrimitive::Line(LineSegment::New(SketchPoint::New(_Start._X + dx,
                                                                        _Start._Y + dy),
                                                       SketchPoint::New(_End._X + dx,
                                                                        _End._Y + dy)))
            }
            (SketchPrimitive::Circle(Circle { _Radius, .. }), GripKind::CircleCenter) => {
                SketchPrimitive::Circle(Circle::New(cursor, *_Radius))
            }
            (SketchPrimitive::Circle(Circle { _Center, .. }), GripKind::CircleRadius) => {
                let r = (cursor._X - _Center._X).hypot(cursor._Y - _Center._Y);
                if r > 1e-4 {
                    SketchPrimitive::Circle(Circle::New(*_Center, r))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Arc(CircularArc { _Radius,
                                                _StartAngle,
                                                _SweepAngle,
                                                .. }),
             GripKind::ArcCenter) => {
                SketchPrimitive::Arc(CircularArc::New(cursor, *_Radius, *_StartAngle, *_SweepAngle))
            }
            (SketchPrimitive::Arc(CircularArc { _Center,
                                                _SweepAngle,
                                                .. }),
             GripKind::ArcStart) => {
                let r = (cursor._X - _Center._X).hypot(cursor._Y - _Center._Y);
                let startAng = (cursor._Y - _Center._Y).atan2(cursor._X - _Center._X);
                if r > 1e-4 {
                    SketchPrimitive::Arc(CircularArc::New(*_Center, r, startAng, *_SweepAngle))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Arc(CircularArc { _Center,
                                                _Radius,
                                                _StartAngle,
                                                .. }),
             GripKind::ArcEnd) => {
                let curAng = (cursor._Y - _Center._Y).atan2(cursor._X - _Center._X);
                let mut sweep = curAng - *_StartAngle;
                if sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                if sweep > 1e-4 {
                    SketchPrimitive::Arc(CircularArc::New(*_Center, *_Radius, *_StartAngle, sweep))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Arc(CircularArc { _Center,
                                                _StartAngle,
                                                _SweepAngle,
                                                .. }),
             GripKind::ArcMidpoint) => {
                let r = (cursor._X - _Center._X).hypot(cursor._Y - _Center._Y);
                if r > 1e-4 {
                    SketchPrimitive::Arc(CircularArc::New(*_Center, r, *_StartAngle, *_SweepAngle))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Ellipse(Ellipse { _SemiMajor,
                                                _SemiMinor,
                                                _Rotation,
                                                .. }),
             GripKind::EllipseCenter) => {
                SketchPrimitive::Ellipse(Ellipse::New(cursor, *_SemiMajor, *_SemiMinor, *_Rotation))
            }
            (SketchPrimitive::Ellipse(Ellipse { _Center,
                                                _SemiMinor,
                                                .. }),
             GripKind::EllipseMajor) => {
                let a = (cursor._X - _Center._X).hypot(cursor._Y - _Center._Y);
                let rot = (cursor._Y - _Center._Y).atan2(cursor._X - _Center._X);
                if a > 1e-4 {
                    SketchPrimitive::Ellipse(Ellipse::New(*_Center, a, (*_SemiMinor).min(a), rot))
                } else {
                    return None;
                }
            }
            (SketchPrimitive::Ellipse(ellipse), GripKind::EllipseMinor) => {
                let rel = SketchPoint::New(cursor._X - ellipse._Center._X,
                                           cursor._Y - ellipse._Center._Y);
                let minor =
                    (-rel._X * ellipse._Rotation.sin() + rel._Y * ellipse._Rotation.cos()).abs();
                if minor <= 1e-4 {
                    return None;
                }
                SketchPrimitive::Ellipse(Ellipse::New(ellipse._Center,
                                                      ellipse._SemiMajor,
                                                      minor,
                                                      ellipse._Rotation))
            }
            (SketchPrimitive::Ellipse(ellipse), GripKind::ArcStart) => {
                let rel = SketchPoint::New(cursor._X - ellipse._Center._X,
                                           cursor._Y - ellipse._Center._Y);
                let unrot = SketchGeometry::RotatePoint(rel,
                                                        SketchPoint::New(0.0, 0.0),
                                                        -ellipse._Rotation);
                let start = (unrot._Y / ellipse._SemiMinor).atan2(unrot._X / ellipse._SemiMajor);
                let mut e = *ellipse;
                e._StartAngle = start;
                SketchPrimitive::Ellipse(e)
            }
            (SketchPrimitive::Ellipse(ellipse), GripKind::ArcEnd) => {
                let rel = SketchPoint::New(cursor._X - ellipse._Center._X,
                                           cursor._Y - ellipse._Center._Y);
                let unrot = SketchGeometry::RotatePoint(rel,
                                                        SketchPoint::New(0.0, 0.0),
                                                        -ellipse._Rotation);
                let cur = (unrot._Y / ellipse._SemiMinor).atan2(unrot._X / ellipse._SemiMajor);
                let mut sweep = cur - ellipse._StartAngle;
                if sweep <= 0.0 {
                    sweep += std::f64::consts::TAU;
                }
                if sweep > 1e-4 {
                    let mut e = *ellipse;
                    e._SweepAngle = sweep;
                    SketchPrimitive::Ellipse(e)
                } else {
                    return None;
                }
            }
            _ => return None,
        };

        if let (SketchPrimitive::Ellipse(original), SketchPrimitive::Ellipse(updated)) =
            (orig.Primitive(), &mut newPrim)
           && kind != GripKind::ArcStart
           && kind != GripKind::ArcEnd
        {
            updated._StartAngle = original._StartAngle;
            updated._SweepAngle = original._SweepAngle;
        }

        let mut res = orig.clone();
        res.SetPrimitive(newPrim);
        Some(res)
    }

    // Compute translated entity
    fn ComputeTranslatedEntity(&self, _doc: &SketchDocument, orig: &SketchEntity, dx: f64, dy: f64)
                               -> Option<SketchEntity>
    {
        let newPrim = match orig.Primitive() {
            SketchPrimitive::Line(LineSegment { _Start, _End }) => {
                SketchPrimitive::Line(LineSegment::New(SketchPoint::New(_Start._X + dx,
                                                                        _Start._Y + dy),
                                                       SketchPoint::New(_End._X + dx,
                                                                        _End._Y + dy)))
            }
            SketchPrimitive::Circle(Circle { _Center, _Radius }) => {
                SketchPrimitive::Circle(Circle::New(SketchPoint::New(_Center._X + dx,
                                                                     _Center._Y + dy),
                                                    *_Radius))
            }
            SketchPrimitive::Arc(CircularArc { _Center,
                                               _Radius,
                                               _StartAngle,
                                               _SweepAngle, }) => {
                SketchPrimitive::Arc(CircularArc::New(SketchPoint::New(_Center._X + dx,
                                                                       _Center._Y + dy),
                                                      *_Radius,
                                                      *_StartAngle,
                                                      *_SweepAngle))
            }
            SketchPrimitive::Ellipse(Ellipse { _Center,
                                               _SemiMajor,
                                               _SemiMinor,
                                               _Rotation,
                                               _StartAngle,
                                               _SweepAngle, }) => {
                SketchPrimitive::Ellipse(Ellipse::New(SketchPoint::New(_Center._X + dx,
                                                                       _Center._Y + dy),
                                                      *_SemiMajor,
                                                      *_SemiMinor,
                                                      *_Rotation).WithArc(*_StartAngle,
                                                                          *_SweepAngle))
            }
            SketchPrimitive::Polyline(header) => SketchPrimitive::Polyline(*header),
        };

        let mut res = orig.clone();
        res.SetPrimitive(newPrim);
        Some(res)
    }
}

impl Default for SketchToolController
{
    // Construct the default SketchToolController
    fn default() -> Self { Self::New() }
}

//-------------------------------------------------------------------------------------------------
