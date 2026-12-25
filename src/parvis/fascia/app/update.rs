// app/update.rs ---------------------------------------------------------------------------------
//! Central `AppState::update` message router for workbench UI, jobs, and background completions.

use super::*;
use super::math_examples::{MathPlot, PLOT_2D_EXAMPLE_URI};
use super::view::run_workspace_search;
pub use crate::fascia::document::TabDocument;
use crate::fascia::examples::ExampleCompletion;
use crate::fascia::examples_workspace::{
    DetailViewMode, EXAMPLE_RUN_LINK_PREFIX, EXAMPLE_SEARCH_ID, ExamplesWorkspaceAction,
};
use crate::fascia::explorer::is_text_file;
use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState};
use crate::fascia::output::{JobId, MathJobKind, MathJobSource, SketchOrigin, WAVEFORM_JOB_LINK_PREFIX};
use crate::fascia::popups::{
    PALETTE_QUERY_ID, QuickOpenEntry,
};
use crate::fascia::sketch_view::{ RoadAction, SketchViewAction };
use crate::fascia::{
    ActivityTab, Cask2dAction, Cask2dViewerState, CommandId, ExplorerAction, FasciaTheme, HeistUiEvent, MenuAction, Plot2dState, PopupAction, PopupMode,
    ShellAction, TabBarAction, TabKind,
    ToastLevel, WaveformState,
};
use crate::fenst::fresco_resource::{FRESCO_EXAMPLE_TITLE, FRESCO_EXAMPLE_URI, OpenFrescoExample};
use crate::fenst::rube_resource::{DADDA_EXAMPLE_URI, DADDA_STIMULUS, DaddaRunError, IsRubeExampleUri};
use crate::fenst::waveform::ParseWaveform;
use crate::silo::IArr;
use iced::widget::text_editor;
use iced::Task;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState
{
    pub fn update(&mut self, message: AppMessage) -> Task<AppMessage>
    {
        if self._ClosePrompt.is_some()
           && !matches!(message,
                        AppMessage::ResolveSketchClose(_)
                        | AppMessage::GeometryPrepared(..)
                        | AppMessage::SketchJobCompleted { .. }
                        | AppMessage::PythonConsoleExecuted(..)
                        | AppMessage::TrayPythonConsoleExecuted(..)
                        | AppMessage::HeistEvent(..)
                        | AppMessage::JobFinished(..))
        {
            return Task::none();
        }
        match message {
            AppMessage::HeistEvent(event) => {
                match event {
                    HeistUiEvent::Started { job_id, title } => {
                        if !self.output.GetJob(job_id).is_some_and(|job| job.status.IsTerminal()) {
                            self.status_info.message = format!("Running: {}", title);
                        }
                    }
                    HeistUiEvent::Progress { job_id, progress, stage } => {
                        self.output.UpdateJobProgress(job_id, progress, stage);
                    }
                    HeistUiEvent::Log { job_id: _, severity, channel, message } => {
                        self.output.Log(severity, channel, message);
                    }
                    HeistUiEvent::Finished { job_id } => {
                        if self.HasSketchSave(job_id) {
                            return self.CompleteSketchSave(job_id, Err("Save worker finished without a result".into()));
                        } else if self.output.GetJob( job_id).is_some_and( |job| job.sketch.is_some() && !job.status.IsTerminal()) {
                            self.output.FailJob( job_id, "Sketch worker finished without a result");
                        } else if self.output.GetJob(job_id).is_some_and(|job| job.math.is_some() && !job.status.IsTerminal()) {
                            self.RetireMathJob(job_id);
                            self.output.FailJob(job_id, "Math worker finished without a result");
                        } else if self.output.GetJob(job_id).is_some_and(|job| job.dadda.is_some()) {
                            self.CompleteDaddaRecording(job_id,
                                Err(DaddaRunError::Failed("Dadda worker finished without a recording".into())));
                        } else {
                            self.output.CompleteJob(job_id, "Done", None);
                        }
                        self.popups.PruneExpiredToasts();
                    }
                    HeistUiEvent::SketchSaved { job_id, result } => {
                        return self.CompleteSketchSave(job_id, result);
                    }
                    HeistUiEvent::SketchCompleted {
                        job_id, tab_id, generation, snapshot_rev, cancellation, timing, outcome,
                    } => {
                        let     source = SketchOrigin { tab: tab_id, generation, revision: snapshot_rev };
                        if self.output.AcceptSketchResult( job_id, source, timing) {
                            self.CompleteSketchJob( Some( job_id), source, &cancellation, outcome);
                        }
                    }
                    HeistUiEvent::PythonCompleted { tab_id, result } => {
                        self.CompletePythonConsole(tab_id, result);
                    }
                    HeistUiEvent::SearchCompleted { query, hits, cancelled } => {
                        if !cancelled && query == self.search_query {
                            self.search_hits = hits;
                        }
                        self.search_running = false;
                    }
                    HeistUiEvent::ExampleCompleted { run_id, job_id, completion } => {
                        let palette = self.palette();
                        if self.examples_ws.runs.get(&run_id).is_some_and(|run| run.job_id == job_id)
                            && self.examples_ws.CompleteRun(run_id, completion, &palette)
                            && let Some(rec) = self.examples_ws.runs.get(&run_id)
                        {
                            match &rec.status {
                                crate::fascia::examples_workspace::ExampleRunStatus::Passed => {
                                    let link = format!("{EXAMPLE_RUN_LINK_PREFIX}{run_id}");
                                    let preview_dump = rec.nodes.first().and_then(|n| n.preview.clone());
                                    self.output.CompleteJob(job_id, format!("Passed {}", rec.uri), Some(link));
                                    if let Some(preview) = preview_dump {
                                        self.output.Log(crate::fascia::DiagnosticSeverity::Info, rec.title.clone(), preview);
                                    }
                                    self.popups.PushToast(ToastLevel::Success, format!("Passed: {}", rec.title), None);
                                    let view = match rec.uri.as_str() {
                                        PLOT_2D_EXAMPLE_URI => Some(DetailViewMode::Plot2d),
                                        PLOT_3D_EXAMPLE_URI => Some(DetailViewMode::Plot3d),
                                        _ => None,
                                    };
                                    let is_rube = IsRubeExampleUri(&rec.uri);
                                    if let Some(view) = view {
                                        self.SwitchExampleView(run_id, view);
                                    }
                                    self.SyncActiveExampleSchematic();
                                    if is_rube {
                                        self.LaunchRubeRecording(Some(run_id), 1);
                                    }
                                }
                                crate::fascia::examples_workspace::ExampleRunStatus::Failed(err) => {
                                    self.output.FailJob(job_id, err.clone());
                                    self.popups.PushToast(ToastLevel::Error, format!("Failed: {}", rec.title), Some(err.clone()));
                                }
                                _ => {}
                            }
                        }
                    }
                    HeistUiEvent::DaddaRecorded { job_id, result } => {
                        self.CompleteDaddaRecording(job_id, result);
                    }
                    HeistUiEvent::FrescoEvalCompleted { tab_id, job_id, response } => {
                        let outcome = self._Documents.FrescoMut(tab_id)
                            .and_then(|viewer| viewer.AcceptEvalCompletion(job_id, &response));
                        if let Some(res) = outcome {
                            match res {
                                Ok(val) => {
                                    self.output.CompleteJob(job_id, format!("Evaluated = {val}"), None);
                                    self.status_info.message = format!("Evaluated = {val}");
                                }
                                Err(err) => {
                                    self.output.FailJob(job_id, err.clone());
                                    self.status_info.message = format!("Evaluation failed: {err}");
                                }
                            }
                        }
                    }
                    HeistUiEvent::FrescoPlot2dCompleted { job_id, title, x_min, x_max, result } => {
                        let Some(source) = self.MathPlotDestination(job_id, MathJobKind::Plot2d) else {
                            return Task::none();
                        };
                        match result {
                            Ok(series) => {
                                let plot = Plot2dState::New(title.clone(), series, x_min, x_max);
                                if let MathJobSource::ExampleRun(runId) = source {
                                    self.examples_ws.runs.get_mut(&runId).unwrap().plot_2d = Some(plot);
                                } else {
                                    let (_, _, plotId) = self.tab_manager.OpenPlot2d(title.clone());
                                    self._Documents.InsertPlot2d(plotId, plot);
                                    self.update_status_for_active_tab();
                                }
                                self.output.CompleteJob(job_id, format!("2D Plot ready: {title}"), None);
                            }
                            Err(err) => {
                                self.output.FailJob(job_id, err.clone());
                                self.popups.PushToast(ToastLevel::Warning, "2D Plot", Some(err));
                            }
                        }
                    }
                    HeistUiEvent::FrescoPlot3dCompleted { job_id, title, result } => {
                        let Some(source) = self.MathPlotDestination(job_id, MathJobKind::Plot3d) else {
                            return Task::none();
                        };
                        match result {
                            Ok(asset) => {
                                let mut geom_state = GeometryViewerState::default();
                                geom_state.Complete(Ok(Arc::new(asset)));
                                if let MathJobSource::ExampleRun(runId) = source {
                                    self.examples_ws.runs.get_mut(&runId).unwrap().plot_3d = Some(geom_state);
                                } else {
                                    let (_, _, geomId) = self.tab_manager.open_geometry_tab(title.clone());
                                    self._Documents.InsertGeometry(geomId, geom_state);
                                    self.update_status_for_active_tab();
                                }
                                self.output.CompleteJob(job_id, format!("3D Surface ready: {title}"), None);
                            }
                            Err(err) => {
                                self.output.FailJob(job_id, err.clone());
                                self.popups.PushToast(ToastLevel::Warning, "3D Plot", Some(err));
                            }
                        }
                    }
                }
            }
            AppMessage::CancelJob(job_id) => {
                self.CancelWorkbenchJob(job_id);
            }
            AppMessage::SearchQueryChanged(q) => {
                self.search_query = q;
                if let Some(prev) = self._SearchJobId.take() {
                    let _ = self.heist.Cancel(prev);
                    self.output.CancelJob(prev);
                }
                if self.search_query.trim().is_empty() {
                    self.search_hits.clear();
                    self.search_running = false;
                }
            }
            AppMessage::SearchSubmit => {
                let query = self.search_query.trim().to_string();
                if query.is_empty() {
                    self.search_hits.clear();
                    self.search_running = false;
                    return Task::none();
                }
                if let Some(prev) = self._SearchJobId.take() {
                    let _ = self.heist.Cancel(prev);
                    self.output.CancelJob(prev);
                }
                let root = self.explorer.root_node.path.clone();
                let job_id = self.output.StartJob(format!("Search '{}'", query), None);
                self._SearchJobId = Some(job_id);
                self.search_running = true;
                self.heist.Submit(
                    job_id,
                    crate::heist::scheduler::JobPriority::Background,
                    format!("Search '{}'", query),
                    move |token, reporter| {
                        let hits = run_workspace_search(&root, &query, token);
                        reporter.Emit(HeistUiEvent::SearchCompleted {
                            query,
                            hits,
                            cancelled: token.IsCancelled(),
                        });
                    },
                );
            }
            AppMessage::Popup(action) => {
                match action {
                    PopupAction::OpenQuickOpen => {
                        self.popups.Open(PopupMode::QuickOpen);
                        return iced::widget::operation::focus(PALETTE_QUERY_ID);
                    }
                    PopupAction::OpenCommandPalette => {
                        self.popups.Open(PopupMode::CommandPalette);
                        return iced::widget::operation::focus(PALETTE_QUERY_ID);
                    }
                    PopupAction::CloseModal => {
                        if self.popups.IsModalOpen() {
                            self.popups.CloseModal();
                            if self.tab_manager.active_tab().is_some_and(|t| t.kind == TabKind::ExamplesWorkspace)
                                && matches!(self.examples_ws.screen, crate::fascia::examples_workspace::WorkspaceScreen::Gallery)
                            {
                                return iced::widget::operation::focus(EXAMPLE_SEARCH_ID);
                            }
                        } else if self.popups.context_menu.is_some() {
                            self.popups.DismissContextMenu();
                        } else if self.tab_manager.active_tab().is_some_and(|t| t.kind == TabKind::ExamplesWorkspace)
                            && !matches!(self.examples_ws.screen, crate::fascia::examples_workspace::WorkspaceScreen::Gallery)
                        {
                            if let Some(runId) = self.examples_ws.active_run_id
                                && self.examples_ws.runs.get(&runId).is_some_and(|r| r.inspector_open)
                            {
                                return self.update(AppMessage::ExamplesWorkspace(
                                    ExamplesWorkspaceAction::CloseInspector(runId),
                                ));
                            }
                            return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::BackToGallery));
                        }
                    }
                    PopupAction::QueryChanged(q) => {
                        self.popups.query = q;
                        self.popups.selected_index = 0;
                    }
                    PopupAction::MoveSelection(delta) => {
                        if !self.popups.IsModalOpen() {
                            return Task::none();
                        }
                        let count = self.WorkbenchPaletteEntries(&self.CommandContext()).len();
                        if count > 0 {
                            let cur = self.popups.selected_index as isize;
                            let next = (cur + delta as isize).rem_euclid(count as isize) as usize;
                            self.popups.selected_index = next;
                        }
                    }
                    PopupAction::SubmitSelection => {
                        let entries = self.WorkbenchPaletteEntries(&self.CommandContext());
                        let idx = self.popups.selected_index.min(entries.len().saturating_sub(1));
                        if let Some(entry) = entries.into_iter().nth(idx) {
                            self.popups.CloseModal();
                            match entry {
                                crate::fascia::popups::QuickOpenEntry::Tab(tab_idx, _) => {
                                    return self.update(AppMessage::SelectTab(tab_idx));
                                }
                                QuickOpenEntry::Resource { uri, .. } => {
                                    return self.update(AppMessage::Popup(PopupAction::OpenResult(uri)));
                                }
                                crate::fascia::popups::QuickOpenEntry::Command(cmd, _, _, _, enabled) => {
                                    if enabled {
                                        return self.update(AppMessage::Command(cmd));
                                    }
                                }
                            }
                        } else {
                            self.popups.CloseModal();
                        }
                    }
                    PopupAction::ExecuteCommand(cmd) => {
                        self.popups.CloseModal();
                        return self.update(AppMessage::Command(cmd));
                    }
                    PopupAction::SelectTab(tab_idx) => {
                        self.popups.CloseModal();
                        return self.update(AppMessage::SelectTab(tab_idx));
                    }
                    PopupAction::OpenFile(path) => {
                        self.popups.CloseModal();
                        return self.update(AppMessage::OpenFile(path));
                    }
                    PopupAction::OpenResult(uri) => {
                        self.popups.CloseModal();
                        if uri.starts_with("example://") {
                            return self.update(AppMessage::Explorer(ExplorerAction::OpenFile(uri.into())));
                        }
                        return self.update(AppMessage::OpenOutputLink(uri));
                    }
                    PopupAction::DismissContextMenu => {
                        self.popups.DismissContextMenu();
                    }
                    PopupAction::TriggerContextAction(ctx_act) => {
                        self.popups.DismissContextMenu();
                        use crate::fascia::popups::ContextAction;
                        match ctx_act {
                            ContextAction::OpenFile(path) => return self.update(AppMessage::OpenFile(path)),
                            ContextAction::InspectPath(path) => {
                                return self.update(AppMessage::Explorer(ExplorerAction::SelectNode(path)));
                            }
                            ContextAction::RunExample(uri) => return self.update(AppMessage::RunExample(uri)),
                            ContextAction::CopyText(txt) => {
                                self.popups.PushToast(ToastLevel::Info, "Copied", Some(txt.clone()));
                                return iced::clipboard::write(txt);
                            }
                            ContextAction::SelectTab(idx) => return self.update(AppMessage::SelectTab(idx)),
                            ContextAction::CloseTab(idx) => return self.update(AppMessage::CloseTab(idx)),
                            ContextAction::CloseOtherTabs(idx) => {
                                if let Some(keep_id) = self.tab_manager.tabs().Get(idx as u32).map(|t| t.id) {
                                    return self.BeginClosing(|id| id != keep_id, false);
                                }
                            }
                            ContextAction::CloseAllTabs => return self.update(AppMessage::Command(CommandId::TAB_CLOSE_ALL)),
                            ContextAction::CancelJob(job_id) => {
                                self.CancelWorkbenchJob(job_id);
                            }
                            ContextAction::ExecuteCommand(cmd) => return self.update(AppMessage::Command(cmd)),
                        }
                    }
                    PopupAction::DismissToast(id) => {
                        self.popups.DismissToast(id);
                    }
                }
            }
            AppMessage::Shell(action) => {
                match action {
                    ShellAction::SplitterPressed(target) => {
                        self.layout.BeginDrag(target, self.cursor_pos);
                    }
                    ShellAction::SplitterDoubleClicked(target) => {
                        self.layout.ResetSplit(target);
                    }
                    ShellAction::SplitterHovered(hovered) => {
                        self.layout.hovered_splitter = hovered;
                    }
                    ShellAction::FocusPane(pane) => {
                        self.layout.focused_pane = pane;
                    }
                }
            }
            AppMessage::CursorMoved(pos) => {
                self.cursor_pos = pos;
                if self.layout.IsDragging() {
                    self.layout.UpdateDrag(pos);
                }
            }
            AppMessage::MouseButtonReleased => {
                let was_dragging = self.layout.IsDragging();
                self.layout.EndDrag();
                if was_dragging {
                    self.SavePersistedSettings();
                }
            }
            AppMessage::ExampleSchematicKey(action) => {
                if self.popups.IsModalOpen() {
                    if let Cask2dAction::SelectAdjacentNode(delta) = action {
                        return self.update(AppMessage::Popup(PopupAction::MoveSelection(delta)));
                    }
                } else if self.popups.context_menu.is_none() && let Some(runId) = self.ActiveSchematicRun() {
                    return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::Schematic(runId, action)));
                }
            }
            AppMessage::CircuitTimingKey(shortcut) => {
                if self.popups.IsModalOpen() || self.popups.context_menu.is_some() {
                    return Task::none();
                }
                if let Some(runId) = self.ActiveSchematicRun() {
                    let action = match shortcut {
                        CircuitTimingShortcut::PreviousEdge => Some(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::PreviousChange)),
                        CircuitTimingShortcut::NextEdge => Some(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::NextChange)),
                        CircuitTimingShortcut::ToggleCursor => Some(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::ToggleActiveMarker)),
                        CircuitTimingShortcut::ClearProbes => Some(ExamplesWorkspaceAction::Waveform(runId, WaveformAction::ClearProbes)),
                        CircuitTimingShortcut::RestartSim => Some(ExamplesWorkspaceAction::RestartSimulation(runId)),
                        CircuitTimingShortcut::ExtendSim => Some(ExamplesWorkspaceAction::ExtendSimulation(runId)),
                    };
                    if let Some(action) = action {
                        return self.update(AppMessage::ExamplesWorkspace(action));
                    }
                } else if let Some(tab) = self.tab_manager.active_tab()
                    && tab.kind == TabKind::VcdViewer
                {
                    let wfAction = match shortcut {
                        CircuitTimingShortcut::PreviousEdge => Some(WaveformAction::PreviousChange),
                        CircuitTimingShortcut::NextEdge => Some(WaveformAction::NextChange),
                        CircuitTimingShortcut::ToggleCursor => Some(WaveformAction::ToggleActiveMarker),
                        CircuitTimingShortcut::ClearProbes => Some(WaveformAction::ClearProbes),
                        _ => None,
                    };
                    if let Some(action) = wfAction {
                        return self.update(AppMessage::Waveform(action));
                    }
                }
            }
            AppMessage::ExamplesWorkspace(action) => {
                match action {
                    ExamplesWorkspaceAction::SearchChanged(q) => self.examples_ws.search_query = q,
                    ExamplesWorkspaceAction::SelectSuite(s) => self.examples_ws.suite_filter = s,
                    ExamplesWorkspaceAction::ClearFilters => {
                        self.examples_ws.search_query.clear();
                        self.examples_ws.suite_filter = None;
                    }
                    ExamplesWorkspaceAction::OpenDetail(idx) => {
                        self.tab_manager.OpenExamplesWorkspace();
                        self.examples_ws.screen = crate::fascia::examples_workspace::WorkspaceScreen::Detail(idx);
                        self.update_status_for_active_tab();
                        self.SyncActiveExampleSchematic();
                    }
                    ExamplesWorkspaceAction::BackToGallery => {
                        if self.ActiveSchematicRun().is_some() {
                            self.properties.Clear();
                        }
                        self.examples_ws.screen = crate::fascia::examples_workspace::WorkspaceScreen::Gallery;
                        return iced::widget::operation::focus(EXAMPLE_SEARCH_ID);
                    }
                    ExamplesWorkspaceAction::RunExample(idx) => {
                        if self.examples_ws.IsBusy() {
                            return Task::none();
                        }
                        let Some(item) = self.examples_ws.Catalog().get(idx).cloned() else {
                            return Task::none();
                        };
                        let job_id = self.output.StartJob(format!("Run {}", item.title), Some(item.uri.clone()));
                        let Some((run_id, example)) = self.examples_ws.AllocateRun(idx, job_id) else {
                            self.output.FailJob(job_id, "Could not allocate example run");
                            return Task::none();
                        };
                        self.examples_ws.SelectRun(run_id);
                        self.heist.Submit(
                            job_id,
                            crate::heist::scheduler::JobPriority::Normal,
                            format!("Example {}", item.title),
                            move |_token, reporter| {
                                let res = example.Run();
                                reporter.Emit(HeistUiEvent::ExampleCompleted {
                                    run_id,
                                    job_id,
                                    completion: ExampleCompletion::New(res),
                                });
                            },
                        );
                    }
                    ExamplesWorkspaceAction::SelectRun(run_id) => {
                        if self.examples_ws.SelectRun(run_id) {
                            self.tab_manager.OpenExamplesWorkspace();
                            self.update_status_for_active_tab();
                            self.SyncActiveExampleSchematic();
                        }
                    }
                    ExamplesWorkspaceAction::SwitchView(run_id, mode) => {
                        if mode != DetailViewMode::Schematic && self.ActiveSchematicRun() == Some(run_id) {
                            self.properties.Clear();
                        }
                        self.SwitchExampleView(run_id, mode);
                        self.SyncActiveExampleSchematic();
                    }
                    ExamplesWorkspaceAction::ToggleNode(run_id, nid) => {
                        self.examples_ws.ToggleOrExpandNode(run_id, nid);
                    }
                    ExamplesWorkspaceAction::SelectNode(run_id, nid) => {
                        self.examples_ws.SelectNode(run_id, nid);
                    }
                    ExamplesWorkspaceAction::CloseInspector(run_id) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id) {
                            rec.inspector_open = false;
                        }
                    }
                    ExamplesWorkspaceAction::ViewRunDetails(_job_id) => {
                        self.show_bottom_tray = true;
                        self.active_bottom_tab = crate::fascia::bottom_tray::BottomTab::Output;
                    }
                    ExamplesWorkspaceAction::RecordDaddaWaveform(run_id) => {
                        self.LaunchRubeRecording(Some(run_id), 1);
                    }
                    ExamplesWorkspaceAction::RestartSimulation(run_id) => {
                        self.LaunchRubeRecording(Some(run_id), 1);
                    }
                    ExamplesWorkspaceAction::ExtendSimulation(run_id) => {
                        let     next = self.examples_ws.runs.get(&run_id)
                            .map_or(1, |r| r.SimRounds().saturating_add(1));
                        self.LaunchRubeRecording(Some(run_id), next);
                    }
                    ExamplesWorkspaceAction::AdjustSplit(run_id, delta) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id) {
                            rec.AdjustSplit(delta);
                        }
                    }
                    ExamplesWorkspaceAction::Schematic(run_id, act) => {
                        let     inspect = matches!(&act, Cask2dAction::SelectNode(_) | Cask2dAction::SelectPin(_)
                            | Cask2dAction::SelectNet(_) | Cask2dAction::PushHierarchy(_) | Cask2dAction::PopHierarchy
                            | Cask2dAction::NavigateBreadcrumb(_) | Cask2dAction::SelectAdjacentNode(_)
                            | Cask2dAction::SelectAdjacentPin(_) | Cask2dAction::InspectSelection);
                        self.examples_ws.UpdateSchematic(run_id, act);
                        if inspect && self.ActiveSchematicRun() == Some(run_id)
                        {
                            self.examples_ws.InspectSchematic(run_id, &mut self.properties);
                        }
                    }
                    ExamplesWorkspaceAction::MathView(run_id, act) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id)
                            && let Some(ref mut mv) = rec.fresco
                        {
                            let revision = mv.Document().Revision();
                            let root = mv.SelectedRoot();
                            mv.Update(act);
                            let edited = revision != mv.Document().Revision();
                            let selected = root != mv.SelectedRoot();
                            if edited {
                                rec.plot_2d = None;
                                rec.plot_3d = None;
                                self.CancelMathJobs(Some(MathJobSource::ExampleRun(run_id)), None);
                            } else if selected {
                                rec.plot_3d = None;
                                self.CancelMathJobs(Some(MathJobSource::ExampleRun(run_id)), Some(MathJobKind::Plot3d));
                            }
                        }
                    }
                    ExamplesWorkspaceAction::Plot2d(run_id, act) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id)
                            && let Some(ref mut p2) = rec.plot_2d
                        {
                            p2.ProcessAction(act);
                        }
                    }
                    ExamplesWorkspaceAction::Plot3d(run_id, act) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id)
                            && let Some(ref mut p3) = rec.plot_3d
                        {
                            p3.Update(act);
                        }
                    }
                    ExamplesWorkspaceAction::Waveform(run_id, act) => {
                        if let Some(rec) = self.examples_ws.runs.get_mut(&run_id)
                        {
                            rec.UpdateWaveform(act);
                        }
                        self.examples_ws.InspectSchematic( run_id, &mut self.properties);
                    }
                }
            }
            AppMessage::NewSketch => {
                let title = "Untitled Sketch".to_string();
                let (_, _, id) = self.tab_manager.open_sketch(None, title.clone());
                self._Documents.InsertSketch(id, crate::fascia::sketch_view::SketchViewerState::New(None, title, self.palette()));
                self.update_status_for_active_tab();
                self.status_info.message = "Choose a drawing tool; set a .flx or .tflx path to save".into();
            }
            AppMessage::NewMathView => {
                let doc = crate::fenst::fresco_document::FrescoDocument::CreateExample();
                self.OpenFrescoDocument(doc);
                self.status_info.message = "Opened Math View with built-in examples".into();
            }
            AppMessage::Plot2d(tab_id, action) => {
                if let Some(plot) = self._Documents.Plot2dMut(tab_id) {
                    plot.ProcessAction(action);
                }
            }
            AppMessage::Fresco(tab_id, action) => {
                use crate::fascia::math_view::FrescoAction;
                match action {
                    FrescoAction::EvaluateSelected => {
                        self.LaunchMathEval(tab_id);
                    }
                    FrescoAction::CancelEvaluation => {
                        let job = self._Documents.FrescoMut(tab_id).and_then(|viewer| {
                            let job = viewer.ActiveEvalJobId();
                            viewer.Update(FrescoAction::CancelEvaluation);
                            return job;
                        });
                        if let Some(jobId) = job {
                            self.CancelWorkbenchJob(jobId);
                            self.status_info.message = "Math evaluation cancelled".to_string();
                        }
                    }
                    FrescoAction::Plot2d => {
                        self.LaunchMathPlot(tab_id, MathPlot::Curves);
                    }
                    FrescoAction::Plot3d => {
                        if let Some(viewer) = self.Fresco(tab_id) {
                            self.LaunchMathPlot(tab_id, MathPlot::Surface(viewer.SelectedRoot()));
                        }
                    }
                    FrescoAction::ExportDisplayText => {
                        return self.ExportMathTab(tab_id, false);
                    }
                    FrescoAction::ExportSvg => {
                        return self.ExportMathTab(tab_id, true);
                    }
                    other => {
                        let changesSelection = matches!(&other,
                            FrescoAction::SelectRoot(_) | FrescoAction::SelectOccurrence(_)
                            | FrescoAction::NextOccurrence | FrescoAction::PrevOccurrence
                            | FrescoAction::CommitScalarEdit
                            | FrescoAction::NextRoot | FrescoAction::PrevRoot);
                        let changesBinding = matches!(&other,
                            FrescoAction::SetVarBinding(..) | FrescoAction::SetBindingInput(..));
                        let invalidated = self._Documents.FrescoMut(tab_id).is_some_and(|viewer| {
                            let selection = (viewer.SelectedRoot(), viewer.SelectedOccurrenceId(),
                                             viewer.Document().Revision());
                            viewer.Update(other);
                            let changed = selection != (viewer.SelectedRoot(), viewer.SelectedOccurrenceId(),
                                                       viewer.Document().Revision());
                            if changed || changesBinding {
                                viewer.ClearEvalResult();
                                return true;
                            }
                            return false;
                        });
                        if invalidated {
                            self.CancelMathJobs(Some(MathJobSource::Document(tab_id)), None);
                        }
                        if changesSelection && self.tab_manager.active_tab().is_some_and(|tab| tab.id == tab_id) {
                            self.InspectActiveFresco();
                        }
                    }
                }
            }
            AppMessage::SketchJobCompleted {
                tab_id,
                generation,
                cancellation,
                snapshot_rev,
                outcome,
            } => {
                let     source = SketchOrigin { tab: tab_id, generation, revision: snapshot_rev };
                self.CompleteSketchJob( None, source, &cancellation, outcome);
                return Task::none();
            }
            AppMessage::RequestExit => { return self.BeginClosing(|_| true, true); }
            AppMessage::ResolveSketchClose(decision) => {
                let Some(id) = self._ClosePrompt.take() else { return Task::none(); };
                if matches!(decision, SketchCloseDecision::Cancel) {
                    self.CancelClosing();
                    return Task::none();
                }
                if matches!(decision, SketchCloseDecision::Save) {
                    self._CloseAfterSave = Some(id);
                    return self.update(AppMessage::Sketch(id, SketchViewAction::Save));
                }
                let mut index = None;
                let mut i = 0;
                self.tab_manager.tabs().Traverse(|tab| { if tab.id == id { index = Some(i); } i += 1; });
                if let Some(index) = index { self.close_tab_internal(index); }
                self._CloseQueue.Pop();
                return self.ContinueClosing();
            }
            AppMessage::Command(cmd) => {
                return self.ExecuteCommand(cmd);
            }
            AppMessage::Menu(action) => {
                if let Some(cmd) = action.ToCommand() {
                    return self.ExecuteCommand(cmd);
                }
                match action {
                    MenuAction::SelectTheme(t) => return self.update(AppMessage::SelectTheme(t)),
                    _ => return Task::none(),
                }
            }
            AppMessage::ToolBar(action) => {
                return self.ExecuteCommand(action.ToCommand());
            }
            AppMessage::SelectActivityTab(tab) => {
                if tab == ActivityTab::Settings {
                    if self.active_activity_tab == Some(ActivityTab::Settings) && self.show_sidebar {
                        self.show_sidebar = false;
                    } else {
                        self.active_activity_tab = Some(ActivityTab::Settings);
                        self.show_sidebar = true;
                        self.explorer.ensure_settings();
                        self.explorer.select_tab(crate::fascia::ExplorerTab::Settings);
                    }
                } else if tab == ActivityTab::Examples {
                    if self.active_activity_tab == Some(ActivityTab::Examples) && self.show_sidebar {
                        self.show_sidebar = false;
                    } else {
                        self.active_activity_tab = Some(ActivityTab::Examples);
                        self.show_sidebar = true;
                        self.explorer.ensure_examples();
                        self.explorer.select_tab(crate::fascia::ExplorerTab::Examples);
                    }
                } else if tab == ActivityTab::Explorer {
                    if self.active_activity_tab == Some(ActivityTab::Explorer) && self.show_sidebar
                    {
                        self.show_sidebar = false;
                    } else if self.explorer.has_visible_roots() {
                        self.active_activity_tab = Some(ActivityTab::Explorer);
                        self.show_sidebar = true;
                        self.explorer.select_tab(crate::fascia::ExplorerTab::Filesystem);
                    } else {
                        self.show_sidebar = false;
                        self.status_info.message =
                            "Enable Filesystem in the command palette to browse files".into();
                    }
                } else if self.active_activity_tab == Some(tab) && self.show_sidebar {
                    self.show_sidebar = false;
                } else {
                    self.active_activity_tab = Some(tab);
                    self.show_sidebar = true;
                }
            }
            AppMessage::Explorer(action) => {
                match action {
                    ExplorerAction::SelectTab(tab) => {
                        self.explorer.select_tab(tab);
                        self.status_info.message =
                            format!("Explorer: {} tab selected", tab.title());
                    }
                    ExplorerAction::SelectNode(path) => {
                        self.explorer.selected_path = Some(path.clone());
                        self.properties.InspectPath(&path);
                        self.status_info.message = format!("Selected {}", path.display());
                    }
                    ExplorerAction::ToggleFolder(path) => {
                        self.explorer.selected_path = Some(path.clone());
                        self.properties.InspectPath(&path);
                        self.explorer.toggle_path(&path);
                    }
                    ExplorerAction::OpenFile(path) => {
                        self.explorer.selected_path = Some(path.clone());
                        self.properties.InspectPath(&path);
                        if let Some(uri) = path.to_str()
                            && let Some(item) = self.examples_ws.Catalog().iter().find(|item| item.uri == uri)
                            && !IsRubeExampleUri(uri)
                            && uri != crate::fenst::rube_resource::LABYRINTH_AFFINE_EXAMPLE_URI
                            && !matches!(item.suite, "Rube" | "Karst")
                        {
                            return self.update(AppMessage::ExamplesWorkspace(
                                ExamplesWorkspaceAction::OpenDetail(item.catalog_index)));
                        }
                        return self.update(AppMessage::OpenFile(path));
                    }
                    ExplorerAction::SelectDrive(root) => {
                        self.explorer.set_root(root.clone());
                        self.status_info.message = format!("Root: {}", root.display());
                    }
                    ExplorerAction::Refresh => {
                        self.explorer.refresh();
                        self.status_info.message = "Explorer refreshed".to_string();
                    }
                    ExplorerAction::OpenWorkspace => {
                        return self.ExecuteCommand(CommandId::VIEW_OPEN_EXAMPLES);
                    }
                    ExplorerAction::ToggleFilesystem => {
                        self.explorer.toggle_filesystem();
                        if !self.explorer.has_visible_roots() {
                            self.show_sidebar = false;
                            self.status_info.message =
                                "Explorer collapsed (all roots hidden)".to_string();
                        } else {
                            self.status_info.message = if self.explorer.show_filesystem {
                                "Filesystem shown in Explorer".to_string()
                            } else {
                                "Filesystem hidden in Explorer".to_string()
                            };
                        }
                    }
                    ExplorerAction::ToggleSettings => {
                        self.explorer.toggle_settings();
                        if !self.explorer.has_visible_roots() {
                            self.show_sidebar = false;
                            self.status_info.message =
                                "Explorer collapsed (all roots hidden)".to_string();
                        } else {
                            self.status_info.message = if self.explorer.show_settings {
                                "Settings shown in Explorer".to_string()
                            } else {
                                "Settings hidden in Explorer".to_string()
                            };
                        }
                    }
                    ExplorerAction::SetFilter(query) => {
                        self.explorer.filter_query = query;
                    }
                    ExplorerAction::OpenCask2d(path) => {
                        self.explorer.selected_path = Some(path.clone());
                        let (_idx, is_new, id) = self.tab_manager.open_cask2d(path.clone());
                        if is_new {
                            let viewer =
                                Cask2dViewerState::NewWithPalette(path.clone(), self.palette());
                            self._Documents.InsertCask2d(id, viewer);
                        }
                        self.update_status_for_active_tab();
                        self.status_info.message =
                            format!("Opened Cask 2D view for {}", path.display());
                    }
                }
            }
            AppMessage::TabBar(action) => {
                match action {
                    TabBarAction::SelectTab(idx) => return self.update(AppMessage::SelectTab(idx)),
                    TabBarAction::CloseTab(idx) => return self.update(AppMessage::CloseTab(idx)),
                    TabBarAction::NewTab => return self.update(AppMessage::NewFile),
                    TabBarAction::CloseAll => {
                        return self.BeginClosing(|_| true, false);
                    }
                }
            }
            AppMessage::EditorAction(action) => {
                let is_edit = action.is_edit();
                if let Some(tab) = self.tab_manager.active_tab() {
                    let tab_id = tab.id;
                    if let Some(editor) = self._Documents.EditorMut(tab_id) {
                        editor.perform(action);
                        let pos = editor.cursor().position;
                        self.status_info.line = pos.line + 1;
                        self.status_info.column = pos.column + 1;
                    }
                    if is_edit {
                        self._Documents.SetEditorDirty(tab_id, true);
                        self.tab_manager.mark_active_dirty(true);
                    }
                }
            }
            AppMessage::Waveform(action) => {
                if let Some(tab) = self.tab_manager.active_tab()
                   && let Some(waveform) = self._Documents.WaveformMut(tab.id)
                {
                    waveform.Update(action);
                }
            }
            AppMessage::Geometry(id, action) => {
                if let GeometryAction::PreviewBore( face) = action {
                    if let Err( reason) = self.PreviewBore( id, face) {
                        self.status_info.message = reason;
                    }
                } else if matches!( action, GeometryAction::ApplyBore) {
                    self.status_info.message = self.ApplyBore( id).unwrap_or_else( |reason| reason);
                } else if matches!(action, GeometryAction::Refresh) {
                    let mut request = None;
                    self.tab_manager.tabs().Traverse(|tab| {
                                               if tab.id == id {
                                                   request = tab.path.clone().map(|path| {
                                                                                 (path,
                                                                            tab.kind
                                                                            == TabKind::CaskViewer)
                                                                             });
                                               }
                                           });
                    if let Some((path, isCask)) = request
                       && let Some(view) = self._Documents.GeometryMut(id)
                    {
                        let viewbox = if isCask { view.CurrentViewBox() } else { None };
                        let cancelled = view.BeginReload();
                        let replyToken = cancelled.clone();
                        let palette = if isCask { Some(self.palette()) } else { None };
                        return Task::perform(
                            crate::fascia::geometry_load::ReloadWithViewBoxAndPalette( path, cancelled, isCask, viewbox, palette),
                            move |result| AppMessage::GeometryPrepared( id, replyToken.clone(), result),
                        );
                    }
                } else if let Some(view) = self._Documents.GeometryMut(id) {
                    view.Update(action);
                }
            }
            AppMessage::GeometryPrepared(id, cancelled, result) => {
                let     skipped = match self._Documents.GeometryMut( id) {
                    None => "source tab closed",
                    Some( view) if !Arc::ptr_eq( &cancelled, &view.Cancellation()) => "newer load requested",
                    Some( _) if cancelled.load( std::sync::atomic::Ordering::Acquire) => "load cancelled",
                    Some( view) if !view.IsLoading() => "load already finished",
                    Some( view) => {
                        view.Complete( result);
                        if self.tab_manager.active_tab().is_some_and( |tab| tab.id == id) {
                            self.status_info.message = view.Error().or_else( || view.ReloadError())
                                .unwrap_or( "Geometry ready").to_string();
                        }
                        return Task::none();
                    }
                };
                self.output.Log( crate::fascia::DiagnosticSeverity::Info, "Geometry",
                                 format!( "Skipped import for tab {}: {skipped}", id.0));
            }
            AppMessage::Cask2d(id, action) => {
                match action {
                    Cask2dAction::OpenFile(path) => {
                        return self.update(AppMessage::OpenFile(path));
                    }
                    Cask2dAction::ToggleTheme => {
                        return self.update(AppMessage::ToggleTheme);
                    }
                    _ => {
                        if let Some(viewer) = self._Documents.Cask2dMut(id) {
                            viewer.Update(action);
                        }
                        if !self.properties.IsPinned()
                            && let Some(viewer) = self._Documents.Cask2d(id)
                        {
                            if let Some(pin) = viewer.SelectedPin() {
                                let dir = match pin.Direction() {
                                    crate::fenst::PortDirection::In => "InPort (West)",
                                    crate::fenst::PortDirection::Out => "OutPort (East)",
                                    crate::fenst::PortDirection::InOut => "InOutPort",
                                };
                                self.properties.InspectCustom(
                                    "Circuit Pin",
                                    format!("{}::{}", pin.ModuleName(), pin.PortName()),
                                    vec![
                                        ("Module".to_string(), pin.ModuleName().to_string()),
                                        ("Port".to_string(), pin.PortName().to_string()),
                                        ("Direction".to_string(), dir.to_string()),
                                        ("Net".to_string(), pin.NetName().to_string()),
                                    ],
                                );
                            } else if let Some(net) = viewer.SelectedNet() {
                                self.properties.InspectCustom(
                                    "Circuit Net",
                                    format!("net://{}", net),
                                    vec![
                                        ("Net Name".to_string(), net.to_string()),
                                        ("Kind".to_string(), "Interconnect Wire".to_string()),
                                    ],
                                );
                            } else if let Some(node) = viewer.SelectedNode() {
                                let (port_count, net_count) = viewer.layout.as_ref().map_or((0, 0), |layout| {
                                    let mut ports = 0u32;
                                    let mut nets = Vec::<&str>::new();
                                    for p in layout.Pins() {
                                        if p.ModuleName() == node.Name() {
                                            ports += 1;
                                            let net = p.NetName();
                                            if !net.is_empty() {
                                                nets.push(net);
                                            }
                                        }
                                    }
                                    nets.sort_unstable();
                                    nets.dedup();
                                    (ports, nets.len() as u32)
                                });
                                self.properties.InspectCircuit(
                                    node.Name(),
                                    node.Path(),
                                    port_count,
                                    node.ChildrenIndices().len() as u32,
                                    net_count,
                                );
                            }
                        }
                    }
                }
            }
            AppMessage::Sketch( id, SketchViewAction::Road( action @ ( RoadAction::Save | RoadAction::Load))) => {
                if let Some( view) = self._Documents.SketchMut( id)
                    && let Some( job) = view.PrepareRecording( &action)
                {
                    let     ( generation, token) = view.BeginRequest();
                    let     source = crate::fascia::output::SketchOrigin { tab: id, generation, revision: view.doc.Revision() };
                    let     title = job.Title();
                    let     jobId = self.output.StartSketchJob( title.clone(), source);
                    crate::fascia::sketch_job::SubmitSketchWork( &self.heist, jobId, source, title, token, move |_| job.Run());
                }
            }
            AppMessage::Sketch(id, action) => {
                if matches!(action, SketchViewAction::Restore | SketchViewAction::ConfirmRestore)
                    && self.SketchSaveInFlight(id)
                {
                    self.status_info.message = "Wait for the current save before restoring the sketch".into();
                    return Task::none();
                }
                if matches!(action, SketchViewAction::CancelOverwrite) && self._CloseAfterSave == Some(id) {
                    self.CancelClosing();
                    self.status_info.message = "Save cancelled. Sketch remains open.".into();
                }
                if matches!(action, crate::fascia::sketch_view::SketchViewAction::OpenPath)
                    && let Some(viewer) = self._Documents.Sketch(id) {
                        return self.update(AppMessage::OpenFile(viewer.RequestedPath()));
                }
                if (matches!(action, crate::fascia::sketch_view::SketchViewAction::View3dWireframe)
                    || matches!(action, crate::fascia::sketch_view::SketchViewAction::InspectorAction(
                        crate::fascia::sketch_inspector::SketchInspectorAction::View3dWireframe
                    )))
                {
                    self.LaunchSketchJob(id, crate::fascia::sketch_job::SketchJobKind::Wireframe);
                    return Task::none();
                }

                let extrude_req = match &action {
                    crate::fascia::sketch_view::SketchViewAction::Extrude3d(d) => Some(*d),
                    crate::fascia::sketch_view::SketchViewAction::InspectorAction(
                        crate::fascia::sketch_inspector::SketchInspectorAction::Extrude3d
                    ) => {
                        if let Some(viewer) = self._Documents.SketchMut(id) {
                            match viewer.ExtrudeDepth() {
                                Ok(depth) => Some(depth),
                                Err(error) => {
                                    viewer.status_message = Some(error.clone());
                                    self.status_info.message = error;
                                    return Task::none();
                                }
                            }
                        } else { None }
                    }
                    _ => None,
                };

                if let Some(depth) = extrude_req {
                    self.LaunchSketchJob(id, crate::fascia::sketch_job::SketchJobKind::Extrude(depth));
                    return Task::none();
                }

                if let crate::fascia::sketch_view::SketchViewAction::Revolve3d { axis, angle_deg } = action {
                    self.LaunchSketchJob(id, crate::fascia::sketch_job::SketchJobKind::Revolve { axis, angle_deg });
                    return Task::none();
                }

                if matches!(action, crate::fascia::sketch_view::SketchViewAction::ExportSvg) {
                    let svg_path = self._Documents.Sketch(id).and_then(|v| v.path.as_ref().map(|p| p.with_extension("svg")));
                    if let Some(svg_path) = svg_path {
                        self.LaunchSketchJob(id, crate::fascia::sketch_job::SketchJobKind::ExportSvg(svg_path));
                    } else if let Some(viewer) = self._Documents.SketchMut(id) {
                        viewer.status_message = Some("Save the sketch before exporting SVG".into());
                    }
                    return Task::none();
                }

                if let Some(viewer) = self._Documents.SketchMut(id) {
                    viewer.ProcessAction(action);
                    if let Some(save_path) = viewer.TakePendingSave() {
                        self.LaunchSketchSave(id, save_path);
                        return Task::none();
                    }
                    let is_dirty = viewer.IsDirty();
                    let mut found_idx = None;
                    let mut idx = 0u32;
                    self.tab_manager.tabs().Traverse(|tab| {
                        if tab.id == id {
                            found_idx = Some(idx);
                        }
                        idx += 1;
                    });
                    if let Some(i) = found_idx {
                        self.tab_manager.mark_dirty(i as usize, is_dirty);
                        if let Some(tab) = self.tab_manager.active_tab_mut() && tab.id == id {
                            tab.path = viewer.path.clone(); tab.title = viewer.title.clone();
                        }
                    }
                }
            }
            AppMessage::OpenFile(path) => {
                let path_str = path.to_string_lossy();
                if (IsRubeExampleUri(path_str.as_ref()) || path_str.as_ref() == crate::fenst::rube_resource::LABYRINTH_AFFINE_EXAMPLE_URI)
                    && let Some(item) = self.examples_ws.Catalog().iter().find(|item| item.uri == path_str.as_ref())
                {
                    let idx = item.catalog_index;
                    self.tab_manager.OpenExamplesWorkspace();
                    if let Some(run) = self.examples_ws.LatestRunFor(idx) {
                        let rid = run.run_id;
                        return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SelectRun(rid)));
                    }
                    if !self.examples_ws.IsBusy() {
                        return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(idx)));
                    }
                    return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::OpenDetail(idx)));
                }
                match path_str.as_ref() {
                    PLOT_2D_EXAMPLE_URI => {
                        self.LaunchBuiltinPlot(PLOT_2D_EXAMPLE_URI, MathPlot::Curves, "2D Plot: Plot2dCurves");
                        return Task::none();
                    }
                    PLOT_3D_EXAMPLE_URI => {
                        self.LaunchBuiltinPlot(PLOT_3D_EXAMPLE_URI, MathPlot::Surface(0), "3D Surface: Plot3dSurface");
                        return Task::none();
                    }
                    _ => {}
                }
                if path_str.starts_with("example://Fleck/")
                    && let Some(ex) = crate::fenst::example::XplrExample::FindByUri(&path_str)
                    && let Ok(root) = ex.Run()
                    && let Some(asset) = root.BuildGeometryAsset()
                {
                    let title = format!("Fleck: {}", ex.name);
                    let (_, _, geom_id) = self.tab_manager.open_geometry_tab(title);
                    let mut geom_state = GeometryViewerState::default();
                    geom_state.Complete(Ok(Arc::new(asset)));
                    self._Documents.InsertGeometry(geom_id, geom_state);
                    self.update_status_for_active_tab();
                    return Task::none();
                }
                if path_str == FRESCO_EXAMPLE_URI || path_str.starts_with("example://Fresco/") {
                    let title = if path_str == FRESCO_EXAMPLE_URI {
                        FRESCO_EXAMPLE_TITLE.to_string()
                    } else {
                        path_str.trim_start_matches("example://Fresco/").to_string()
                    };
                    if let Some(doc) = OpenFrescoExample(&path_str) {
                        let (_, isNew, id) = self.tab_manager.OpenFrescoResource(path, title);
                        if isNew {
                            self._Documents.InsertFresco(id,
                                crate::fascia::math_view::FrescoViewerState::New(doc));
                        }
                        self.update_status_for_active_tab();
                        self.InspectActiveFresco();
                        return Task::none();
                    }
                }
                if let Some(theme_name) = path_str.strip_prefix("settings://theme/") {
                    let theme = match theme_name.to_lowercase().as_str() {
                        "windowsdark" => Some(FasciaTheme::WindowsDark),
                        "windowslight" => Some(FasciaTheme::WindowsLight),
                        "linuxdark" => Some(FasciaTheme::LinuxDark),
                        "linuxlight" => Some(FasciaTheme::LinuxLight),
                        "vscodedark" => Some(FasciaTheme::VsCodeDark),
                        _ => None,
                    };
                    if let Some(t) = theme {
                        return self.update(AppMessage::SelectTheme(t));
                    }
                } else if path_str == "settings://layout/Sidebar" {
                    return self.update(AppMessage::ToggleSidebar);
                } else if path_str == "settings://layout/StatusBar" {
                    return self.update(AppMessage::ToggleStatusBar);
                }
                if path_str.contains("://")
                    && let Ok((_, branch)) = crate::fenst::XplrRegistry::New().OpenRoot(&path_str)
                    && branch.Circuit().is_some()
                {
                    return self.update(AppMessage::Explorer(ExplorerAction::OpenCask2d(path)));
                }
                if path_str.starts_with("example://")
                    && (path_str == DADDA_EXAMPLE_URI
                        || path_str == FRESCO_EXAMPLE_URI
                        || crate::fenst::example::XplrExample::FindByUri(&path_str).is_some())
                {
                    return self.update(AppMessage::RunExample(path_str.to_string()));
                }
                let (idx, is_new) = self.tab_manager.open_file(path.clone());
                if is_new {
                    let tab = &self.tab_manager.tabs()[idx as u32];
                    if tab.kind == TabKind::VcdViewer {
                        let waveform = match std::fs::read_to_string(&path) {
                            Ok(content) => {
                                let ext =
                                    path.extension().and_then(|s| s.to_str()).unwrap_or("vcd");
                                ParseWaveform(ext, &content)
                                    .map(|model| WaveformState::New(model.into()))
                                    .unwrap_or_else(WaveformState::FromError)
                            }
                            Err(error) => WaveformState::FromError(error.to_string()),
                        };
                        self._Documents.InsertWaveform(tab.id, waveform);
                    } else if tab.kind == TabKind::SketchViewer {
                        let viewer = crate::fascia::sketch_view::SketchViewerState::FromFile(
                            path.clone(),
                            self.palette(),
                        );
                        let id = tab.id;
                        match viewer {
                            Ok(viewer) => { self._Documents.InsertSketch(id, viewer); }
                            Err(error) => {
                                self.close_tab_internal(idx);
                                self.status_info.message = format!("Could not open {}: {error}", path.display());
                                return Task::none();
                            }
                        }
                    } else if matches!(tab.kind, TabKind::PtsViewer | TabKind::ObjViewer) {
                        let id = tab.id;
                        let view = GeometryViewerState::default();
                        let cancelled = view.Cancellation();
                        self._Documents.InsertGeometry(id, view);
                        self.update_status_for_active_tab();
                        self.status_info.message = format!("Loading {}", path.display());
                        return Task::perform(
                            crate::fascia::geometry_load::Load( path, cancelled.clone()),
                            move |result| AppMessage::GeometryPrepared( id, cancelled.clone(), result),
                        );
                    } else {
                        let content_str =
                            if path_str.contains("://") {
                                format!("// Virtual Xplr node: {}\n", path_str)
                            } else if is_text_file(&path) {
                                std::fs::read_to_string(&path)
                                .unwrap_or_else(|e| format!("// Error reading file: {}\n", e))
                            } else {
                                format!("// Binary or unsupported file: {}\n", path.display())
                            };
                        let editor_content = text_editor::Content::with_text(&content_str);
                        self._Documents.InsertEditor(tab.id, editor_content);
                    }
                }
                self.update_status_for_active_tab();
                self.status_info.message = format!("Opened {}", path.display());
            }
            AppMessage::SaveCurrentFile => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    let tab_id = tab.id;
                    if tab.kind == TabKind::SketchViewer {
                        return self.update(AppMessage::Sketch(tab_id, crate::fascia::sketch_view::SketchViewAction::Save));
                    }
                    if let Some(path) = tab.path.clone() {
                        if let Some(editor) = self._Documents.Editor(tab_id) {
                            let text = editor.text();
                            if let Err(e) = std::fs::write(&path, text) {
                                self.status_info.message = format!("Error saving: {}", e);
                            } else {
                                self.tab_manager.mark_active_dirty(false);
                                self._Documents.SetEditorDirty(tab_id, false);
                                self.status_info.message = format!("Saved {}", path.display());
                            }
                        } else if let Some(sketch) = self._Documents.SketchMut(tab_id) {
                            if let Err(e) = sketch.SaveToFile(&path) {
                                self.status_info.message = format!("Error saving sketch: {}", e);
                            } else {
                                self.tab_manager.mark_active_dirty(false);
                                self._Documents.SetEditorDirty(tab_id, false);
                                self.status_info.message = format!("Saved {}", path.display());
                            }
                        }
                    } else {
                        self.tab_manager.mark_active_dirty(false);
                        self._Documents.SetEditorDirty(tab_id, false);
                        self.status_info.message = "Saved draft".to_string();
                    }
                }
            }
            AppMessage::NewFile => {
                self.tab_manager.open_new_file();
                if let Some(tab) = self.tab_manager.active_tab() {
                    let editor_content = text_editor::Content::with_text("// New file\n");
                    self._Documents.InsertEditor(tab.id, editor_content);
                }
                self.update_status_for_active_tab();
                self.status_info.message = "Created new file".to_string();
            }
            AppMessage::CloseActiveTab => {
                if let Some(idx) = self.tab_manager.active_index() {
                    return self.update(AppMessage::CloseTab(idx));
                }
            }
            AppMessage::CloseTab(idx) => {
                if let Some(tab) = self.tab_manager.tabs().Get(idx as u32) {
                    let     id = tab.id;
                    return self.BeginClosing(|tabId| tabId == id, false);
                }
            }
            AppMessage::SelectTab(idx) => {
                if let Some(tab) = self.tab_manager.active_tab() && let Some(sketch) = self._Documents.SketchMut(tab.id) { sketch.tool_ctrl.ResetDraft(); }
                self.tab_manager.select_tab(idx);
                self.update_status_for_active_tab();
                self.InspectActiveFresco();
                self.SyncActiveExampleSchematic();
            }
            AppMessage::ToggleSidebar => {
                if self.show_sidebar {
                    self.show_sidebar = false;
                } else if self.active_activity_tab == Some(ActivityTab::Explorer)
                          && !self.explorer.has_visible_roots()
                {
                    self.show_sidebar = false;
                    self.status_info.message =
                        "Enable Filesystem in the command palette to browse files".into();
                } else {
                    self.show_sidebar = true;
                }
                self.SavePersistedSettings();
            }
            AppMessage::ToggleStatusBar => {
                self.show_status_bar = !self.show_status_bar;
            }
            AppMessage::ResetSettings => {
                let defaults = crate::fascia::settings::WorkbenchSettings::default();
                self.ApplySettings(&defaults);
                self.SavePersistedSettings();
                self.status_info.message = "Reset workbench preferences to defaults".into();
            }
            AppMessage::SelectTheme(t) => {
                self.theme = t;
                let palette = self.palette();
                self.status_info.message = format!("Theme: {}", t.display_name());
                self.SavePersistedSettings();
                self._Documents.TraverseMut(|document| match document {
                    TabDocument::Cask2d(viewer) => viewer.SetPalette(palette),
                    TabDocument::Sketch(viewer) => {
                        viewer.palette = Some(palette);
                        viewer.dark_theme = palette.is_dark();
                        viewer.canvas_state.InvalidateAll();
                    }
                    _ => {}
                });
                self.SyncActiveExampleSchematic();
                let mut reload_tasks = Vec::new();
                self.tab_manager.tabs().Traverse(|tab| {
                    if tab.kind == TabKind::CaskViewer
                        && let Some(ref path) = tab.path
                        && let Some(view) = self._Documents.GeometryMut(tab.id)
                    {
                        let viewbox = view.CurrentViewBox();
                        let cancelled = view.BeginReload();
                        let replyToken = cancelled.clone();
                        let id = tab.id;
                        let path_clone = path.clone();
                        reload_tasks.push(Task::perform(
                            crate::fascia::geometry_load::ReloadWithViewBoxAndPalette(
                                path_clone, cancelled, true, viewbox, Some(palette),
                            ),
                            move |result| AppMessage::GeometryPrepared(id, replyToken.clone(), result),
                        ));
                    }
                });
                if !reload_tasks.is_empty() {
                    return Task::batch(reload_tasks);
                }
            }
            AppMessage::ToggleTheme => {
                let next_theme = match self.theme {
                    FasciaTheme::WindowsDark => FasciaTheme::WindowsLight,
                    FasciaTheme::WindowsLight => FasciaTheme::LinuxDark,
                    FasciaTheme::LinuxDark => FasciaTheme::LinuxLight,
                    FasciaTheme::LinuxLight => FasciaTheme::VsCodeDark,
                    FasciaTheme::VsCodeDark => FasciaTheme::WindowsDark,
                };
                return self.update(AppMessage::SelectTheme(next_theme));
            }
            AppMessage::OpenSettings => {
                self.tab_manager.open_settings();
                self.update_status_for_active_tab();
            }
            AppMessage::OpenPythonConsole => {
                return self.update(AppMessage::SelectBottomTab(
                    crate::fascia::bottom_tray::BottomTab::PythonConsole));
            }
            AppMessage::PythonConsole(id, action) => {
                return self.HandlePythonConsole(Some(id), action);
            }
            AppMessage::PythonConsoleExecuted(id, result) => {
                self.CompletePythonConsole(Some(id), result);
                return Task::none();
            }
            AppMessage::TrayPythonConsole(action) => {
                return self.HandlePythonConsole(None, action);
            }
            AppMessage::TrayPythonConsoleExecuted(result) => {
                self.CompletePythonConsole(None, result);
                return Task::none();
            }
            AppMessage::OpenOutput => {
                return self.update(AppMessage::SelectBottomTab(
                    crate::fascia::bottom_tray::BottomTab::Output));
            }
            AppMessage::OpenOutputLink(uri) => {
                if let Some(runId) = uri.strip_prefix(EXAMPLE_RUN_LINK_PREFIX) {
                    if let Ok(runId) = runId.parse::<u64>()
                        && self.examples_ws.runs.contains_key(&runId)
                    {
                        return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SelectRun(runId)));
                    }
                    self.status_info.message = "Example result is unavailable".into();
                    return Task::none();
                }
                let path = PathBuf::from(&uri);
                if uri.starts_with("waveform://") {
                    let job = uri.strip_prefix(WAVEFORM_JOB_LINK_PREFIX)
                        .and_then(|id| id.parse().ok())
                        .and_then(|id| self.output.GetJob(JobId(id)));
                    let recording = job.and_then(|job| {
                        let     dadda = job.dadda.as_ref()?;
                        return Some((job.id, dadda.run_id, dadda.recording.as_ref()?.clone()));
                    });
                    if let Some((jobId, runId, recording)) = recording {
                        if let Some(runId) = runId {
                            if let Some(run) = self.examples_ws.runs.get_mut(&runId) {
                                run.ShowRecording(jobId, recording);
                                self.properties.Clear();
                                return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::SelectRun(runId)));
                            }
                            self.status_info.message = "Recording's example run is unavailable".into();
                        } else {
                            self.OpenWaveformDocumentWithPath(format!("Waveform · job/{}", jobId.0), Some(path), recording.View());
                        }
                        return Task::none();
                    }
                    let vcd = job.and_then(|job| job.waveform.as_deref())
                        .or_else(|| {
                            self.waveform_results
                                .binary_search_by(|(k, _)| k.as_str().cmp(uri.as_str()))
                                .ok()
                                .map(|idx| self.waveform_results[idx].1.as_str())
                        });
                    let Some(vcd) = vcd else {
                        self.status_info.message = "Waveform result is unavailable".into();
                        return Task::none();
                    };
                    let (_, isNew, tab) = self.tab_manager.open_waveform(
                        format!("Waveform · {}", uri.trim_start_matches("waveform://")), Some(path));
                    if isNew {
                        let waveform = ParseWaveform("vcd", vcd)
                            .map(|model| WaveformState::New(model.into()))
                            .unwrap_or_else(WaveformState::FromError);
                        self._Documents.InsertWaveform(tab, waveform);
                    }
                    self.update_status_for_active_tab();
                    return Task::none();
                } else {
                    return self.update(AppMessage::OpenFile(path));
                }
            }
            AppMessage::RunExample(uri) => {
                if let Some(index) = self.examples_ws.Catalog().iter().find(|item| item.uri == uri)
                        .map(|item| item.catalog_index)
                {
                    self.tab_manager.OpenExamplesWorkspace();
                    self.update_status_for_active_tab();
                    return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(index)));
                }
                if uri.starts_with("example://Fresco/")
                    && (uri == FRESCO_EXAMPLE_URI
                        || crate::fenst::example::XplrExample::FindByUri(&uri).is_some())
                {
                    let id = self.output.StartJob(format!("Run {}", uri), Some(uri.clone()));
                    let uri_clone = uri.clone();
                    self.heist.Submit(
                        id,
                        crate::heist::scheduler::JobPriority::Normal,
                        format!("Run {}", uri),
                        move |_token, reporter| {
                            if uri_clone == FRESCO_EXAMPLE_URI {
                                reporter.Log(
                                    crate::fascia::output::DiagnosticSeverity::Info,
                                    "Fresco",
                                    format!("Ready: {}", uri_clone),
                                );
                            } else if let Some(ex) = crate::fenst::example::XplrExample::FindByUri(&uri_clone) {
                                match ex.Run() {
                                    Ok(_) => {
                                        reporter.Log(
                                            crate::fascia::output::DiagnosticSeverity::Info,
                                            "Fresco",
                                            format!("Verified {}::{}", ex.suite, ex.name),
                                        );
                                    }
                                    Err(err) => {
                                        reporter.Log(
                                            crate::fascia::output::DiagnosticSeverity::Error,
                                            "Fresco",
                                            format!("{} failed: {}", uri_clone, err),
                                        );
                                    }
                                }
                            }
                        },
                    );
                    if let Some(doc) = OpenFrescoExample(&uri) {
                        let title = if uri == FRESCO_EXAMPLE_URI {
                            FRESCO_EXAMPLE_TITLE.to_string()
                        } else {
                            uri.trim_start_matches("example://Fresco/").to_string()
                        };
                        let (_, isNew, tab_id) = self.tab_manager.OpenFrescoResource(PathBuf::from(&uri), title);
                        if isNew {
                            self._Documents.InsertFresco(tab_id,
                                crate::fascia::math_view::FrescoViewerState::New(doc));
                        }
                        self.update_status_for_active_tab();
                        self.InspectActiveFresco();
                    } else {
                        self.status_info.message = format!("Running {}", uri);
                    }
                    return Task::none();
                }
                if uri == DADDA_EXAMPLE_URI {
                    self.LaunchDaddaRecording(None, DADDA_STIMULUS.as_slice().into());
                    return Task::none();
                }
                let Some(ex) = crate::fenst::example::XplrExample::FindByUri(&uri) else {
                    self.status_info.message = format!("Runnable example not found: {uri}");
                    self.output.Log(crate::fascia::output::DiagnosticSeverity::Error, "Runner",
                                    self.status_info.message.clone());
                    return Task::none();
                };
                let job_id = self.output.StartJob(format!("Run {}", uri), Some(uri.clone()));
                self.output.UpdateJobProgress(job_id, 0.0, "Starting...");
                self.status_info.message = format!("Running example: {}", uri);
                let cancellation = self.output.JobCancellation(job_id).expect("Job cancellation token exists");
                return Task::perform(
                    async move {
                        if cancellation.load(std::sync::atomic::Ordering::Acquire) {
                            return Err("Cancelled before start".to_string());
                        }
                        let (suite, name) = (ex.suite, ex.name);
                        if cancellation.load(std::sync::atomic::Ordering::Acquire) {
                            return Err("Cancelled before execution".to_string());
                        }
                        match ex.Run() {
                            Ok(root) => {
                                if cancellation.load(std::sync::atomic::Ordering::Acquire) {
                                    return Err("Cancelled after execution".to_string());
                                }
                                let summary = format!("Example {}::{} passed (root: {})", suite, name, root.Name());
                                return Ok((summary, Some(uri), None));
                            }
                            Err(err) => {
                                return Err(format!("Example {}::{} failed: {}", suite, name, err));
                            }
                        }
                    },
                    move |res| AppMessage::JobFinished(job_id, res),
                );
            }
            AppMessage::JobFinished(job_id, result) => {
                if self.output.GetJob(job_id).is_none_or(|job| job.status.IsTerminal()) {
                    return Task::none();
                }
                match result {
                    Ok((summary, result_uri, waveform)) => {
                        if let (Some(uri), Some(waveform)) = (result_uri.as_ref(), waveform) {
                            match self.waveform_results.binary_search_by(|(k, _)| k.as_str().cmp(uri.as_str())) {
                                Ok(idx) => self.waveform_results[idx].1 = waveform,
                                Err(idx) => self.waveform_results.insert(idx, (uri.clone(), waveform)),
                            }
                        }
                        self.output.CompleteJob(job_id, &summary, result_uri);
                        self.status_info.message = format!("Job completed: {}", summary);
                    }
                    Err(error) => {
                        if error.starts_with("Cancelled") {
                            self.output.CancelJob(job_id);
                            self.status_info.message = format!("Job cancelled: {}", job_id);
                        } else {
                            self.output.FailJob(job_id, &error);
                            self.status_info.message = format!("Job failed: {}", error);
                        }
                    }
                }
                return Task::none();
            }
            AppMessage::ToggleBottomTray => {
                self.show_bottom_tray = !self.show_bottom_tray;
                self.status_info.message = if self.show_bottom_tray {
                    "Bottom panel shown".to_string()
                } else {
                    "Bottom panel hidden".to_string()
                };
                self.SavePersistedSettings();
                return Task::none();
            }
            AppMessage::SelectBottomTab(tab) => {
                self.active_bottom_tab = tab;
                self.show_bottom_tray = true;
                return Task::none();
            }
            AppMessage::BottomTray(action) => {
                match action {
                    crate::fascia::bottom_tray::BottomTrayAction::SelectTab(tab) => {
                        self.active_bottom_tab = tab;
                    }
                    crate::fascia::bottom_tray::BottomTrayAction::Clear => {
                        match self.active_bottom_tab {
                            crate::fascia::bottom_tray::BottomTab::Output => self.output.Clear(),
                            crate::fascia::bottom_tray::BottomTab::PythonConsole => self.console.clear(),
                        }
                    }
                    crate::fascia::bottom_tray::BottomTrayAction::Close => {
                        self.show_bottom_tray = false;
                    }
                }
                return Task::none();
            }
            AppMessage::ToggleProperties => {
                self.show_properties = !self.show_properties;
                self.status_info.message = if self.show_properties {
                    "Properties panel shown".to_string()
                } else {
                    "Properties panel hidden".to_string()
                };
                self.SavePersistedSettings();
                return Task::none();
            }
            AppMessage::Properties(action) => {
                match action {
                    crate::fascia::properties::PropertiesAction::TogglePin => {
                        self.properties.TogglePinned();
                    }
                    crate::fascia::properties::PropertiesAction::Close => {
                        self.show_properties = false;
                    }
                    crate::fascia::properties::PropertiesAction::OpenTarget(uri) => {
                        return self.update(AppMessage::OpenOutputLink(uri));
                    }
                    crate::fascia::properties::PropertiesAction::RunTarget(uri) => {
                        return self.update(AppMessage::RunExample(uri));
                    }
                    crate::fascia::properties::PropertiesAction::UseInPython(snippet) => {
                        self.console.input_changed(snippet);
                        return self.update(AppMessage::OpenPythonConsole);
                    }
                }
                return Task::none();
            }
        }
        Task::none()
    }

    // Compose the workbench's menus, activity bar, document panes, inspectors, and status controls
}
