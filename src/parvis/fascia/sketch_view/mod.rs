//-- sketch_view.rs -------------------------------------------------------------------------------------------------
use crate::fascia::sketch_canvas::{SketchCanvasAction, SketchCanvasProgram, SketchCanvasState};
use crate::fascia::sketch_inspector::{
    SketchInspectorAction, SketchInspectorState,
};
use crate::fascia::sketch_job::ISketchGeometry;
use crate::fascia::sketch_tool::{SketchToolController, SketchToolKind};
use crate::fascia::theme::ThemePalette;
use crate::fenst::sketch::{
    Circle, CircularArc, Ellipse, LineSegment, PolylineHeader, SketchDocument, SketchEntity,
    SketchPlane, SketchPoint, SketchPrimitive,
};
use crate::fenst::sketch_edit::{SketchHistory, SketchPatchBuilder};
use crate::fleck::sketch_edit::SketchSavePoint;
use crate::fleck::sketch_flux::SketchFlux;
use crate::fleck::sketch_io::SketchIo;
use crate::flux::{FluxFile, FluxFileFormat, FluxValue};
use crate::silo::IArr;
use iced::Point;
use iced_aw::menu::{Item, Menu, MenuBar};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Owned sketch-tab state, drafting-event dispatch, saves, and job completion.

mod road;
pub use road::RoadAction;
pub mod view;
pub use view::view_sketch_tab;

//-------------------------------------------------------------------------------------------------

/// Action emitted by the sketch viewer tab and its contextual controls.
#[derive(Clone, Debug, PartialEq)]
pub enum SketchViewAction
{
    SetTool(SketchToolKind),
    Road( RoadAction),
    Undo,
    Redo,
    Save,
    ExportSvg,
    PathChanged(String),
    OpenPath,
    SaveAs,
    SaveFormat(FluxFileFormat),
    Restore,
    ConfirmRestore,
    CancelRestore,
    Format(FluxFileFormat),
    ConfirmOverwrite,
    CancelOverwrite,
    ArcStart(String),
    ArcSweep(String),
    ApplyArc,
    CancelDraft,
    Zoom(f32, Option<[f32; 2]>),
    Pan(f32, f32),
    ResetView,
    FitAll,
    DeleteSelected,
    TogglePanel,
    SetWorkplane(SketchPlane),
    OffsetWorkplane(f64),
    ExtrudeDepthInput(String),
    Extrude3d(f64),
    Revolve3d
    {
        axis:      crate::fleck::RevolveAxis,
        angle_deg: f64,
    },
    SetFilletRadius(f64),
    SetChamferDistance(f64),
    DeleteDimension(u32),
    View3dWireframe,
    OpenContextMenu([f32; 2]),
    DismissContextMenu,
    InspectorAction(SketchInspectorAction),
    CanvasAction(SketchCanvasAction),
}

//-------------------------------------------------------------------------------------------------

/// State and transactional document session for an interactive 2D sketch viewer tab.
pub struct SketchViewerState
{
    pub path:             Option<PathBuf>,
    pub title:            String,
    pub doc:              SketchDocument,
    pub history:          SketchHistory,
    pub tool_ctrl:        SketchToolController,
    pub canvas_state:     SketchCanvasState,
    pub inspector:        SketchInspectorState,
    pub zoom:             f32,
    pub pan:              [f32; 2],
    pub palette:          Option<ThemePalette>,
    pub dark_theme:       bool,
    pub size:             [f32; 2],
    pub status_message:   Option<String>,
    pub context_menu:     Option<[f32; 2]>,
    pub pending_save:     Option<PathBuf>,
    pub job_generation:   u64,
    pub job_cancellation: Arc<std::sync::atomic::AtomicBool>,
    pub(super) _PathInput:           String,
    pub(super) _FileMetadata:        Option<FluxValue>,
    pub(super) _OverwritePath:       Option<PathBuf>,
    pub(super) _ConfirmRestore:      bool,
    pub(super) _ArcStart:            String,
    pub(super) _ArcSweep:            String,
    _Road:                           Option< Box< road::RoadPanel>>,
}

impl ISketchGeometry for SketchViewerState
{
    fn  Sketch( &self) -> &SketchDocument { &self.doc }
}

//-------------------------------------------------------------------------------------------------
impl SketchViewerState
{
    // Construct SketchViewerState
    pub fn New(path: Option<PathBuf>, title: String, palette: ThemePalette) -> Self
    {
        let doc = SketchDocument::New();
        Self::FromDocument(doc, path, title, palette)
    }

    // Construct from document
    pub fn FromDocument(doc: SketchDocument, path: Option<PathBuf>, title: String,
                        palette: ThemePalette)
                        -> Self
    {
        let is_dark = palette.is_dark();
        let history = SketchHistory::New(128);
        let mut tool_ctrl = SketchToolController::New();
        tool_ctrl.SetZoom(1.0);

        let mut inspector = SketchInspectorState::New();
        inspector.SyncFromDocument(&doc, tool_ctrl.SelectedEntityId());

        let pathInput = path.as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "Sketch.flx".into());
        Self { path,
               title,
               doc,
               history,
               tool_ctrl,
               canvas_state: SketchCanvasState::New(),
               inspector,
               zoom: 1.0,
               pan: [400.0, 300.0],
               palette: Some(palette),
               dark_theme: is_dark,
               size: [800.0, 600.0],
               status_message: None,
               context_menu: None,
               pending_save: None,
               job_generation: 0,
               job_cancellation: Arc::new(std::sync::atomic::AtomicBool::new(false)),
               _PathInput: pathInput,
               _FileMetadata: None,
               _OverwritePath: None,
               _ConfirmRestore: false,
               _Road: None,
               _ArcStart: "0".into(),
               _ArcSweep: "90".into() }
    }

    // Construct from file
    pub fn FromFile(path: PathBuf, palette: ThemePalette) -> Result<Self, String>
    {
        let legacy = path.extension()
                         .is_some_and(|e| e.eq_ignore_ascii_case("tsketch"));
        let file = if legacy {
            None
        } else {
            Some(FluxFile::Read(&path)?)
        };
        let doc = if let Some(file) = &file {
            SketchFlux::Document(file)?
        } else {
            SketchIo::ParseSketch(&fs::read_to_string(&path).map_err(|e| e.to_string())?)?
        };
        let title = path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Untitled.flx")
                        .to_string();

        let mut state = Self::FromDocument(doc, Some(path), title, palette);
        if let Some(file) = file {
            if !file.IntegrityVerified() {
                state.status_message =
                    Some("Loaded editable text without an integrity checksum".into());
            }
            state._FileMetadata = Some(file.Metadata().clone());
        }
        if !legacy {
            state._PathInput = state.path.as_ref().unwrap().to_string_lossy().into_owned();
        } else {
            state._PathInput = state.path
                                    .as_ref()
                                    .unwrap()
                                    .with_extension("flx")
                                    .to_string_lossy()
                                    .into_owned();
            state.path = None;
            state.status_message = Some("Legacy sketch loaded; save as .flx or .tflx".into());
        }
        state.history.MarkSaved(state.doc.Revision());
        state.FitAll();
        Ok(state)
    }

    // Save to file
    pub fn SaveToFile(&mut self, target_path: &Path) -> Result<(), String>
    {
        let file = SketchFlux::File(&self.doc, self._FileMetadata.as_ref())?;
        file.Save(target_path)?;
        self._FileMetadata = Some(file.Metadata().clone());

        self.history.MarkSaved(self.doc.Revision());
        self.path = Some(target_path.to_path_buf());
        self._PathInput = target_path.to_string_lossy().into_owned();
        self.title = target_path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
        self.status_message = Some(format!("Saved {}", target_path.display()));
        Ok(())
    }

    // Export SVG string
    pub fn ExportSvgString(&self) -> String { SketchIo::ExportSvg(&self.doc) }

    pub fn CanUndo(&self) -> bool { self.history.CanUndo() }

    pub fn CanRedo(&self) -> bool { self.history.CanRedo() }

    pub fn IsDirty(&self) -> bool { self.history.IsDirty(self.doc.Revision()) }

    // Apply the exact reviewed patch through the source document's normal undo stack.
    pub(super) fn  ApproveBore( &mut self, review: &super::sketch_job::BoreReview) -> Result< (), String>
    {
        use crate::silo::Arr;

        // A restore can reuse a revision number. Compare the geometry and dependencies as well.
        fn  Same< T: PartialEq>( a: Arr< '_, T>, b: Arr< '_, T>) -> bool
        {
            a.Size() == b.Size() && a.USeg().Span( |i| a[i] == b[i])
        }
        let     source = &review.source;
        if self.doc.Revision() != source.Revision() || self.doc.Plane() != source.Plane()
            || !Same( self.doc.Entities(), source.Entities()) || !Same( self.doc.PointArena(), source.PointArena())
            || !Same( self.doc.Layers(), source.Layers()) || !Same( self.doc.Groups(), source.Groups())
            || !Same( self.doc.Dimensions(), source.Dimensions()) {
            return Err( "The sketch changed. Create a new bore preview.".into());
        }
        review.proposal.Apply( &mut self.doc, &mut self.history)?;
        self.RefreshAfterEdit();
        Ok(())
    }

    // Invalidate cached drawing and inspection data after a reversible edit.
    fn  RefreshAfterEdit( &mut self)
    {
        self.canvas_state.InvalidateGeometry();
        self.tool_ctrl.ResetDraft();
        self.ReconcileSelection();
        self.inspector.ResetSync();
        self.inspector.SyncFromDocument( &self.doc, self.tool_ctrl.SelectedEntityId());
    }

    // Apply the previous reversible sketch edit
    pub fn Undo(&mut self)
    {
        if let Ok(Some(_)) = self.history.Undo(&mut self.doc) {
            self.RefreshAfterEdit();
        }
    }

    // Reapply the next reversible sketch edit
    pub fn Redo(&mut self)
    {
        if let Ok(Some(_)) = self.history.Redo(&mut self.doc) {
            self.RefreshAfterEdit();
        }
    }

    // Reset view
    pub fn ResetView(&mut self)
    {
        self.zoom = 1.0;
        self.pan = [self.size[0] * 0.5, self.size[1] * 0.5];
        self.tool_ctrl.SetZoom(1.0);
        self.canvas_state.InvalidateAll();
    }

    // Fit all
    pub fn FitAll(&mut self)
    {
        let bounds = self.doc.ComputeBounds();
        let span_x = (bounds._Max._X - bounds._Min._X).abs();
        let span_y = (bounds._Max._Y - bounds._Min._Y).abs();

        if self.doc.EntityCount() > 0 && self.size[0] > 50.0 && self.size[1] > 50.0 {
            let margin = 40.0f32;
            let avail_w = (self.size[0] - margin * 2.0).max(50.0);
            let avail_h = (self.size[1] - margin * 2.0).max(50.0);

            let scale_x = avail_w / span_x.max(1.0) as f32;
            let scale_y = avail_h / span_y.max(1.0) as f32;
            let fit_zoom = scale_x.min(scale_y).clamp(0.01, 100.0);

            let center_x = (bounds._Min._X + bounds._Max._X) * 0.5;
            let center_y = (bounds._Min._Y + bounds._Max._Y) * 0.5;

            self.zoom = fit_zoom;
            self.pan = [self.size[0] * 0.5 - (center_x as f32) * fit_zoom,
                        self.size[1] * 0.5 - (center_y as f32) * fit_zoom];
            self.tool_ctrl.SetZoom(fit_zoom as f64);
            self.canvas_state.InvalidateAll();
        } else {
            self.ResetView();
        }
    }

    // Invert the canvas zoom and pan to recover model coordinates
    pub fn ScreenToModel(&self, pt: Point) -> SketchPoint
    {
        SketchPoint::New((pt.x as f64 - self.pan[0] as f64) / self.zoom as f64,
                         (pt.y as f64 - self.pan[1] as f64) / self.zoom as f64)
    }

    // Apply canvas zoom and pan to obtain a screen point
    pub fn ModelToScreen(&self, p: SketchPoint) -> Point
    {
        Point::new((p._X * self.zoom as f64 + self.pan[0] as f64) as f32,
                   (p._Y * self.zoom as f64 + self.pan[1] as f64) as f32)
    }

    // Project the current sketch into an owned 3D wireframe asset
    pub fn Generate3dWireframe(&self) -> Result<crate::fleck::GeometryAsset, String>
    {
        self.Wireframe()
    }

    // Extrude the current sketch by the supplied depth
    pub fn Generate3dExtrude(&self, depth: f64) -> Result<crate::fleck::GeometryAsset, String>
    {
        self.Extrude( depth)
    }

    // Revolve the sketch around the selected axis using the requested sweep
    pub fn Generate3dRevolve(&self, axis: crate::fleck::RevolveAxis, angle_deg: f64)
                             -> Result<crate::fleck::GeometryAsset, String>
    {
        self.Revolve( axis, angle_deg)
    }

    // Process action
    pub fn ProcessAction(&mut self, action: SketchViewAction)
    {
        match action {
            SketchViewAction::Road( action) => return self.UpdateRoad( action),
            SketchViewAction::PathChanged(path) => {
                self._PathInput = path;
                self._OverwritePath = None;
            }
            SketchViewAction::OpenPath => {
                self.status_message = Some("Use Open to restore the path in a new tab".into());
            }
            SketchViewAction::Format(format) => {
                self._OverwritePath = None;
                self._PathInput = Path::new(&self._PathInput).with_extension(if format == FluxFileFormat::Binary { "flx" } else { "tflx" }).to_string_lossy().into_owned();
            }
            SketchViewAction::SaveAs => {
                self.RequestSave(PathBuf::from(self._PathInput.trim()));
            }
            SketchViewAction::SaveFormat(format) => {
                let p = Path::new(&self._PathInput).with_extension(if format
                                                                      == FluxFileFormat::Binary
                                                                   {
                                                                       "flx"
                                                                   } else {
                                                                       "tflx"
                                                                   });
                self._PathInput = p.to_string_lossy().into_owned();
                self.RequestSave(p);
            }
            SketchViewAction::Restore if self.IsDirty() && self.path.is_some() => {
                self._ConfirmRestore = true;
            }
            SketchViewAction::CancelRestore => self._ConfirmRestore = false,
            SketchViewAction::Restore | SketchViewAction::ConfirmRestore => {
                self._ConfirmRestore = false;
                if let Some(path) = self.path.clone() {
                    let palette =
                        self.palette.unwrap_or_else(|| {
                                        crate::fascia::theme::FasciaTheme::WindowsDark.palette()
                                    });
                    match Self::FromFile(path.clone(), palette) {
                        Ok(reloaded) => {
                            self.doc = reloaded.doc;
                            self.history = reloaded.history;
                            self._FileMetadata = reloaded._FileMetadata;
                            self.canvas_state.InvalidateAll();
                            self.tool_ctrl.SetSelectedEntityId(u32::MAX);
                            self.tool_ctrl.SetActiveLayerId(0);
                            self.inspector.ResetSync();
                            self.inspector
                                .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
                            self.status_message = Some(format!("Restored {}", path.display()));
                        }
                        Err(e) => {
                            self.status_message = Some(format!("Restore failed: {e}"));
                        }
                    }
                } else {
                    self.status_message = Some("No saved file to restore from".into());
                }
            }
            SketchViewAction::ConfirmOverwrite => {
                if let Some(path) = self._OverwritePath.take() {
                    self.SaveReporting(path);
                }
            }
            SketchViewAction::CancelOverwrite => {
                self._OverwritePath = None;
            }
            SketchViewAction::ArcStart(value) => self._ArcStart = value,
            SketchViewAction::ArcSweep(value) => self._ArcSweep = value,
            SketchViewAction::ApplyArc => {
                if let Err(error) = self.ApplyArc() {
                    self.status_message = Some(error);
                }
            }
            SketchViewAction::CancelDraft => self.tool_ctrl.ResetDraft(),
            SketchViewAction::SetTool(tool) => {
                self.tool_ctrl.SetTool(tool);
            }
            SketchViewAction::Undo => {
                self.Undo();
            }
            SketchViewAction::Redo => {
                self.Redo();
            }
            SketchViewAction::ResetView => {
                self.ResetView();
            }
            SketchViewAction::FitAll => {
                self.FitAll();
            }
            SketchViewAction::DeleteSelected => {
                let id = self.tool_ctrl.SelectedEntityId();
                self.ProcessInspectorAction(SketchInspectorAction::DeleteEntity(id));
            }
            SketchViewAction::TogglePanel => {
                self.inspector.ToggleShowPanel();
            }
            SketchViewAction::InspectorAction(act) => {
                self.ProcessInspectorAction(act);
            }
            SketchViewAction::Save => {
                if let Some(path) = self.path.clone() {
                    self.SaveReporting(path);
                } else {
                    self.RequestSave(PathBuf::from(self._PathInput.trim()));
                }
            }
            SketchViewAction::ExportSvg => {
                if let Some(path) = &self.path {
                    let svg_path = path.with_extension("svg");
                    let svg_text = self.ExportSvgString();
                    self.status_message =
                        Some(match fs::write(&svg_path, svg_text) {
                                 Ok(()) => format!("Exported SVG: {}", svg_path.display()),
                                 Err(error) => format!("SVG export failed: {error}"),
                             });
                } else {
                    self.status_message = Some("Save the sketch before exporting SVG".into());
                }
            }
            SketchViewAction::Pan(dx, dy) => {
                if !dx.is_finite() || !dy.is_finite() {
                    return;
                }
                self.pan[0] += dx;
                self.pan[1] += dy;
                self.canvas_state.InvalidateAll();
            }
            SketchViewAction::Zoom(factor, focal) => {
                if !factor.is_finite()
                   || factor <= 0.0
                   || focal.is_some_and(|p| !p[0].is_finite() || !p[1].is_finite())
                {
                    return;
                }
                let old_zoom = self.zoom;
                let new_zoom = (old_zoom * factor).clamp(0.005, 500.0);

                let [fx, fy] = focal.unwrap_or([self.size[0] * 0.5, self.size[1] * 0.5]);
                let world_x = (fx - self.pan[0]) / old_zoom;
                let world_y = (fy - self.pan[1]) / old_zoom;
                self.pan[0] = fx - world_x * new_zoom;
                self.pan[1] = fy - world_y * new_zoom;

                self.zoom = new_zoom;
                self.tool_ctrl.SetZoom(new_zoom as f64);
                self.canvas_state.InvalidateAll();
            }
            SketchViewAction::CanvasAction(canvas_act) => {
                match canvas_act {
                    SketchCanvasAction::Pan(dx, dy) => {
                        self.ProcessAction(SketchViewAction::Pan(dx, dy));
                    }
                    SketchCanvasAction::Undo => self.Undo(),
                    SketchCanvasAction::Redo => self.Redo(),
                    SketchCanvasAction::Save => self.ProcessAction(SketchViewAction::Save),
                    SketchCanvasAction::Tool(tool) => self.tool_ctrl.SetTool(tool),
                    SketchCanvasAction::Zoom(factor, focal) => {
                        self.ProcessAction(SketchViewAction::Zoom(factor, focal));
                    }
                    SketchCanvasAction::Resize(w, h) => {
                        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
                            return;
                        }
                        self.pan[0] += (w - self.size[0]) * 0.5;
                        self.pan[1] += (h - self.size[1]) * 0.5;
                        self.size = [w, h];
                        self.canvas_state.SetLastSize([w, h]);
                        self.canvas_state.InvalidateAll();
                    }
                    SketchCanvasAction::Input(event) => {
                        self.context_menu = None;
                        let oldSelection = self.tool_ctrl.SelectedEntityId();
                        let oldRevision = self.doc.Revision();
                        self.tool_ctrl.ProcessEvent(&self.doc, event);
                        if let Some(err) = self.tool_ctrl.TakeLastError() {
                            self.status_message = Some(format!("Error: {}", err));
                        }
                        if let Some(patch) = self.tool_ctrl.TakeCommittedPatch() {
                            if let Err(error) = self.history.CommitPatch(&mut self.doc, patch) {
                                self.status_message = Some(error);
                            }
                            self.canvas_state.InvalidateGeometry();
                            self.inspector.ResetSync();
                            self.inspector
                                .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
                        }
                        if self.tool_ctrl.SelectedEntityId() != oldSelection
                           || self.doc.Revision() != oldRevision
                        {
                            self.inspector.ResetSync();
                            self.ReconcileSelection();
                        }
                    }
                    SketchCanvasAction::ContextMenu(pos) => {
                        self.context_menu = Some(pos);
                    }
                }
            }
            SketchViewAction::OpenContextMenu(pos) => {
                self.context_menu = Some(pos);
            }
            SketchViewAction::DismissContextMenu => {
                self.context_menu = None;
            }
            SketchViewAction::OffsetWorkplane(distance) => {
                let old_plane = *self.doc.Plane();
                let offset_plane = old_plane.WithOffset(distance);
                let patch = crate::fenst::sketch_edit::SketchPatch::PlaneChangePatch(old_plane,
                                                                                     offset_plane);
                let _ = self.history.CommitPatch(&mut self.doc, patch);
                self.canvas_state.InvalidateAll();
                self.inspector.ResetSync();
                self.inspector
                    .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
                self.status_message = Some(format!("Workplane offset by {:+.1} mm", distance));
            }
            SketchViewAction::SetWorkplane(plane) => {
                self.context_menu = None;
                if *self.doc.Plane() == plane {
                    return;
                }
                let old_plane = *self.doc.Plane();
                let patch =
                    crate::fenst::sketch_edit::SketchPatch::PlaneChangePatch(old_plane, plane);
                let _ = self.history.CommitPatch(&mut self.doc, patch);
                self.canvas_state.InvalidateAll();
                self.inspector.ResetSync();
                self.inspector
                    .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
                self.status_message = Some(format!("Workplane set to {}", plane.PresetName()));
            }
            SketchViewAction::ExtrudeDepthInput(val) => {
                self.inspector.SetExtrudeDepth(val);
            }
            SketchViewAction::SetFilletRadius(r) => {
                self.tool_ctrl.SetFilletRadius(r);
            }
            SketchViewAction::SetChamferDistance(d) => {
                self.tool_ctrl.SetChamferDistance(d);
            }
            SketchViewAction::DeleteDimension(id) => {
                if let Some(dim) = self.doc.FindDimension(id).cloned() {
                    let patch = crate::fenst::sketch_edit::SketchPatch::DimensionRemove(dim);
                    let _ = self.history.CommitPatch(&mut self.doc, patch);
                    self.canvas_state.InvalidateAll();
                    self.status_message = Some(format!("Deleted dimension #{}", id));
                }
            }
            SketchViewAction::Extrude3d(_)
            | SketchViewAction::Revolve3d { .. }
            | SketchViewAction::View3dWireframe => {}
        }

        if let Some(mut dim) = self.tool_ctrl.TakeCommittedDimension() {
            if dim._Id == 0 {
                dim._Id = self.doc.NextDimensionId();
            }
            let id = dim._Id;
            let formatted = dim.FormattedText(self.doc.Units());
            let patch = crate::fenst::sketch_edit::SketchPatch::DimensionAdd(dim);
            let _ = self.history.CommitPatch(&mut self.doc, patch);
            self.canvas_state.InvalidateAll();
            self.status_message = Some(format!("Added dimension #{} ({})", id, formatted));
        }
    }

    // Process inspector action
    pub fn ProcessInspectorAction(&mut self, act: SketchInspectorAction)
    {
        let target = match &act {
            SketchInspectorAction::DeleteEntity(id)
            | SketchInspectorAction::DuplicateEntity(id)
            | SketchInspectorAction::ToggleEntityConstruction(id) => *id,
            SketchInspectorAction::SetEntityLayer { entity_id, .. } => *entity_id,
            _ => u32::MAX,
        };
        if target != u32::MAX && !self.CanEditEntity(target) {
            return;
        }
        match act {
            SketchInspectorAction::SelectTab(tab) => {
                self.inspector.SetActiveTab(tab);
                self.inspector
                    .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
            }
            SketchInspectorAction::ToggleLayersExpanded => {
                self.inspector.ToggleLayers();
            }
            SketchInspectorAction::ToggleGroupsExpanded => {
                self.inspector.ToggleGroups();
            }
            SketchInspectorAction::ToggleEntitiesExpanded => {
                self.inspector.ToggleEntities();
            }
            SketchInspectorAction::SelectEntity(id) => {
                if !self.CanEditEntity(id) {
                    return;
                }
                self.tool_ctrl.SetSelectedEntityId(id);
                self.inspector.ResetSync();
                self.inspector.SyncFromDocument(&self.doc, id);
                self.canvas_state.InvalidateAll();
            }
            SketchInspectorAction::SelectDimension(id) => {
                self.tool_ctrl.SetSelectedDimensionId(id);
                self.canvas_state.InvalidateAll();
            }
            SketchInspectorAction::DeleteDimension(id) => {
                self.ProcessAction(SketchViewAction::DeleteDimension(id));
            }
            SketchInspectorAction::DeleteEntity(id) => {
                if let Some(entity) = self.doc.FindEntity(id) {
                    let mut builder = SketchPatchBuilder::New();
                    builder.RemoveEntity(entity.clone());
                    let patch = builder.Build();
                    if let Err(e) = self.history.CommitPatch(&mut self.doc, patch) {
                        self.status_message = Some(e);
                    } else {
                        self.status_message = Some(format!("Deleted entity #{}", id));
                    }
                    if self.tool_ctrl.SelectedEntityId() == id {
                        self.tool_ctrl.SetSelectedEntityId(u32::MAX);
                    }
                    self.inspector.ResetSync();
                    self.inspector
                        .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
                    self.canvas_state.InvalidateGeometry();
                }
            }
            SketchInspectorAction::DuplicateEntity(id) => {
                self.DuplicateEntity(id);
            }
            SketchInspectorAction::ToggleEntityConstruction(id) => {
                if let Some(entity) = self.doc.FindEntity(id) {
                    let mut updated = entity.clone();
                    let is_const = !entity.IsConstruction();
                    updated = updated.WithConstruction(is_const);
                    let mut builder = SketchPatchBuilder::New();
                    builder.ReplaceEntity(entity.clone(), updated);
                    let patch = builder.Build();
                    if let Err(e) = self.history.CommitPatch(&mut self.doc, patch) {
                        self.status_message = Some(e);
                    } else {
                        self.status_message =
                            Some(format!("Entity #{} construction: {}", id, is_const));
                    }
                    self.canvas_state.InvalidateGeometry();
                    self.inspector.ResetSync();
                    self.inspector.SyncFromDocument(&self.doc, id);
                }
            }
            SketchInspectorAction::SetEntityLayer { entity_id,
                                                    layer_id, } => {
                if !SketchToolController::IsLayerEditable(&self.doc, layer_id) {
                    self.status_message = Some("Choose a visible, unlocked layer".into());
                    return;
                }
                if let Some(entity) = self.doc.FindEntity(entity_id) {
                    let updated = entity.clone().WithLayer(layer_id);
                    let mut builder = SketchPatchBuilder::New();
                    builder.ReplaceEntity(entity.clone(), updated);
                    let patch = builder.Build();
                    if let Err(e) = self.history.CommitPatch(&mut self.doc, patch) {
                        self.status_message = Some(e);
                    }
                    self.canvas_state.InvalidateGeometry();
                    self.inspector.ResetSync();
                    self.inspector.SyncFromDocument(&self.doc, entity_id);
                }
            }
            SketchInspectorAction::SetActiveLayer(id) => {
                self.tool_ctrl.SetActiveLayerId(id);
            }
            SketchInspectorAction::ToggleLayerVisible(id) => {
                self.tool_ctrl.ResetDraft();
                if let Some(old_layer) = self.doc.FindLayer(id).cloned() {
                    let mut new_layer = old_layer.clone();
                    let vis = !old_layer.IsVisible();
                    new_layer.SetVisible(vis);
                    let patch = crate::fenst::sketch_edit::SketchPatch::LayerChangePatch(old_layer,
                                                                                         new_layer);
                    let _ = self.history.CommitPatch(&mut self.doc, patch);
                    self.canvas_state.InvalidateAll();
                    self.status_message = Some(format!("Layer #{} visibility: {}", id, vis));
                }
            }
            SketchInspectorAction::ToggleLayerLocked(id) => {
                self.tool_ctrl.ResetDraft();
                if let Some(old_layer) = self.doc.FindLayer(id).cloned() {
                    let mut new_layer = old_layer.clone();
                    let locked = !old_layer.IsLocked();
                    new_layer.SetLocked(locked);
                    let patch = crate::fenst::sketch_edit::SketchPatch::LayerChangePatch(old_layer,
                                                                                         new_layer);
                    let _ = self.history.CommitPatch(&mut self.doc, patch);
                    self.canvas_state.InvalidateAll();
                    self.status_message = Some(format!("Layer #{} locked: {}", id, locked));
                }
            }
            SketchInspectorAction::ToggleLayerConstruction(id) => {
                self.tool_ctrl.ResetDraft();
                if let Some(old_layer) = self.doc.FindLayer(id).cloned() {
                    let mut new_layer = old_layer.clone();
                    let c = !old_layer.IsConstruction();
                    new_layer.SetConstruction(c);
                    let patch = crate::fenst::sketch_edit::SketchPatch::LayerChangePatch(old_layer,
                                                                                         new_layer);
                    let _ = self.history.CommitPatch(&mut self.doc, patch);
                    self.canvas_state.InvalidateAll();
                    self.status_message = Some(format!("Layer #{} construction: {}", id, c));
                }
            }
            SketchInspectorAction::FieldInput { index, value } => {
                self.inspector.SetField(index, value);
            }
            SketchInspectorAction::ApplyFieldEdits => {
                self.ApplyInspectorEdits();
            }
            SketchInspectorAction::FitAll => {
                self.FitAll();
            }
            SketchInspectorAction::ResetView => {
                self.ResetView();
            }
            SketchInspectorAction::SetPlane(plane) => {
                self.ProcessAction(SketchViewAction::SetWorkplane(plane));
            }
            SketchInspectorAction::ExtrudeDepthInput(val) => {
                self.ProcessAction(SketchViewAction::ExtrudeDepthInput(val));
            }
            SketchInspectorAction::Extrude3d => {
                if let Ok(depth) = self.ExtrudeDepth() {
                    self.ProcessAction(SketchViewAction::Extrude3d(depth));
                } else {
                    self.status_message = Some("Enter a finite, non-zero extrusion depth".into());
                }
            }
            SketchInspectorAction::View3dWireframe => {
                self.ProcessAction(SketchViewAction::View3dWireframe);
            }
            SketchInspectorAction::ClosePanel => {
                self.inspector.SetShowPanel(false);
            }
        }
        self.ReconcileSelection();
    }

    // Extrude depth
    pub fn ExtrudeDepth(&self) -> Result<f64, String>
    {
        let depth = self.inspector
                        .ExtrudeDepth()
                        .trim()
                        .parse::<f64>()
                        .map_err(|_| "Enter a numeric extrusion depth")?;
        if !depth.is_finite() || depth.abs() < 1e-6 {
            return Err("Enter a finite, non-zero extrusion depth".into());
        }
        return Ok(depth);
    }

    // Can edit entity
    pub(super) fn CanEditEntity(&mut self, id: u32) -> bool
    {
        let editable =
            self.doc
                .FindEntity(id)
                .is_some_and(|entity| {
                    SketchToolController::IsLayerEditable(&self.doc, entity.LayerId())
                });
        if !editable {
            self.status_message = Some("Select an entity on a visible, unlocked layer".into());
        }
        return editable;
    }

    // Reconcile selection
    pub(super) fn ReconcileSelection(&mut self)
    {
        let id = self.tool_ctrl.SelectedEntityId();
        if !self.doc
                .FindEntity(id)
                .is_some_and(|entity| {
                    SketchToolController::IsLayerEditable(&self.doc, entity.LayerId())
                })
        {
            self.tool_ctrl.SetSelectedEntityId(u32::MAX);
        }
        self.inspector
            .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
        if let Some(entity) = self.doc.FindEntity(self.tool_ctrl.SelectedEntityId()) {
            let angles = match entity.Primitive() {
                SketchPrimitive::Circle(_) => Some((0.0, std::f64::consts::TAU)),
                SketchPrimitive::Arc(arc) => Some((arc._StartAngle, arc._SweepAngle)),
                SketchPrimitive::Ellipse(ellipse) => {
                    Some((ellipse._StartAngle, ellipse._SweepAngle))
                }
                _ => None,
            };
            if let Some((start, sweep)) = angles {
                self._ArcStart = start.to_degrees().to_string();
                self._ArcSweep = sweep.to_degrees().to_string();
            }
        }
    }

    // Duplicate entity
    pub fn DuplicateEntity(&mut self, id: u32)
    {
        if !self.CanEditEntity(id) {
            return;
        }
        if let Some(entity) = self.doc.FindEntity(id) {
            let mut next_id = self.doc.NextEntityId();
            self.doc.Entities().Traverse(|e| {
                                   next_id = next_id.max(e.Id().saturating_add(1));
                               });
            let offset_x = 10.0;
            let offset_y = 10.0;
            let (prim, extra_points) = match entity.Primitive() {
                SketchPrimitive::Line(l) => {
                    (SketchPrimitive::Line(LineSegment::New(SketchPoint::New(l._Start._X
                                                                             + offset_x,
                                                                             l._Start._Y
                                                                             + offset_y),
                                                            SketchPoint::New(l._End._X
                                                                             + offset_x,
                                                                             l._End._Y
                                                                             + offset_y))),
                     None)
                }
                SketchPrimitive::Circle(c) => {
                    (SketchPrimitive::Circle(Circle::New(SketchPoint::New(c._Center._X
                                                                          + offset_x,
                                                                          c._Center._Y
                                                                          + offset_y),
                                                         c._Radius)),
                     None)
                }
                SketchPrimitive::Arc(a) => {
                    (SketchPrimitive::Arc(CircularArc::New(SketchPoint::New(a._Center._X
                                                                            + offset_x,
                                                                            a._Center._Y
                                                                            + offset_y),
                                                           a._Radius,
                                                           a._StartAngle,
                                                           a._SweepAngle)),
                     None)
                }
                SketchPrimitive::Ellipse(e) => {
                    (SketchPrimitive::Ellipse(Ellipse::New(SketchPoint::New(e._Center._X
                                                                            + offset_x,
                                                                            e._Center._Y
                                                                            + offset_y),
                                                           e._SemiMajor,
                                                           e._SemiMinor,
                                                           e._Rotation).WithArc(e._StartAngle,
                                                                                e._SweepAngle)),
                     None)
                }
                SketchPrimitive::Polyline(p) => {
                    let pts = self.doc.PolylinePoints(p._PointOffset, p._PointCount);
                    let offset = self.doc.PointArena().Len();
                    let mut offset_pts = crate::silo::Stash::WithCapacity(pts.Len());
                    pts.Arr()
                       .Traverse(|pt| {
                           offset_pts.Push(SketchPoint::New(pt._X + offset_x, pt._Y + offset_y));
                       });
                    let new_header = PolylineHeader::New(offset, p._PointCount, p._IsClosed);
                    (SketchPrimitive::Polyline(new_header), Some((offset, offset_pts.IntoBuff())))
                }
            };

            let dup_ent =
                SketchEntity::New(next_id, prim).WithLayer(entity.LayerId())
                                                .WithGroup(entity.GroupId())
                                                .WithConstruction(entity.IsConstruction());

            let mut builder = SketchPatchBuilder::New();
            if let Some((offset, pts_buff)) = extra_points {
                builder.AppendPoints(offset, pts_buff.Arr());
            }
            builder.AddEntity(dup_ent);
            let patch = builder.Build();
            if let Err(e) = self.history.CommitPatch(&mut self.doc, patch) {
                self.status_message = Some(e);
            } else {
                self.status_message = Some(format!("Duplicated entity #{} -> #{}", id, next_id));
                self.tool_ctrl.SetSelectedEntityId(next_id);
                self.inspector.ResetSync();
                self.inspector.SyncFromDocument(&self.doc, next_id);
                self.canvas_state.InvalidateGeometry();
            }
        }
    }

    // Parse primitive from fields
    pub(super) fn ParsePrimitiveFromFields(&self, entity: &SketchEntity) -> Result<SketchPrimitive, String>
    {
        let parse_f64 = |val: &str, field_name: &str| -> Result<f64, String> {
            val.trim()
               .parse::<f64>()
               .map_err(|_| format!("Invalid numeric value for {}", field_name))
        };
        let preserveAngle = |degrees: f64, original: f64| {
            if degrees == original.to_degrees() {
                original
            } else {
                degrees.to_radians()
            }
        };

        match entity.Primitive() {
            SketchPrimitive::Line(_) => {
                let x0 = parse_f64(self.inspector.Field(0), "Start X")?;
                let y0 = parse_f64(self.inspector.Field(1), "Start Y")?;
                let x1 = parse_f64(self.inspector.Field(2), "End X")?;
                let y1 = parse_f64(self.inspector.Field(3), "End Y")?;
                let p0 = SketchPoint::New(x0, y0);
                let p1 = SketchPoint::New(x1, y1);
                if !p0.IsFinite() || !p1.IsFinite() {
                    return Err("Line endpoints must be finite numbers".into());
                }
                if p0.DistanceSqTo(p1) < 1e-12 {
                    return Err("Line segment length must be positive".into());
                }
                Ok(SketchPrimitive::Line(LineSegment::New(p0, p1)))
            }
            SketchPrimitive::Circle(_) => {
                let cx = parse_f64(self.inspector.Field(0), "Center X")?;
                let cy = parse_f64(self.inspector.Field(1), "Center Y")?;
                let r = parse_f64(self.inspector.Field(2), "Radius")?;
                let c = SketchPoint::New(cx, cy);
                if !c.IsFinite() || !r.is_finite() || r <= 1e-9 {
                    return Err("Circle radius must be strictly positive".into());
                }
                Ok(SketchPrimitive::Circle(Circle::New(c, r)))
            }
            SketchPrimitive::Arc(original) => {
                let cx = parse_f64(self.inspector.Field(0), "Center X")?;
                let cy = parse_f64(self.inspector.Field(1), "Center Y")?;
                let r = parse_f64(self.inspector.Field(2), "Radius")?;
                let start_deg = parse_f64(self.inspector.Field(3), "Start Angle")?;
                let sweep_deg = parse_f64(self.inspector.Field(4), "Sweep Angle")?;
                let c = SketchPoint::New(cx, cy);
                if !c.IsFinite() || !r.is_finite() || r <= 1e-9 {
                    return Err("Arc radius must be strictly positive".into());
                }
                if !start_deg.is_finite()
                   || !sweep_deg.is_finite()
                   || sweep_deg.abs() <= 1e-7
                   || sweep_deg.abs() > 360.0
                {
                    return Err("Arc sweep must be between -360 and 360 degrees (non-zero)".into());
                }
                Ok(SketchPrimitive::Arc(CircularArc::New(c,
                                                         r,
                                                         preserveAngle(start_deg,
                                                                       original._StartAngle),
                                                         preserveAngle(sweep_deg,
                                                                       original._SweepAngle))))
            }
            SketchPrimitive::Ellipse(original) => {
                let cx = parse_f64(self.inspector.Field(0), "Center X")?;
                let cy = parse_f64(self.inspector.Field(1), "Center Y")?;
                let a = parse_f64(self.inspector.Field(2), "Semi-Major")?;
                let b = parse_f64(self.inspector.Field(3), "Semi-Minor")?;
                let rot_deg = parse_f64(self.inspector.Field(4), "Rotation")?;
                let start_deg = parse_f64(self.inspector.Field(5), "Start Angle")?;
                let sweep_deg = parse_f64(self.inspector.Field(6), "Sweep Angle")?;
                let c = SketchPoint::New(cx, cy);
                if !c.IsFinite() || !a.is_finite() || !b.is_finite() || a <= 1e-9 || b <= 1e-9 {
                    return Err("Ellipse axes must be strictly positive".into());
                }
                if !rot_deg.is_finite()
                   || !start_deg.is_finite()
                   || !sweep_deg.is_finite()
                   || sweep_deg.abs() <= 1e-7
                   || sweep_deg.abs() > 360.0
                {
                    return Err("Sweep angle must be between -360 and 360 degrees (non-zero)".into());
                }
                Ok(SketchPrimitive::Ellipse(
                    Ellipse::New(c, a, b, preserveAngle(rot_deg, original._Rotation))
                        .WithArc(preserveAngle(start_deg, original._StartAngle), preserveAngle(sweep_deg, original._SweepAngle)),
                ))
            }
            SketchPrimitive::Polyline(p) => Ok(SketchPrimitive::Polyline(*p)),
        }
    }

    // Apply inspector edits
    pub fn ApplyInspectorEdits(&mut self)
    {
        let sel_id = self.tool_ctrl.SelectedEntityId();
        if !self.CanEditEntity(sel_id) {
            return;
        }
        let entity = match self.doc.FindEntity(sel_id) {
            Some(e) => e.clone(),
            None => {
                self.status_message = Some("No entity selected to apply edits to".into());
                return;
            }
        };

        match self.ParsePrimitiveFromFields(&entity) {
            Ok(prim) => {
                if prim == *entity.Primitive() {
                    self.status_message = Some("No property changes detected".into());
                    return;
                }
                let mut updated = entity.clone();
                updated.SetPrimitive(prim);
                let mut builder = SketchPatchBuilder::New();
                builder.ReplaceEntity(entity, updated);
                let patch = builder.Build();
                if let Err(e) = self.history.CommitPatch(&mut self.doc, patch) {
                    self.status_message = Some(e);
                } else {
                    self.status_message = Some("Properties updated successfully".into());
                }
                self.tool_ctrl.ResetDraft();
                self.canvas_state.InvalidateGeometry();
                self.inspector.ResetSync();
                self.inspector.SyncFromDocument(&self.doc, sel_id);
            }
            Err(e) => {
                self.status_message = Some(e);
            }
        }
    }

    pub fn RequestedPath(&self) -> PathBuf { return PathBuf::from(self._PathInput.trim()); }

    // Request save
    pub(super) fn RequestSave(&mut self, path: PathBuf)
    {
        if path.exists() && self.path.as_ref() != Some(&path) {
            self._OverwritePath = Some(path);
            return;
        }
        self.SaveReporting(path);
    }

    // Save reporting
    pub(super) fn SaveReporting(&mut self, path: PathBuf) { self.pending_save = Some(path); }

    // Capture an owned sketch snapshot for background document operations
    pub fn Snapshot(&self) -> crate::fascia::sketch_job::SketchDocumentSnapshot
    {
        crate::fascia::sketch_job::SketchDocumentSnapshot::New(&self.doc,
                                                               self._FileMetadata.as_ref(),
                                                               self.path.clone(),
                                                               self.title.clone())
    }

    // Begin job
    pub fn BeginJob(
        &mut self)
        -> (u64,
            Arc<std::sync::atomic::AtomicBool>,
            crate::fascia::sketch_job::SketchDocumentSnapshot)
    {
        let     ( generation, token) = self.BeginRequest();
        ( generation, token, self.Snapshot())
    }

    // Invalidate older worker replies without taking a copy of the sketch.
    pub(crate) fn  BeginRequest( &mut self) -> ( u64, Arc< std::sync::atomic::AtomicBool>)
    {
        self.job_generation += 1;
        self.job_cancellation
            .store(true, std::sync::atomic::Ordering::Release);
        let cancellation = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.job_cancellation = cancellation.clone();
        ( self.job_generation, cancellation)
    }

    // Take pending save
    pub fn TakePendingSave(&mut self) -> Option<PathBuf> { self.pending_save.take() }

    // Apply saved outcome
    pub fn ApplySavedOutcome(&mut self, saved_path: PathBuf, saved_revision: u64,
                             metadata: FluxValue)
    {
        let     point = self.history.CaptureSavePoint(saved_revision);
        self.ApplySavedSnapshot(saved_path, point, metadata);
    }

    // Apply saved snapshot
    pub(super) fn ApplySavedSnapshot(&mut self, saved_path: PathBuf, point: SketchSavePoint,
                                     metadata: FluxValue)
    {
        self._FileMetadata = Some(metadata);
        self.path = Some(saved_path.clone());
        self._PathInput = saved_path.to_string_lossy().into_owned();
        self.title = saved_path.file_name()
                               .unwrap_or_default()
                               .to_string_lossy()
                               .into_owned();
        self.history.MarkSavePoint(point, self.doc.Revision());
        self.status_message = Some(format!("Saved revision {} to {}", point.Revision(), saved_path.display()));
    }

    // Apply arc
    pub(super) fn ApplyArc(&mut self) -> Result<(), String>
    {
        if !self.CanEditEntity(self.tool_ctrl.SelectedEntityId()) {
            return Err("Select a curve on a visible, unlocked layer".into());
        }
        let start: f64 = self._ArcStart
                             .trim()
                             .parse()
                             .map_err(|_| "Enter a numeric start angle")?;
        let sweep: f64 = self._ArcSweep
                             .trim()
                             .parse()
                             .map_err(|_| "Enter a numeric sweep angle")?;
        if !start.is_finite() || !sweep.is_finite() || sweep.abs() <= 1e-7 || sweep.abs() > 360.0 {
            return Err("Sweep must be between -360 and 360 degrees, excluding zero".into());
        }
        let entity = self.doc
                         .FindEntity(self.tool_ctrl.SelectedEntityId())
                         .ok_or("Select a circle, arc, or ellipse first")?
                         .clone();
        let primitive = match *entity.Primitive() {
            SketchPrimitive::Ellipse(ellipse) => {
                SketchPrimitive::Ellipse(ellipse.WithArc(start.to_radians(), sweep.to_radians()))
            }
            SketchPrimitive::Circle(circle) => {
                if sweep.abs() == 360.0 {
                    SketchPrimitive::Circle(circle)
                } else {
                    SketchPrimitive::Arc(CircularArc::New(circle._Center,
                                                          circle._Radius,
                                                          start.to_radians(),
                                                          sweep.to_radians()))
                }
            }
            SketchPrimitive::Arc(arc) => {
                if sweep.abs() == 360.0 {
                    SketchPrimitive::Circle(Circle::New(arc._Center, arc._Radius))
                } else {
                    SketchPrimitive::Arc(CircularArc::New(arc._Center,
                                                          arc._Radius,
                                                          start.to_radians(),
                                                          sweep.to_radians()))
                }
            }
            _ => return Err("Arc angles apply to a circle, arc, or ellipse".into()),
        };
        if primitive == *entity.Primitive() {
            return Ok(());
        }
        let mut updated = entity.clone();
        updated.SetPrimitive(primitive);
        let mut builder = SketchPatchBuilder::New();
        builder.ReplaceEntity(entity, updated);
        self.history.CommitPatch(&mut self.doc, builder.Build())?;
        self.tool_ctrl.ResetDraft();
        self.canvas_state.InvalidateGeometry();
        self.inspector.ResetSync();
        self.inspector
            .SyncFromDocument(&self.doc, self.tool_ctrl.SelectedEntityId());
        self.status_message = Some("Arc angles applied (degrees)".into());
        return Ok(());
    }
}

