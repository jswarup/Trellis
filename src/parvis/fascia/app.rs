// app.rs -----------------------------------------------------------------------------------------------------------------

pub use crate::fascia::document::TabDocument;
use crate::fascia::document::{DocumentStore, IWorkbenchDocument};
use crate::fascia::examples::ExampleCompletion;
use crate::fascia::examples_workspace::{
    DetailViewMode, EXAMPLE_RUN_LINK_PREFIX, EXAMPLE_SEARCH_ID, ExamplesWorkspaceAction, ExamplesWorkspaceState,
    ViewExamplesWorkspace,
};
use crate::fascia::explorer::{default_initial_dir, is_text_file};
use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState, ViewGeometry};
use crate::fascia::menubar::ViewMenubarWithContext;
use crate::fascia::output::{JobId, MathJobKind, MathJobSource, WAVEFORM_JOB_LINK_PREFIX};
use crate::fascia::plot2d::SampleFrescoPlot2dUntilCancelled;
use crate::fascia::plot3d::SampleFrescoSurface3dUntilCancelled;
use crate::fascia::popups::{
    CollectPaletteEntries, PALETTE_QUERY_ID, PALETTE_RESULT_LIMIT, QuickOpenEntry, ViewPopupEntries,
};
use crate::fascia::python_console::ConsoleExecutionResult;
use crate::fascia::sketch_view::SketchViewAction;
use crate::fascia::theme::default_code_font;
use crate::fascia::waveform::DaddaRecording;
use crate::fascia::{
    ActiveToolContext, ActivityTab, Cask2dAction, Cask2dViewerState, CommandContext, CommandId,
    CommandRegistry, ExplorerAction, ExplorerState, FasciaStyle, FasciaTheme, HeistUiEvent,
    HeistUiRuntime, MenuAction, Plot2dAction, Plot2dState, PopupAction, PopupMode, PopupState,
    PythonConsoleAction, PythonConsoleState,
    ShellAction, StatusBarInfo, TabBarAction, TabId, TabItem, TabKind, TabManager, ThemePalette,
    ToastLevel, ToolBarAction, ViewPlot2d, WaveformAction, WaveformState,
    WorkbenchLayout, view_activity_bar, view_cask2d_tab, view_contextual_toolbar,
    view_python_console, view_shell_with_layout, view_status_bar, view_tab_bar, view_top_bar,
    view_waveform,
};
use crate::fenst::fresco_document::FrescoDocument;
use crate::fenst::fresco_resource::{FRESCO_EXAMPLE_TITLE, FRESCO_EXAMPLE_URI, OpenFrescoExample};
use crate::fenst::geometry::GeometryAsset;
use crate::fenst::rube_resource::{DADDA_EXAMPLE_URI, DADDA_SETTLE_CYCLES, DADDA_STIMULUS, DaddaRunError, IsRubeExampleUri, RecordDadda, RecordRubeExample};
use crate::fenst::waveform::ParseWaveform;
use crate::fleck::sketch_edit::SketchSavePoint;
use crate::silo::{Arr, Buff, IArr, Stash};
use iced::widget::{
    Space, button, column, container, row, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Element, Length, Point, Size, Task, mouse};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

// Own the desktop workbench state, route user actions to document and view handlers,
// and apply completed background-job results to the corresponding tabs.

//-----------------------------------------------------------------------------------------------------------------------------

/// Unified message enum for the application.
#[derive(Debug, Clone)]
pub enum AppMessage
{
    Command(CommandId),
    Menu(MenuAction),
    ToolBar(ToolBarAction),
    SelectActivityTab(ActivityTab),
    Explorer(ExplorerAction),
    ExamplesWorkspace(ExamplesWorkspaceAction),
    ExampleSchematicKey(Cask2dAction),
    TabBar(TabBarAction),
    EditorAction(text_editor::Action),
    Waveform(WaveformAction),
    Geometry(TabId, GeometryAction),
    GeometryPrepared(TabId,
                     Arc<std::sync::atomic::AtomicBool>,
                     Result<Arc<GeometryAsset>, String>),
    Cask2d(TabId, Cask2dAction),
    Sketch(TabId, crate::fascia::sketch_view::SketchViewAction),
    SketchJobCompleted
    {
        tab_id:       TabId,
        generation:   u64,
        cancellation: Arc<std::sync::atomic::AtomicBool>,
        snapshot_rev: u64,
        outcome:      crate::fascia::sketch_job::SketchJobOutcome,
    },
    OpenFile(PathBuf),
    SaveCurrentFile,
    NewFile,
    NewSketch,
    NewMathView,
    Fresco(TabId, crate::fascia::math_view::FrescoAction),
    Plot2d(TabId, Plot2dAction),
    RequestExit,
    ResolveSketchClose(SketchCloseDecision),
    CloseActiveTab,
    CloseTab(usize),
    SelectTab(usize),
    ToggleSidebar,
    ToggleStatusBar,
    SelectTheme(FasciaTheme),
    ToggleTheme,
    OpenSettings,
    OpenPythonConsole,
    OpenOutput,
    OpenOutputLink(String),
    RunExample(String),
    JobFinished(crate::fascia::output::JobId, Result<(String, Option<String>, Option<String>), String>),
    ToggleBottomTray,
    SelectBottomTab(crate::fascia::bottom_tray::BottomTab),
    BottomTray(crate::fascia::bottom_tray::BottomTrayAction),
    ToggleProperties,
    Properties(crate::fascia::properties::PropertiesAction),
    PythonConsole(TabId, PythonConsoleAction),
    PythonConsoleExecuted(TabId, ConsoleExecutionResult),
    TrayPythonConsole(PythonConsoleAction),
    TrayPythonConsoleExecuted(ConsoleExecutionResult),
    HeistEvent(HeistUiEvent),
    CancelJob(crate::fascia::output::JobId),
    SearchQueryChanged(String),
    SearchSubmit,
    Shell(ShellAction),
    Popup(PopupAction),
    CursorMoved(Point),
    MouseButtonReleased,
}

//-------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum SketchCloseDecision
{
    Save,
    Discard,
    Cancel,
}

enum MathPlot
{
    Curves,
    Surface(u32),
}

/// Associates an in-flight sketch save with its tab, paths, and saved history point.
struct PendingSketchSave
{
    _Tab:    TabId,
    _Path:   PathBuf,
    _Target: PathBuf,
    _Point:  SketchSavePoint,
}

impl MathPlot
{
    fn Label(&self) -> &'static str
    {
        return match self {
            Self::Curves     => "2D Plot",
            Self::Surface(_) => "3D Surface",
        };
    }
}

const PLOT_2D_EXAMPLE_URI: &str = "example://Fresco/Plot2dCurves";
const PLOT_3D_EXAMPLE_URI: &str = "example://Fresco/Plot3dSurface";

//-------------------------------------------------------------------------------------------------

/// Owns the workbench's documents, tabs, panels, pending jobs, and event-routing state.
pub struct AppState
{
    pub theme:               FasciaTheme,
    pub show_sidebar:        bool,
    pub show_status_bar:     bool,
    pub show_bottom_tray:    bool,
    pub active_bottom_tab:   crate::fascia::bottom_tray::BottomTab,
    pub show_properties:     bool,
    pub properties:          crate::fascia::properties::PropertiesState,
    pub console:             crate::fascia::python_console::PythonConsoleState,
    pub active_activity_tab: Option<ActivityTab>,
    pub explorer:            ExplorerState,
    pub examples_ws:         ExamplesWorkspaceState,
    pub tab_manager:         TabManager,
    _Documents:              DocumentStore,
    pub output:              crate::fascia::output::OutputStore,
    pub waveform_results:    Vec<(String, String)>,
    pub status_info:         StatusBarInfo,
    pub layout:              WorkbenchLayout,
    pub popups:              PopupState,
    pub search_query:        String,
    pub search_hits:         Vec<crate::fascia::WorkspaceSearchHit>,
    pub search_running:      bool,
    _SearchJobId:            Option<crate::fascia::output::JobId>,
    pub cursor_pos:          Point,
    pub heist:               HeistUiRuntime,
    _SketchSaves:            BTreeMap<JobId, PendingSketchSave>,
    _CloseQueue:             Stash<TabId>,
    _ClosePrompt:            Option<TabId>,
    _CloseAfterSave:         Option<TabId>,
    _ExitAfterClose:         bool,
}

//-----------------------------------------------------------------------------------------------------------------------------

impl Default for AppState
{
    // Construct the default AppState
    fn default() -> Self
    {
        let initial_dir = default_initial_dir();
        let explorer = ExplorerState::new(initial_dir.clone());
        let tab_manager = TabManager::default();
        let status_info = StatusBarInfo { message: format!("Ready - {}", initial_dir.display()),
                                          ..Default::default() };
        Self { theme: FasciaTheme::default(),
               show_sidebar: true,
               show_status_bar: true,
               show_bottom_tray: false,
               active_bottom_tab: crate::fascia::bottom_tray::BottomTab::Output,
               show_properties: true,
               properties: crate::fascia::properties::PropertiesState::New(),
               console: crate::fascia::python_console::PythonConsoleState::new(),
               active_activity_tab: Some(ActivityTab::Explorer),
               explorer,
               examples_ws: ExamplesWorkspaceState::New(),
               tab_manager,
               _Documents: DocumentStore::New(),
               output: crate::fascia::output::OutputStore::New(),
               waveform_results: Vec::new(),
               status_info,
               layout: WorkbenchLayout::default(),
               popups: PopupState::New(),
               search_query: String::new(),
               search_hits: Vec::new(),
               search_running: false,
               _SearchJobId: None,
               cursor_pos: Point::ORIGIN,
               heist: HeistUiRuntime::New(),
               _SketchSaves: BTreeMap::new(), _CloseQueue: Stash::New(), _ClosePrompt: None,
               _CloseAfterSave: None, _ExitAfterClose: false }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

impl AppState
{
    // Construct AppState
    pub fn new() -> Self { Self::default() }
    pub fn palette(&self) -> ThemePalette { self.theme.palette() }
    pub fn Documents(&self) -> Arr<'_, (TabId, TabDocument)> { return self._Documents.Entries(); }

    pub fn Document(&self, id: TabId) -> Option<&TabDocument> { return self._Documents.Get(id); }

    pub fn DocumentCount(&self) -> u32 { return self._Documents.Len(); }

    /// Evaluates current UI and document state for command enablement.
    fn RunnableExampleUri(&self) -> Option<&str>
    {
        if self.tab_manager.active_tab().is_some_and(|tab| tab.kind == TabKind::ExamplesWorkspace) {
            return self.examples_ws.SelectedCatalogIndex()
                .filter(|_| !self.examples_ws.IsBusy())
                .and_then(|index| self.examples_ws.Catalog().get(index))
                .map(|entry| entry.uri.as_str());
        }
        let selected = self.explorer.selected_path.as_deref().and_then(|path| path.to_str())
            .filter(|uri| uri.starts_with("example://"));
        let active = self.tab_manager.active_tab()
            .and_then(|tab| tab.path.as_deref()).and_then(|path| path.to_str());
        return selected.or(active).filter(|uri| {
            *uri == DADDA_EXAMPLE_URI || crate::fenst::example::XplrExample::FindByUri(uri).is_some()
        });
    }

    // Collect the active tab, explorer, job, and document state for command availability
    pub fn CommandContext(&self) -> CommandContext
    {
        let active_tab = self.tab_manager.active_tab();
        let has_active_tab = active_tab.is_some();
        let is_active_tab_dirty = active_tab.map(|t| t.is_dirty).unwrap_or(false);
        let tab_count = self.tab_manager.tabs().Size();
        let (can_undo, can_redo) = if let Some(tab) = active_tab {
            if let Some(viewer) = self._Documents.Sketch(tab.id) {
                (viewer.CanUndo(), viewer.CanRedo())
            } else {
                (false, false)
            }
        } else {
            (false, false)
        };
        let can_save = if let Some(tab) = active_tab {
            tab.is_dirty && matches!(tab.kind, TabKind::FileEditor | TabKind::SketchViewer)
        } else {
            false
        };
        return CommandContext {
            has_active_tab,
            is_active_tab_dirty,
            tab_count,
            can_save,
            can_undo,
            can_redo,
            is_sidebar_visible: self.show_sidebar,
            is_status_bar_visible: self.show_status_bar,
            has_visible_roots: self.explorer.has_visible_roots(),
            has_runnable_example: self.RunnableExampleUri().is_some(),
            has_active_job: self.output.StoppableJob().is_some(),
            has_active_fresco: active_tab.is_some_and(|t| {
                t.kind == TabKind::FrescoViewer && self._Documents.Fresco(t.id).is_some()
            }),
        };
    }

    /// Dispatches a typed command through the centralized workbench dispatcher.
    pub fn ExecuteCommand(&mut self, cmd: CommandId) -> Task<AppMessage>
    {
        let ctx = self.CommandContext();
        if !CommandRegistry::IsAvailable(cmd, &ctx) {
            return Task::none();
        }
        match cmd {
            CommandId::FILE_NEW => return self.update(AppMessage::NewFile),
            CommandId::FILE_NEW_SKETCH => return self.update(AppMessage::NewSketch),
            CommandId::FILE_NEW_MATH => return self.update(AppMessage::NewMathView),
            CommandId::MATH_EVAL => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    self.LaunchMathEval(tab.id);
                }
            }
            CommandId::MATH_EXPORT_TEXT => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    return self.ExportMathTab(tab.id, false);
                }
            }
            CommandId::MATH_EXPORT_SVG => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    return self.ExportMathTab(tab.id, true);
                }
            }
            CommandId::MATH_PLOT_2D => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    return self.update(AppMessage::Fresco(tab.id, crate::fascia::math_view::FrescoAction::Plot2d));
                }
            }
            CommandId::MATH_PLOT_3D => {
                if let Some(tab) = self.tab_manager.active_tab() {
                    return self.update(AppMessage::Fresco(tab.id, crate::fascia::math_view::FrescoAction::Plot3d));
                }
            }
            CommandId::FILE_OPEN | CommandId::FOLDER_OPEN => {
                if self.explorer.has_visible_roots() {
                    self.active_activity_tab = Some(ActivityTab::Explorer);
                    self.show_sidebar = true;
                }
            }
            CommandId::FILE_SAVE => return self.update(AppMessage::SaveCurrentFile),
            CommandId::TAB_CLOSE => return self.update(AppMessage::CloseActiveTab),
            CommandId::TAB_CLOSE_ALL => {
                return self.BeginClosing(|_| true, false);
            }
            CommandId::APP_EXIT => {
                return self.update(AppMessage::RequestExit);
            }
            CommandId::EDIT_UNDO => {
                if let Some(tab) = self.tab_manager.active_tab()
                    && let Some(viewer) = self._Documents.SketchMut(tab.id)
                {
                    viewer.Undo();
                    let is_dirty = viewer.IsDirty();
                    self.tab_manager.mark_active_dirty(is_dirty);
                }
            }
            CommandId::EDIT_REDO => {
                if let Some(tab) = self.tab_manager.active_tab()
                    && let Some(viewer) = self._Documents.SketchMut(tab.id)
                {
                    viewer.Redo();
                    let is_dirty = viewer.IsDirty();
                    self.tab_manager.mark_active_dirty(is_dirty);
                }
            }
            CommandId::EDIT_CUT
            | CommandId::EDIT_COPY
            | CommandId::EDIT_PASTE
            | CommandId::EDIT_SELECT_ALL => {}
            CommandId::VIEW_TOGGLE_SIDEBAR => return self.update(AppMessage::ToggleSidebar),
            CommandId::VIEW_TOGGLE_STATUS_BAR => return self.update(AppMessage::ToggleStatusBar),
            CommandId::VIEW_TOGGLE_BOTTOM_PANEL => return self.update(AppMessage::ToggleBottomTray),
            CommandId::VIEW_TOGGLE_PROPERTIES => return self.update(AppMessage::ToggleProperties),
            CommandId::VIEW_TOGGLE_EXPLORER_FS => {
                self.explorer.toggle_filesystem();
                if self.explorer.show_filesystem {
                    self.active_activity_tab = Some(ActivityTab::Explorer);
                    self.show_sidebar = true;
                    self.status_info.message =
                        "Filesystem view enabled in Explorer".to_string();
                } else if !self.explorer.has_visible_roots() {
                    self.show_sidebar = false;
                    self.status_info.message =
                        "Explorer collapsed (all views disabled)".to_string();
                }
            }
            CommandId::VIEW_TOGGLE_EXPLORER_SETTINGS => {
                self.explorer.toggle_settings();
                if self.explorer.show_settings {
                    self.active_activity_tab = Some(ActivityTab::Explorer);
                    self.show_sidebar = true;
                    self.status_info.message =
                        "Settings view enabled in Explorer".to_string();
                } else if !self.explorer.has_visible_roots() {
                    self.show_sidebar = false;
                    self.status_info.message =
                        "Explorer collapsed (all views disabled)".to_string();
                }
            }
            CommandId::VIEW_OPEN_EXPLORER => {
                if self.explorer.has_visible_roots() {
                    self.active_activity_tab = Some(ActivityTab::Explorer);
                    self.show_sidebar = true;
                    self.explorer.ensure_valid_active_tab();
                } else {
                    self.show_sidebar = false;
                    self.status_info.message =
                        "Enable Filesystem in the command palette to browse files".into();
                }
            }
            CommandId::VIEW_OPEN_SEARCH => {
                self.active_activity_tab = Some(ActivityTab::Search);
                self.show_sidebar = true;
            }
            CommandId::VIEW_QUICK_OPEN => {
                return self.update(AppMessage::Popup(PopupAction::OpenQuickOpen));
            }
            CommandId::VIEW_OPEN_EXAMPLES => {
                self.active_activity_tab = Some(ActivityTab::Examples);
                self.show_sidebar = true;
                self.explorer.ensure_examples();
                self.explorer.select_tab(crate::fascia::ExplorerTab::Examples);
            }
            CommandId::VIEW_COMMAND_PALETTE => {
                return self.update(AppMessage::Popup(PopupAction::OpenCommandPalette));
            }
            CommandId::VIEW_OPEN_SETTINGS => {
                self.active_activity_tab = Some(ActivityTab::Settings);
                self.show_sidebar = true;
                self.explorer.ensure_settings();
                self.explorer.select_tab(crate::fascia::ExplorerTab::Settings);
            }
            CommandId::VIEW_OPEN_PYTHON_CONSOLE => {
                return self.update(AppMessage::OpenPythonConsole);
            }
            CommandId::THEME_TOGGLE => return self.update(AppMessage::ToggleTheme),
            CommandId::THEME_SELECT_WINDOWS_DARK => {
                return self.update(AppMessage::SelectTheme(FasciaTheme::WindowsDark));
            }
            CommandId::THEME_SELECT_WINDOWS_LIGHT => {
                return self.update(AppMessage::SelectTheme(FasciaTheme::WindowsLight));
            }
            CommandId::THEME_SELECT_LINUX_DARK => {
                return self.update(AppMessage::SelectTheme(FasciaTheme::LinuxDark));
            }
            CommandId::THEME_SELECT_LINUX_LIGHT => {
                return self.update(AppMessage::SelectTheme(FasciaTheme::LinuxLight));
            }
            CommandId::THEME_SELECT_VSCODE_DARK => {
                return self.update(AppMessage::SelectTheme(FasciaTheme::VsCodeDark));
            }
            CommandId::VIEW_OPEN_OUTPUT => {
                return self.update(AppMessage::OpenOutput);
            }
            CommandId::RUN_EXAMPLE => {
                if let Some(uri) = self.RunnableExampleUri()
                    && let Some(item) = self.examples_ws.Catalog().iter().find(|item| item.uri == uri)
                {
                    let index = item.catalog_index;
                    self.tab_manager.OpenExamplesWorkspace();
                    self.examples_ws.screen = crate::fascia::examples_workspace::WorkspaceScreen::Detail(index);
                    self.update_status_for_active_tab();
                    return self.update(AppMessage::ExamplesWorkspace(ExamplesWorkspaceAction::RunExample(index)));
                }
            }
            CommandId::RUN_STOP => {
                let visibleRecording = self.tab_manager.active_tab()
                    .filter(|tab| tab.kind == TabKind::ExamplesWorkspace)
                    .and_then(|_| self.examples_ws.VisibleRun())
                    .and_then(|run| run.PendingRecording());
                if let Some(id) = visibleRecording.or_else(|| self.output.StoppableJob()) {
                    self.CancelWorkbenchJob(id);
                    self.status_info.message = format!("Stop requested for {id}");
                }
            }
            CommandId::HELP_ABOUT => {
                self.status_info.message = "Fascia UI Shell v0.1.0".to_string();
            }
            CommandId::HELP_DOCUMENTATION => {
                self.status_info.message =
                    "Documentation: https://github.com/iced-rs/iced".to_string();
            }
            _ => {}
        }
        return Task::none();
    }

    /// Attaches one payload to an existing empty tab of the corresponding kind.
    pub fn SetDocument(&mut self, id: TabId, mut document: TabDocument)
                       -> Result<(), &'static str>
    {
        if self._Documents.Get(id).is_some() {
            document.CancelJobs();
            return Err("Document tab already has a payload");
        }
        let mut tab = None;
        let mut index = 0u32;
        self.tab_manager.tabs().Span(|item| {
                                   if item.id == id {
                                       tab = Some(item.kind.clone());
                                       return false;
                                   }
                                   index += 1;
                                   return true;
                               });
        let Some(kind) = tab else {
            document.CancelJobs();
            return Err("Document tab does not exist");
        };
        if !document.MatchesKind(kind) {
            document.CancelJobs();
            return Err("Document does not match tab kind");
        }
        let dirty = document.IsDirty();
        if let Some(jobId) = self.Fresco(id).and_then(|viewer| viewer.ActiveEvalJobId()) {
            self.CancelWorkbenchJob(jobId);
        }
        self._Documents.Insert(id, document);
        self.tab_manager.mark_dirty(index as usize, dirty);
        return Ok(());
    }

    // Open fresco document
    pub fn OpenFrescoDocument(&mut self, doc: crate::fenst::fresco_document::FrescoDocument)
                              -> TabId
    {
        let (_, _, id) = self.tab_manager.OpenFresco("Math View".to_string());
        self._Documents
            .InsertFresco(id, crate::fascia::math_view::FrescoViewerState::New(doc));
        self.update_status_for_active_tab();
        return id;
    }

    // Inspect active fresco
    fn InspectActiveFresco(&mut self)
    {
        if let Some(tab) = self.tab_manager.active_tab()
            && let Some(viewer) = self._Documents.Fresco(tab.id)
            && let Some(props) = crate::fenst::fresco_properties::FrescoProperties::Read(
                viewer.Document(), viewer.SelectedRoot(), viewer.SelectedOccurrence())
        {
            self.properties.InspectFrescoResource(&props, tab.path.as_deref().and_then(|p| p.to_str()));
        }
    }

    // Resolve the active example run only when its schematic is displayed
    fn  ActiveSchematicRun( &self) -> Option<u64>
    {
        let     tab = self.tab_manager.active_tab()?;
        let     run = self.examples_ws.VisibleRun()?;
        return (tab.kind == TabKind::ExamplesWorkspace && run.view_mode == DetailViewMode::Schematic)
            .then_some(run.run_id);
    }

    // Sync active example schematic
    fn  SyncActiveExampleSchematic( &mut self)
    {
        if let Some(runId) = self.ActiveSchematicRun()
        {
            self.examples_ws.SetSchematicPalette(runId, self.palette());
            self.examples_ws.InspectSchematic(runId, &mut self.properties);
        }
    }

    // Build and filter the quick-open entries available in the current context
    fn  WorkbenchPaletteEntries( &self, ctx: &CommandContext) -> Vec<QuickOpenEntry>
    {
        if self.popups.mode == PopupMode::None
        {
            return Vec::new();
        }
        let     query = self.popups.query.trim();
        let     mut entries = CollectPaletteEntries(self.popups.mode, query, self.tab_manager.tabs(), ctx);
        entries.truncate(PALETTE_RESULT_LIMIT);
        if self.popups.mode != PopupMode::QuickOpen || query.is_empty() || query.starts_with('>')
        {
            return entries;
        }
        let     needle = query.to_lowercase();
        self.examples_ws.Catalog().iter()
            .filter(|item| item.title.to_lowercase().contains(&needle) || item.uri.to_lowercase().contains(&needle))
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|item| entries.push(QuickOpenEntry::Resource {
                title: item.title.clone(),
                uri:   item.uri.clone(),
            }));
        self.examples_ws.run_order.iter().rev()
            .filter_map(|id| self.examples_ws.runs.get(id))
            .filter(|run| matches!(run.status, crate::fascia::examples_workspace::ExampleRunStatus::Passed))
            .filter_map(|run| {
                let     title = format!("Run {} · {}", run.run_id, run.title);
                return title.to_lowercase().contains(&needle).then(|| QuickOpenEntry::Resource {
                    title,
                    uri: format!("{EXAMPLE_RUN_LINK_PREFIX}{}", run.run_id),
                });
            })
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|entry| entries.push(entry));
        let     jobs: &[_] = self.output.Jobs().into();
        jobs.iter().rev()
            .filter(|job| job.dadda.as_ref().is_some_and(|dadda| dadda.recording.is_some()))
            .filter_map(|job| {
                let     title = format!("Recording {} · Dadda multiplier", job.id.0);
                let     uri = format!("{WAVEFORM_JOB_LINK_PREFIX}{}", job.id.0);
                return (title.to_lowercase().contains(&needle) || uri.contains(&needle))
                    .then_some(QuickOpenEntry::Resource { title, uri });
            })
            .take(PALETTE_RESULT_LIMIT - entries.len())
            .for_each(|entry| entries.push(entry));
        return entries;
    }

    // Open waveform document with path
    pub fn OpenWaveformDocumentWithPath(
        &mut self,
        title: String,
        path: Option<PathBuf>,
        waveform: WaveformState,
    ) -> TabId
    {
        let (_, is_new, id) = self.tab_manager.open_waveform(title, path);
        if is_new {
            self._Documents.InsertWaveform(id, waveform);
        }
        self.update_status_for_active_tab();
        return id;
    }

    // Open waveform document
    pub fn OpenWaveformDocument(&mut self, title: String, waveform: WaveformState) -> TabId
    {
        return self.OpenWaveformDocumentWithPath(title, None, waveform);
    }

    /// Simulates a 4x4 structural Dadda multiplier on explicit stimulus vectors and captures real VCD transitions.
    pub fn SimulateDaddaMult(stimulus: &[(u8, u8)]) -> String
    {
        use crate::atrium::rube::dadda::DaddaMult4x4;
        use crate::atrium::rube::engine::SimEngine;
        use crate::atrium::rube::layout::Layout;

        let mut layout = Layout::New();
        let mult = DaddaMult4x4::New(&mut layout, "Dadda4x4");
        layout.Freeze();
        let mut engine = SimEngine::Create(&layout);

        let mut vcd = String::from(
            "$version Trellis Rube Engine $end\n\
             $timescale 1ns $end\n\
             $scope module Dadda4x4 $end\n\
             $var wire 1 ! clk $end\n\
             $var wire 4 \" a $end\n\
             $var wire 4 # b $end\n\
             $var wire 8 % prod $end\n\
             $upscope $end\n\
             $enddefinitions $end\n"
        );

        let mut time = 0;
        let mut clk = 0;
        for (idx, &(a, b)) in stimulus.iter().enumerate() {
            mult.SetA(&mut engine, a);
            mult.SetB(&mut engine, b);
            engine.Settle(20);
            let prod = mult.GetProduct(&engine);

            if idx == 0 {
                vcd.push_str("$dumpvars\n");
                vcd.push_str(&format!("{clk}!\n"));
                vcd.push_str(&format!("b{a:04b} \"\n"));
                vcd.push_str(&format!("b{b:04b} #\n"));
                vcd.push_str(&format!("b{prod:08b} %\n"));
                vcd.push_str("$end\n");
            } else {
                vcd.push_str(&format!("#{time}\n"));
                vcd.push_str(&format!("{clk}!\n"));
                vcd.push_str(&format!("b{a:04b} \"\n"));
                vcd.push_str(&format!("b{b:04b} #\n"));
                vcd.push_str(&format!("b{prod:08b} %\n"));
            }
            time += 10;
            clk = 1 - clk;
        }

        return vcd;
    }

    pub fn Editor(&self, id: TabId) -> Option<&text_editor::Content>
    {
        return self._Documents.Editor(id);
    }

    // Editor mutable
    pub fn EditorMut(&mut self, id: TabId) -> Option<&mut text_editor::Content>
    {
        return self._Documents.EditorMut(id);
    }

    pub fn EditorCount(&self) -> u32 { return self._Documents.EditorCount(); }

    pub fn Waveform(&self, id: TabId) -> Option<&WaveformState>
    {
        return self._Documents.Waveform(id);
    }

    // Waveform mutable
    pub fn WaveformMut(&mut self, id: TabId) -> Option<&mut WaveformState>
    {
        return self._Documents.WaveformMut(id);
    }

    pub fn WaveformCount(&self) -> u32 { return self._Documents.WaveformCount(); }

    pub fn Console(&self, id: TabId) -> Option<&PythonConsoleState>
    {
        if id == TabId(0) {
            return Some(&self.console);
        }
        return self._Documents.Console(id);
    }

    // Console mutable
    pub fn ConsoleMut(&mut self, id: TabId) -> Option<&mut PythonConsoleState>
    {
        if id == TabId(0) {
            return Some(&mut self.console);
        }
        return self._Documents.ConsoleMut(id);
    }

    pub fn ConsoleCount(&self) -> u32 { return self._Documents.ConsoleCount(); }

    pub fn Geometry(&self, id: TabId) -> Option<&GeometryViewerState>
    {
        return self._Documents.Geometry(id);
    }

    // Geometry mutable
    pub fn GeometryMut(&mut self, id: TabId) -> Option<&mut GeometryViewerState>
    {
        return self._Documents.GeometryMut(id);
    }

    pub fn GeometryCount(&self) -> u32 { return self._Documents.GeometryCount(); }

    pub fn Cask2d(&self, id: TabId) -> Option<&Cask2dViewerState>
    {
        return self._Documents.Cask2d(id);
    }

    // Cask2d mutable
    pub fn Cask2dMut(&mut self, id: TabId) -> Option<&mut Cask2dViewerState>
    {
        return self._Documents.Cask2dMut(id);
    }

    pub fn Cask2dCount(&self) -> u32 { return self._Documents.Cask2dCount(); }

    pub fn Sketch(&self, id: TabId) -> Option<&crate::fascia::sketch_view::SketchViewerState>
    {
        return self._Documents.Sketch(id);
    }

    // Sketch mutable
    pub fn SketchMut(&mut self, id: TabId)
                     -> Option<&mut crate::fascia::sketch_view::SketchViewerState>
    {
        return self._Documents.SketchMut(id);
    }

    pub fn SketchCount(&self) -> u32 { return self._Documents.SketchCount(); }

    pub fn Fresco(&self, id: TabId) -> Option<&crate::fascia::math_view::FrescoViewerState>
    {
        return self._Documents.Fresco(id);
    }

    // Fresco mutable
    pub fn FrescoMut(&mut self, id: TabId)
                     -> Option<&mut crate::fascia::math_view::FrescoViewerState>
    {
        return self._Documents.FrescoMut(id);
    }

    pub fn FrescoCount(&self) -> u32 { return self._Documents.FrescoCount(); }

    // Launch math eval
    fn LaunchMathEval(&mut self, tab_id: TabId)
    {
        let Some(viewer) = self._Documents.FrescoMut(tab_id) else {
            return;
        };
        let prev_job = viewer.ActiveEvalJobId();
        let root_name = viewer.SelectedRootName().to_string();
        match viewer.PrepareEvalSnapshot() {
            Ok(snapshot) => {
                if let Some(old_job) = prev_job {
                    self.CancelWorkbenchJob(old_job);
                }
                let job_id = self.output.StartMathJob(format!("Evaluate {}", root_name),
                    MathJobSource::Document(tab_id), MathJobKind::Evaluate);
                if let Some(viewer) = self._Documents.FrescoMut(tab_id) {
                    viewer.SetActiveEvalJob(job_id, snapshot.request.clone());
                }
                self.status_info.message = format!("Evaluating {}...", root_name);
                self.heist.Submit(
                    job_id,
                    crate::heist::scheduler::JobPriority::Normal,
                    format!("Evaluate {}", root_name),
                    move |token, reporter| {
                        let limits = crate::fresco::EvalLimits {
                            _CancelFlag: Some(token.CancelFlag()),
                            ..crate::fresco::EvalLimits::default()
                        };
                        let response = snapshot.controller.EvaluateSnapshot(
                            &snapshot.doc_snapshot,
                            &snapshot.request,
                            &limits,
                        );
                        reporter.Emit(HeistUiEvent::FrescoEvalCompleted {
                            tab_id,
                            job_id,
                            response,
                        });
                    },
                );
            }
            Err(err) => {
                self.status_info.message = err.clone();
                self.popups.PushToast(ToastLevel::Warning, "Math Evaluation", Some(err));
            }
        }
    }

    // Retire math job
    fn RetireMathJob(&mut self, jobId: JobId)
    {
        if let Some((MathJobSource::Document(source), MathJobKind::Evaluate)) =
            self.output.GetJob(jobId).and_then(|job| job.math)
            && let Some(viewer) = self.FrescoMut(source)
            && viewer.ActiveEvalJobId() == Some(jobId)
        {
            viewer.RetireEvalJob();
        }
    }

    // Cancel math jobs
    fn CancelMathJobs(&mut self, source: Option<MathJobSource>, kind: Option<MathJobKind>)
    {
        crate::silo::USeg::FromLen(self.output.Jobs().Len()).Traverse(|index| {
            let jobs = self.output.Jobs();
            let job = &jobs[index];
            if !job.status.IsTerminal() && job.math.is_some_and(|(jobSource, jobKind)| {
                source.is_none_or(|expected| expected == jobSource)
                    && kind.is_none_or(|expected| expected == jobKind)
            }) {
                self.CancelWorkbenchJob(job.id);
            }
        });
    }

    // Cancel workbench job
    fn CancelWorkbenchJob(&mut self, jobId: crate::fascia::output::JobId)
    {
        let Some(job) = self.output.GetJob(jobId).filter(|job| job.CanCancel()) else { return; };
        let     recording = job.dadda.is_some();
        self.RetireMathJob(jobId);
        self.heist.Cancel(jobId);
        if recording {
            self.CompleteDaddaRecording(jobId, Err(DaddaRunError::Cancelled));
        } else {
            self.output.CancelJob(jobId);
        }
    }

    // Export math tab
    fn ExportMathTab(&mut self, tab_id: TabId, is_svg: bool) -> Task<AppMessage>
    {
        let Some(viewer) = self._Documents.FrescoMut(tab_id) else {
            return Task::none();
        };
        let action = if is_svg {
            crate::fascia::math_view::FrescoAction::ExportSvg
        } else {
            crate::fascia::math_view::FrescoAction::ExportDisplayText
        };
        viewer.Update(action);
        let result = if is_svg {
            viewer.LastExportSvg().cloned()
        } else {
            viewer.LastExportText().cloned()
        };
        let kind_label = if is_svg { "SVG" } else { "display text" };
        match result {
            Some(Ok(payload)) => {
                let msg = format!("Copied {} ({} bytes)", kind_label, payload.len());
                self.output.Log(
                    crate::fascia::output::DiagnosticSeverity::Info,
                    "Fresco",
                    format!("{}:\n{}", msg, payload),
                );
                self.status_info.message = msg.clone();
                self.popups.PushToast(ToastLevel::Success, "Math Export", Some(msg));
                return iced::clipboard::write(payload);
            }
            Some(Err(err)) => {
                let msg = format!("Export {} failed: {}", kind_label, err);
                self.output.Log(
                    crate::fascia::output::DiagnosticSeverity::Error,
                    "Fresco",
                    msg.clone(),
                );
                self.status_info.message = msg.clone();
                self.popups.PushToast(ToastLevel::Error, "Math Export", Some(err));
            }
            None => {}
        }
        return Task::none();
    }

    // Validate the active job's source and expected kind before selecting its plot destination
    fn MathPlotDestination(&self, jobId: JobId, kind: MathJobKind) -> Option<MathJobSource>
    {
        let job = self.output.GetJob(jobId)?;
        let (source, expected) = job.math?;
        if job.status.IsTerminal() || expected != kind {
            return None;
        }
        let available = match source {
            MathJobSource::Document(tabId)   => self.Fresco(tabId).is_some(),
            MathJobSource::BuiltinExample(_) => true,
            MathJobSource::ExampleRun(runId) => self.examples_ws.runs.contains_key(&runId),
        };
        return available.then_some(source);
    }

    // Launch math plot
    fn LaunchMathPlot(&mut self, tabId: TabId, plot: MathPlot)
    {
        let Some(viewer) = self._Documents.Fresco(tabId) else {
            return;
        };
        let doc = viewer.Document().clone();
        let mut baseTitle = "Math".to_string();
        self.tab_manager.tabs().Traverse(|tab| {
            if tab.id == tabId {
                baseTitle = tab.title.clone();
            }
        });
        let title = format!("{baseTitle} · {}", plot.Label());
        self.SubmitMathPlot(MathJobSource::Document(tabId), plot, title, move || Ok(doc));
    }

    // Switch example view
    fn SwitchExampleView(&mut self, runId: u64, mode: DetailViewMode)
    {
        let Some(run) = self.examples_ws.runs.get_mut(&runId) else {
            return;
        };
        run.view_mode = mode;
        let Some(viewer) = run.fresco.as_ref() else {
            return;
        };
        let plot = match mode {
            DetailViewMode::Plot2d if run.plot_2d.is_none() => MathPlot::Curves,
            DetailViewMode::Plot3d if run.plot_3d.is_none() => MathPlot::Surface(viewer.SelectedRoot()),
            _ => return,
        };
        let title = format!("{} · {}", run.title, plot.Label());
        let doc   = viewer.Document().clone();
        self.SubmitMathPlot(MathJobSource::ExampleRun(runId), plot, title, move || Ok(doc));
    }

    // Launch dadda recording
    pub(super) fn LaunchDaddaRecording(&mut self, runId: Option<u64>, stimulus: Arr<'_, (u8, u8)>) -> Option<JobId>
    {
        if let Some(runId) = runId
            && !self.examples_ws.runs.get(&runId).is_some_and(|run| run.CanRecordDadda())
        {
            return None;
        }
        let     title = "Simulate Dadda multiplier";
        let     jobId = self.output.StartDaddaJob(title, runId);
        if let Some(runId) = runId {
            let     run = self.examples_ws.runs.get_mut(&runId).unwrap();
            run.SetSimRounds(1);
            run.BeginRecording(jobId);
        }
        self.output.UpdateJobProgress(jobId, 0.0, "Recording simulation");
        let     stimulus = Buff::FromArr(stimulus);
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::Normal, title, move |token, reporter| {
            let     result = RecordDadda(stimulus.Arr(), DADDA_SETTLE_CYCLES, || token.IsCancelled())
                .and_then(DaddaRecording::Prepare);
            reporter.Emit(HeistUiEvent::DaddaRecorded { job_id: jobId, result });
        });
        return Some(jobId);
    }

    // Launch rube recording
    pub(super) fn LaunchRubeRecording(&mut self, runId: Option<u64>, rounds: u32) -> Option<JobId>
    {
        let     uri = if let Some(id) = runId {
            let     run = self.examples_ws.runs.get(&id)?;
            if !run.CanRecordDadda() { return None; }
            run.uri.clone()
        } else {
            DADDA_EXAMPLE_URI.to_string()
        };
        let     rounds = rounds.max(1);
        let     title = format!("Simulate {uri}");
        let     jobId = self.output.StartDaddaJob(&title, runId);
        if let Some(id) = runId {
            let     run = self.examples_ws.runs.get_mut(&id).unwrap();
            run.SetSimRounds(rounds);
            run.BeginRecording(jobId);
        }
        self.output.UpdateJobProgress(jobId, 0.0, "Running circuit simulation");
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::Normal, &title, move |token, reporter| {
            let     result = RecordRubeExample(&uri, rounds, || token.IsCancelled())
                .and_then(DaddaRecording::PrepareRube);
            reporter.Emit(HeistUiEvent::DaddaRecorded { job_id: jobId, result });
        });
        return Some(jobId);
    }

    // Complete dadda recording
    fn CompleteDaddaRecording(&mut self, jobId: JobId, result: Result<(String, Arc<DaddaRecording>), DaddaRunError>)
    {
        let Some(dadda) = self.output.GetJob(jobId).filter(|job| !job.status.IsTerminal())
            .and_then(|job| job.dadda.as_ref()) else { return; };
        if let Some(runId) = dadda.run_id {
            let     clearProperties = result.is_ok() && self.ActiveSchematicRun() == Some(runId);
            let Some(run) = self.examples_ws.runs.get_mut(&runId) else { return; };
            let     error = match &result {
                Ok(_) => None,
                Err(DaddaRunError::Cancelled) => Some("Recording cancelled".into()),
                Err(DaddaRunError::Failed(error)) => Some(error.clone()),
            };
            if !run.FinishRecording(jobId, error) {
                return;
            }
            if let Ok((_, recording)) = &result {
                run.ShowRecording(jobId, recording.clone());
                if clearProperties {
                    self.properties.Clear();
                }
            }
        }
        match result {
            Ok((vcd, recording)) => self.output.CompleteDaddaJob(jobId, vcd, recording),
            Err(DaddaRunError::Cancelled) => self.output.CancelJob(jobId),
            Err(DaddaRunError::Failed(error)) => self.output.FailJob(jobId, error),
        }
    }

    // Launch builtin plot
    fn LaunchBuiltinPlot(&mut self, uri: &'static str, plot: MathPlot, title: &str)
    {
        self.SubmitMathPlot(MathJobSource::BuiltinExample(uri), plot, title.to_string(), move || {
            return OpenFrescoExample(uri).ok_or_else(|| format!("Could not prepare {uri}"));
        });
    }

    // Submit math plot
    fn SubmitMathPlot(&mut self, source: MathJobSource, plot: MathPlot, title: String,
                      prepare: impl FnOnce() -> Result<FrescoDocument, String> + Send + 'static)
    {
        let kind = match plot {
            MathPlot::Curves     => MathJobKind::Plot2d,
            MathPlot::Surface(_) => MathJobKind::Plot3d,
        };
        self.CancelMathJobs(Some(source), Some(kind));
        let jobId = self.output.StartMathJob(title.clone(), source, kind);
        self.status_info.message = format!("Preparing {title}...");
        self.heist.Submit(
            jobId,
            crate::heist::scheduler::JobPriority::Normal,
            title.clone(),
            move |token, reporter|
            {
                if token.IsCancelled() {
                    return;
                }
                let doc = prepare();
                let cancelled = || token.IsCancelled();
                let event = match plot {
                    MathPlot::Curves => {
                        let (xMin, xMax) = (-5.0, 5.0);
                        let result = doc.and_then(|doc| {
                            return SampleFrescoPlot2dUntilCancelled(&doc, xMin, xMax, 240, cancelled);
                        });
                        HeistUiEvent::FrescoPlot2dCompleted { job_id: jobId, title, x_min: xMin, x_max: xMax, result }
                    }
                    MathPlot::Surface(root) => {
                        let result = doc.and_then(|doc| {
                            return SampleFrescoSurface3dUntilCancelled(&doc, root, (-3.0, 3.0), (-3.0, 3.0), 40,
                                                                       cancelled);
                        });
                        HeistUiEvent::FrescoPlot3dCompleted { job_id: jobId, title, result }
                    }
                };
                reporter.Emit(event);
            },
        );
    }

    // Update status for active tab
    fn update_status_for_active_tab(&mut self)
    {
        if let Some(tab) = self.tab_manager.active_tab() {
            let lang = if tab.kind == TabKind::CaskViewer {
                "3D View".to_string()
            } else if tab.kind == TabKind::Cask2dViewer {
                "Schematic".to_string()
            } else if tab.kind == TabKind::SketchViewer {
                "2D Sketch".to_string()
            } else if tab.kind == TabKind::FrescoViewer {
                "Math View".to_string()
            } else if tab.kind == TabKind::PythonConsole {
                "Python 3.10".to_string()
            } else if tab.kind == TabKind::Output {
                "Output".to_string()
            } else if let Some(path) = &tab.path {
                path.extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("text")
                    .to_uppercase()
            } else {
                "Plain Text".to_string()
            };
            self.status_info.language = lang;
        } else {
            self.status_info.language = "None".to_string();
        }
    }

    // Close tab internal
    pub fn close_tab_internal(&mut self, idx: usize) -> Option<TabItem>
    {
        if let Some(closed) = self.tab_manager.close_tab(idx) {
            if closed.kind == TabKind::FrescoViewer {
                self.CancelMathJobs(Some(MathJobSource::Document(closed.id)), None);
            }
            let _ = self._Documents.Remove(closed.id);
            self.update_status_for_active_tab();
            self.status_info.message = format!("Closed {}", closed.title);
            Some(closed)
        } else {
            None
        }
    }

    // Close all tabs internal
    pub fn close_all_tabs_internal(&mut self)
    {
        self.CancelClosing();
        self.CancelMathJobs(None, None);
        self._Documents.Clear();
        self.tab_manager.close_all();
        self.update_status_for_active_tab();
        self.status_info.message = "All tabs closed".to_string();
    }

    // Handle python console
    fn HandlePythonConsole(&mut self, tab: Option<TabId>, action: PythonConsoleAction)
                           -> Task<AppMessage>
    {
        let console = match tab {
            Some(id) => self.ConsoleMut(id),
            None => Some(&mut self.console),
        };
        let Some(console) = console else {
            return Task::none();
        };
        match action {
            PythonConsoleAction::InputChanged(text) => console.input_changed(text),
            PythonConsoleAction::Submit => {
                if let Some(_line) = console.submit() {
                    #[cfg(feature = "python")]
                    if let Some(engine) = console.engine.clone() {
                        let job_id = self.output.StartJob("Python Console", None);
                        self.heist.Submit(
                            job_id,
                            crate::heist::scheduler::JobPriority::Normal,
                            "Python Console",
                            move |_token, reporter| {
                                let result = engine.execute_line(&_line);
                                reporter.Emit(HeistUiEvent::PythonCompleted {
                                    tab_id: tab,
                                    result,
                                });
                            },
                        );
                        return Task::none();
                    }
                    console.on_executed(ConsoleExecutionResult {
                        output: console.status_message.clone(),
                        is_error: true,
                        needs_more_input: false,
                    });
                }
            }
            PythonConsoleAction::Cancel => {
                if console.is_running {
                    console.RequestInterrupt();
                    self.status_info.message = "Python interrupt requested".to_string();
                }
            }
            PythonConsoleAction::Clear => console.clear(),
        }
        return Task::none();
    }

    // Complete python console
    fn CompletePythonConsole(&mut self, tab: Option<TabId>, result: ConsoleExecutionResult)
    {
        let console = match tab {
            Some(id) => self.ConsoleMut(id),
            None => Some(&mut self.console),
        };
        if let Some(console) = console.filter(|console| console.is_running) {
            console.on_executed(result);
            self.status_info.message = if console.is_multiline {
                "Python: waiting for block continuation...".to_string()
            } else {
                "Python: ready".to_string()
            };
        }
    }

    // Apply an input event to the canvas state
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
                        if self._SketchSaves.contains_key(&job_id) {
                            return self.CompleteSketchSave(job_id, Err("Save worker finished without a result".into()));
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
                        tab_id,
                        generation,
                        snapshot_rev,
                        cancellation,
                        outcome,
                    } => {
                        return self.update(AppMessage::SketchJobCompleted {
                            tab_id,
                            generation,
                            cancellation,
                            snapshot_rev,
                            outcome,
                        });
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
                self.layout.EndDrag();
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
                if cancellation.load(std::sync::atomic::Ordering::Acquire) {
                    return Task::none();
                }
                let Some(viewer) = self._Documents.SketchMut(tab_id) else {
                    return Task::none();
                };
                if viewer.job_generation != generation
                    || !Arc::ptr_eq(&cancellation, &viewer.job_cancellation)
                {
                    return Task::none();
                }
                self.handle_sketch_job_outcome(tab_id, snapshot_rev, outcome);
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
                if matches!(action, GeometryAction::Refresh) {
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
                if !cancelled.load(std::sync::atomic::Ordering::Acquire)
                   && let Some(view) = self._Documents.GeometryMut(id)
                   && Arc::ptr_eq(&cancelled, &view.Cancellation())
                {
                    view.Complete(result);
                    if self.tab_manager
                           .active_tab()
                           .is_some_and(|tab| tab.id == id)
                    {
                        self.status_info.message = view.Error()
                                                       .or_else(|| view.ReloadError())
                                                       .unwrap_or("Geometry ready")
                                                       .to_string();
                    }
                }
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
                    self.launch_sketch_job_on_heist(id, crate::fascia::sketch_job::SketchJobKind::Wireframe);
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
                    self.launch_sketch_job_on_heist(id, crate::fascia::sketch_job::SketchJobKind::Extrude(depth));
                    return Task::none();
                }

                if let crate::fascia::sketch_view::SketchViewAction::Revolve3d { axis, angle_deg } = action {
                    self.launch_sketch_job_on_heist(id, crate::fascia::sketch_job::SketchJobKind::Revolve { axis, angle_deg });
                    return Task::none();
                }

                if matches!(action, crate::fascia::sketch_view::SketchViewAction::ExportSvg) {
                    let svg_path = self._Documents.Sketch(id).and_then(|v| v.path.as_ref().map(|p| p.with_extension("svg")));
                    if let Some(svg_path) = svg_path {
                        self.launch_sketch_job_on_heist(id, crate::fascia::sketch_job::SketchJobKind::ExportSvg(svg_path));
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
            }
            AppMessage::ToggleStatusBar => {
                self.show_status_bar = !self.show_status_bar;
            }
            AppMessage::SelectTheme(t) => {
                self.theme = t;
                let palette = self.palette();
                self.status_info.message = format!("Theme: {}", t.display_name());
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
    pub fn view(&self) -> Element<'_, AppMessage>
    {
        let palette = self.palette();
        // 1. Top Bar (Menubar + Quick Open + Pane Toggles)
        let menubar = ViewMenubarWithContext(palette,
                                   Some(&self.CommandContext()),
                                   AppMessage::Menu);
        let top_bar = view_top_bar(
            menubar,
            palette,
            self.show_sidebar,
            self.show_bottom_tray,
            self.show_properties,
            AppMessage::Command,
        );
        // 3. Activity Bar (Leftmost vertical strip)
        let activity_bar = view_activity_bar(self.active_activity_tab,
                                             palette,
                                             AppMessage::SelectActivityTab);
        // 4. Sidebar (Collapsible)
        let sidebar = if self.show_sidebar {
            match self.active_activity_tab {
                Some(ActivityTab::Explorer) => {
                    if self.explorer.has_visible_roots() {
                        Some(crate::fascia::explorer::view_explorer_tab(
                            &self.explorer,
                            crate::fascia::ExplorerTab::Filesystem,
                            palette,
                            AppMessage::Explorer,
                        ))
                    } else {
                        None
                    }
                }
                Some(ActivityTab::Examples) => Some(crate::fascia::explorer::view_explorer_tab(
                    &self.explorer,
                    crate::fascia::ExplorerTab::Examples,
                    palette,
                    AppMessage::Explorer,
                )),
                Some(ActivityTab::Search) => Some(view_search_sidebar(
                    &self.search_query,
                    &self.search_hits,
                    self.search_running,
                    palette,
                )),
                Some(ActivityTab::Settings) => Some(crate::fascia::explorer::view_explorer_tab(
                    &self.explorer,
                    crate::fascia::ExplorerTab::Settings,
                    palette,
                    AppMessage::Explorer,
                )),
                None => None,
            }
        } else {
            None
        };
        // 5. Content Area (VS Code-style Multi-Tabs)
        let tab_bar = view_tab_bar(self.tab_manager.tabs(),
                                   self.tab_manager.active_index(),
                                   palette,
                                   AppMessage::TabBar);
        let active_tab_content: Element<'_, AppMessage> =
            if let Some(active_tab) = self.tab_manager.active_tab() {
                match active_tab.kind {
                    TabKind::Welcome => view_welcome(palette),
                    TabKind::Settings => {
                        view_settings(self.theme, palette, self.show_sidebar, self.show_status_bar)
                    }
                    TabKind::FileEditor => {
                        if let Some(editor) = self._Documents.Editor(active_tab.id) {
                            view_editor(editor, self.theme, palette)
                        } else {
                            container(text("Opening buffer...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::VcdViewer => {
                        if let Some(waveform) = self._Documents.Waveform(active_tab.id) {
                            view_waveform(waveform, palette, AppMessage::Waveform)
                        } else {
                            container(text("Opening waveform...").size(14)).padding(20)
                                                                           .into()
                        }
                    }
                    TabKind::PtsViewer | TabKind::ObjViewer | TabKind::CaskViewer => {
                        if let Some(view) = self._Documents.Geometry(active_tab.id) {
                            let id = active_tab.id;
                            ViewGeometry(id.0, view, palette, move |action| {
                                AppMessage::Geometry(id, action)
                            })
                        } else {
                            container(text("Opening geometry...").size(14)).padding(20)
                                                                           .into()
                        }
                    }
                    TabKind::Cask2dViewer => {
                        if let Some(viewer) = self._Documents.Cask2d(active_tab.id) {
                            let id = active_tab.id;
                            view_cask2d_tab(id, viewer, palette, move |action| {
                                AppMessage::Cask2d(id, action)
                            })
                        } else {
                            container(text("Opening Cask 2D...").size(14)).padding(20)
                                                                          .into()
                        }
                    }
                    TabKind::SketchViewer => {
                        if let Some(viewer) = self._Documents.Sketch(active_tab.id) {
                            let id = active_tab.id;
                            crate::fascia::sketch_view::view_sketch_tab(id, viewer, palette, move |action| {
                                AppMessage::Sketch(id, action)
                            })
                        } else {
                            container(text("Opening sketch...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::FrescoViewer => {
                        if let Some(viewer) = self.Fresco(active_tab.id) {
                            let id = active_tab.id;
                            crate::fascia::math_view::ViewMathTab(viewer, move |action| {
                                AppMessage::Fresco(id, action)
                            }, palette)
                        } else {
                            container(text("Opening Math View...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::Plot2d => {
                        if let Some(plot) = self._Documents.Plot2d(active_tab.id) {
                            let id = active_tab.id;
                            ViewPlot2d(plot, palette, move |action| {
                                AppMessage::Plot2d(id, action)
                            })
                        } else {
                            container(text("Opening 2D Plot...").size(14)).padding(20)
                                                                       .into()
                        }
                    }
                    TabKind::ExamplesWorkspace => {
                        ViewExamplesWorkspace(&self.examples_ws, palette, AppMessage::ExamplesWorkspace)
                    }
                    TabKind::PythonConsole => {
                        if let Some(console) = self._Documents.Console(active_tab.id) {
                            let id = active_tab.id;
                            view_python_console(console, self.theme, palette, move |action| {
                                AppMessage::PythonConsole(id, action)
                            })
                        } else {
                            container(text("Opening Python console...").size(14)).padding(20)
                                                                                 .into()
                        }
                    }
                    TabKind::Output => {
                        crate::fascia::output::view_output_with_cancel(
                            &self.output,
                            palette,
                            AppMessage::OpenOutputLink,
                            Some(AppMessage::CancelJob),
                        )
                    }
                }
            } else {
                container(
                          column![
                    text("No Open Editors").size(18).style(move |_| {
                        text::Style { color: Some(palette.text_muted), }
                    }),
                    text("Select a file from the explorer or press New File (Ctrl+N)").size(13)
                                                                                      .style(
                        move |_| text::Style { color: Some(palette.text_secondary), }
                    ),
                ].spacing(8)
                          .align_x(Alignment::Center),
                ).width(Length::Fill)
                 .height(Length::Fill)
                 .align_x(Alignment::Center)
                 .align_y(Alignment::Center)
                 .into()
            };
        let content_column =
            column![tab_bar,
                    container(active_tab_content).width(Length::Fill)
                                                 .height(Length::Fill),].width(Length::Fill)
                                                                        .height(Length::Fill);
        // 6. Bottom Tray
        let bottom_tray = if self.show_bottom_tray {
            let output_widget = crate::fascia::output::view_output_with_cancel(
                &self.output,
                palette,
                AppMessage::OpenOutputLink,
                Some(AppMessage::CancelJob),
            );
            let console_widget = view_python_console(
                &self.console,
                self.theme,
                palette,
                AppMessage::TrayPythonConsole,
            );
            Some(crate::fascia::bottom_tray::view_bottom_tray(
                self.active_bottom_tab,
                output_widget,
                Some(console_widget),
                self.output.ErrorCount(),
                self.output.WarningCount(),
                palette,
                AppMessage::BottomTray,
            ))
        } else {
            None
        };

        // 7. Properties Panel
        let properties = if self.show_properties {
            Some(crate::fascia::properties::view_properties(
                &self.properties,
                palette,
                AppMessage::Properties,
            ))
        } else {
            None
        };

        // 8. Status Bar
        let status_bar = if self.show_status_bar {
            Some(view_status_bar(&self.status_info, self.theme, palette))
        } else {
            None
        };
        let ctx = self.CommandContext();
        let tool_ctx = match self.tab_manager.active_tab() {
            None => ActiveToolContext::None,
            Some(tab) => match tab.kind {
                TabKind::FileEditor => ActiveToolContext::Editor { can_save: ctx.can_save },
                TabKind::SketchViewer => ActiveToolContext::Sketch {
                    can_undo: ctx.can_undo,
                    can_redo: ctx.can_redo,
                    can_save: ctx.can_save,
                },
                TabKind::FrescoViewer => ActiveToolContext::Fresco,
                _ => ActiveToolContext::Other,
            },
        };
        let active_jobs = self.output.ActiveJobCount();
        let workspace_open = self.tab_manager.active_tab().is_some_and(|tab| tab.kind == TabKind::ExamplesWorkspace);
        let show_run = ctx.has_runnable_example && !workspace_open;
        let has_tools = !matches!(tool_ctx, ActiveToolContext::None | ActiveToolContext::Other);
        let contextual_toolbar = (has_tools || active_jobs > 0 || show_run).then(|| {
            view_contextual_toolbar(tool_ctx, active_jobs, show_run, palette, AppMessage::Command)
        });

        // Complete Shell Assembly
        let shell = view_shell_with_layout(
            top_bar,
            contextual_toolbar,
            activity_bar,
            sidebar,
            content_column.into(),
            bottom_tray,
            properties,
            status_bar,
            &self.layout,
            palette,
            AppMessage::Shell,
        );
        let with_popups = ViewPopupEntries(
            shell,
            &self.popups,
            self.WorkbenchPaletteEntries(&ctx),
            palette,
            AppMessage::Popup,
        );
        if self._ClosePrompt.is_some() {
            let prompt = container(column![
                text("Save this sketch before closing?").size(18).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
                text("Unsaved changes will be lost if you discard them.").size(13).style(move |_| text::Style {
                    color: Some(palette.text_secondary),
                }),
                row![
                    button("Save and close").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Save)),
                    button("Discard").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Discard)),
                    button("Cancel").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Cancel)),
                ].spacing(10),
            ].spacing(14).padding(22)).style(move |_| FasciaStyle::overlay_container(palette));
            return iced::widget::stack![with_popups, iced::widget::opaque(container(prompt).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill))].into();
        }
        return with_popups;
    }
    pub fn theme(&self) -> iced::Theme
    {
        match self.theme {
            FasciaTheme::WindowsDark | FasciaTheme::LinuxDark | FasciaTheme::VsCodeDark => {
                iced::Theme::Dark
            }
            FasciaTheme::WindowsLight | FasciaTheme::LinuxLight => iced::Theme::Light,
        }
    }

    // Cancel closing
    fn CancelClosing(&mut self)
    {
        self._CloseQueue.Clear();
        self._ClosePrompt = None;
        self._CloseAfterSave = None;
        self._ExitAfterClose = false;
    }

    // Begin closing
    fn BeginClosing(&mut self, select: impl Fn(TabId) -> bool, exit: bool) -> Task<AppMessage>
    {
        self.CancelClosing();
        self._ExitAfterClose = exit;
        self.tab_manager.tabs().Traverse(|tab| {
            if select(tab.id) {
                self._CloseQueue.Push(tab.id);
            }
        });
        return self.ContinueClosing();
    }

    // Continue closing
    fn ContinueClosing(&mut self) -> Task<AppMessage>
    {
        while !self._CloseQueue.IsEmpty() {
            let id = self._CloseQueue[self._CloseQueue.Size() - 1];
            let mut index = None;
            let mut i = 0;
            self.tab_manager.tabs().Traverse(|tab| {
                                       if tab.id == id {
                                           index = Some(i);
                                       }
                                       i += 1;
                                   });
            if let Some(index) = index {
                if self.SketchSaveInFlight(id) {
                    self._CloseAfterSave = Some(id);
                    return Task::none();
                }
                if self._Documents.Get(id)
                       .is_some_and(IWorkbenchDocument::RequiresCloseConfirmation)
                {
                    self.tab_manager.select_tab(index);
                    self._ClosePrompt = Some(id);
                    return Task::none();
                }
                self.close_tab_internal(index);
            }
            self._CloseQueue.Pop();
        }
        if self._CloseQueue.IsEmpty() && self.tab_manager.tabs().IsEmpty() {
            self.status_info.message = "All tabs closed".to_string();
        }
        if self._ExitAfterClose {
            self._ExitAfterClose = false;
            if self.console.is_running {
                self.console.RequestInterrupt();
            }
            return iced::exit();
        }
        return Task::none();
    }

    fn SketchSaveInFlight(&self, tabId: TabId) -> bool
    {
        return self._SketchSaves.values().any(|save| save._Tab == tabId);
    }

    // Launch sketch save
    fn LaunchSketchSave(&mut self, tabId: TabId, path: PathBuf)
    {
        if self.SketchSaveInFlight(tabId) {
            self.status_info.message = "A save is already in progress for this sketch".into();
            return;
        }
        let     target = SketchSaveTarget(&path);
        if self._SketchSaves.values().any(|save| SameSaveTarget(&save._Target, &target)) {
            self.status_info.message = format!("A save is already in progress for {}", path.display());
            if self._CloseAfterSave == Some(tabId) {
                self.CancelClosing();
            }
            return;
        }
        let Some(viewer) = self._Documents.SketchMut(tabId) else { return; };
        let     snapshot = viewer.Snapshot();
        let     point = viewer.history.CaptureSavePoint(snapshot.revision);
        let     title = format!("Save sketch revision {}", snapshot.revision);
        let     jobId = self.output.StartFileSave(title.clone());
        let     message = format!("Saving revision {} to {}", snapshot.revision, path.display());
        viewer.status_message = Some(message.clone());
        self.status_info.message = message;
        self._SketchSaves.insert(jobId, PendingSketchSave { _Tab: tabId, _Path: path, _Target: target.clone(), _Point: point });
        self.heist.Submit(jobId, crate::heist::scheduler::JobPriority::High, title, move |_, reporter| {
            reporter.ReportProgress(0.0, "Writing sketch snapshot");
            let     result = crate::fascia::sketch_job::SaveSketchSnapshot(&snapshot, &target);
            reporter.Emit(HeistUiEvent::SketchSaved { job_id: jobId, result });
        });
    }

    // Complete sketch save
    fn CompleteSketchSave(&mut self, jobId: JobId, result: Result<crate::flux::FluxValue, String>) -> Task<AppMessage>
    {
        let Some(save) = self._SketchSaves.remove(&jobId) else { return Task::none(); };
        let     succeeded = result.is_ok();
        match &result {
            Ok(_) => self.output.CompleteJob(jobId, format!("Saved revision {} to {}", save._Point.Revision(), save._Path.display()), None),
            Err(error) => self.output.FailJob(jobId, error),
        }
        self.handle_sketch_save_outcome(save._Tab, save._Point, save._Path, result);
        if self._CloseAfterSave == Some(save._Tab) {
            self._CloseAfterSave = None;
            if succeeded {
                return self.ContinueClosing();
            }
            self.CancelClosing();
        }
        return Task::none();
    }

    // Launch sketch job on heist
    fn launch_sketch_job_on_heist(
        &mut self,
        id: TabId,
        kind: crate::fascia::sketch_job::SketchJobKind,
    )
    {
        if let Some(viewer) = self._Documents.SketchMut(id) {
            let (job_gen, token, snap) = viewer.BeginJob();
            let job_id = self.output.StartJob(format!("Sketch {:?}", kind), None);
            crate::fascia::sketch_job::RunSketchJobOnHeist(
                &self.heist,
                job_id,
                id,
                job_gen,
                snap,
                kind,
                token,
            );
        }
    }

    // Handle sketch job outcome
    fn handle_sketch_job_outcome(&mut self, tab_id: TabId, snapshot_rev: u64,
                                 outcome: crate::fascia::sketch_job::SketchJobOutcome)
    {
        match outcome {
            crate::fascia::sketch_job::SketchJobOutcome::Wireframe(res) => {
                let title = self._Documents.Sketch(tab_id).map(|v| v.title.clone()).unwrap_or_default();
                self.open_sketch_wireframe_tab(tab_id, title, res);
            }
            crate::fascia::sketch_job::SketchJobOutcome::Extrude { depth, asset } => {
                let title = self._Documents.Sketch(tab_id).map(|v| v.title.clone()).unwrap_or_default();
                self.open_sketch_extrude_tab(tab_id, title, depth, asset);
            }
            crate::fascia::sketch_job::SketchJobOutcome::Revolve { angle_deg, asset } => {
                let title = self._Documents.Sketch(tab_id).map(|v| v.title.clone()).unwrap_or_default();
                self.open_sketch_revolve_tab(tab_id, title, angle_deg, asset);
            }
            crate::fascia::sketch_job::SketchJobOutcome::ExportSvg(res) => {
                self.handle_sketch_svg_outcome(tab_id, res);
            }
            crate::fascia::sketch_job::SketchJobOutcome::Save { path, metadata } => {
                if let Some(viewer) = self._Documents.Sketch(tab_id) {
                    let     point = viewer.history.CaptureSavePoint(snapshot_rev);
                    self.handle_sketch_save_outcome(tab_id, point, path, metadata);
                }
            }
            crate::fascia::sketch_job::SketchJobOutcome::Cancelled => {}
        }
    }

    // Open sketch wireframe tab
    fn open_sketch_wireframe_tab(&mut self, tab_id: TabId, title: String,
                                 res: Result<Arc<GeometryAsset>, String>)
    {
        match res {
            Ok(asset) => {
                let tab_title = format!("🌐 3D: {}", title);
                let (_, _, new_id) = self.tab_manager.open_geometry_tab(tab_title);
                let mut view = GeometryViewerState::default();
                view.Complete(Ok(asset));
                self._Documents.InsertGeometry(new_id, view);
                self.update_status_for_active_tab();
                self.status_info.message = format!("Generated 3D wireframe for {}", title);
            }
            Err(e) => {
                if let Some(v) = self._Documents.SketchMut(tab_id) {
                    v.status_message = Some(format!("3D wireframe error: {}", e));
                }
                self.status_info.message = format!("3D wireframe error: {}", e);
            }
        }
    }

    // Open sketch extrude tab
    fn open_sketch_extrude_tab(&mut self, tab_id: TabId, title: String, depth: f64,
                               asset: Result<Arc<GeometryAsset>, String>)
    {
        match asset {
            Ok(asset) => {
                let tab_title = format!("🧊 Extrude: {}", title);
                let (_, _, new_id) = self.tab_manager.open_geometry_tab(tab_title);
                let mut view = GeometryViewerState::default();
                view.Complete(Ok(asset));
                self._Documents.InsertGeometry(new_id, view);
                self.update_status_for_active_tab();
                self.status_info.message = format!("Extruded 3D solid ({:.1} mm) for {}", depth, title);
            }
            Err(e) => {
                if let Some(v) = self._Documents.SketchMut(tab_id) {
                    v.status_message = Some(format!("3D extrude error: {}", e));
                }
                self.status_info.message = format!("3D extrude error: {}", e);
            }
        }
    }

    // Open sketch revolve tab
    fn open_sketch_revolve_tab(&mut self, tab_id: TabId, title: String, angle_deg: f64,
                               asset: Result<Arc<GeometryAsset>, String>)
    {
        match asset {
            Ok(asset) => {
                let tab_title = format!("🔄 Revolve: {}", title);
                let (_, _, new_id) = self.tab_manager.open_geometry_tab(tab_title);
                let mut view = GeometryViewerState::default();
                view.Complete(Ok(asset));
                self._Documents.InsertGeometry(new_id, view);
                self.update_status_for_active_tab();
                self.status_info.message = format!("Revolved 3D lathe ({:.0}°) for {}", angle_deg, title);
            }
            Err(e) => {
                if let Some(v) = self._Documents.SketchMut(tab_id) {
                    v.status_message = Some(format!("3D revolve error: {}", e));
                }
                self.status_info.message = format!("3D revolve error: {}", e);
            }
        }
    }

    // Handle sketch SVG outcome
    fn handle_sketch_svg_outcome(&mut self, tab_id: TabId, res: Result<PathBuf, String>)
    {
        match res {
            Ok(path) => {
                let msg = format!("Exported SVG: {}", path.display());
                if let Some(v) = self._Documents.SketchMut(tab_id) {
                    v.status_message = Some(msg.clone());
                }
                self.status_info.message = msg;
            }
            Err(e) => {
                let msg = format!("SVG export failed: {}", e);
                if let Some(v) = self._Documents.SketchMut(tab_id) {
                    v.status_message = Some(msg.clone());
                }
                self.status_info.message = msg;
            }
        }
    }

    // Handle sketch save outcome
    fn handle_sketch_save_outcome(&mut self, tab_id: TabId, point: SketchSavePoint, path: PathBuf,
                                  metadata: Result<crate::flux::FluxValue, String>)
    {
        let Some(viewer) = self._Documents.SketchMut(tab_id) else {
            return;
        };
        match metadata {
            Ok(meta) => {
                viewer.ApplySavedSnapshot(path.clone(), point, meta);
                let is_dirty = viewer.IsDirty();
                let mut found_idx = None;
                let mut idx = 0u32;
                self.tab_manager.tabs().Traverse(|tab| {
                    if tab.id == tab_id {
                        found_idx = Some(idx);
                    }
                    idx += 1;
                });
                if let Some(i) = found_idx {
                    self.tab_manager.mark_dirty(i as usize, is_dirty);
                    self.tab_manager.SetFileIdentity(i as usize, path, viewer.title.clone());
                }
                self.status_info.message = viewer.status_message.clone().unwrap_or_default();
            }
            Err(e) => {
                let msg = format!("Error saving sketch: {}", e);
                viewer.status_message = Some(msg.clone());
                self.status_info.message = msg;
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------

// Sketch save target
fn SketchSaveTarget(path: &Path) -> PathBuf
{
    let Some(name) = path.file_name() else { return path.to_path_buf(); };
    let     parent = path.parent().filter(|part| !part.as_os_str().is_empty()).unwrap_or(Path::new("."));
    return parent.canonicalize().map(|root| root.join(name))
        .or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf());
}

// Same save target
fn SameSaveTarget(left: &Path, right: &Path) -> bool
{
    return if cfg!(windows) {
        left.as_os_str().eq_ignore_ascii_case(right.as_os_str())
    } else {
        left == right
    };
}

//-------------------------------------------------------------------------------------------------

// Build the welcome view
fn view_welcome<'a>(palette: ThemePalette) -> Element<'a, AppMessage>
{
    let header = row![
        crate::fascia::icons::ViewIcon(crate::fascia::icons::IconId::Welcome, 32.0, palette.accent),
        text("Trellis Workbench").size(28).style(move |_| text::Style { color: Some(palette.accent) }),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let subtitle = text("Open a CAD sketch, formula view, circuit simulation, or repository file.")
        .size(13)
        .style(move |_| text::Style { color: Some(palette.text_secondary) });

    let card = |icon_id, label: &'static str, detail: &'static str, command| {
        button(
            row![
                crate::fascia::icons::ViewIcon(icon_id, 18.0, palette.accent),
                column![
                    text(label).size(13).style(move |_| text::Style { color: Some(palette.text_primary) }),
                    text(detail).size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(240.0))
        .padding([10, 14])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(AppMessage::Command(command))
    };

    let row1 = row![
        card(crate::fascia::icons::IconId::Sketch, "New Sketch", "2D parametric CAD & 3D solid", CommandId::FILE_NEW_SKETCH),
        card(crate::fascia::icons::IconId::MathFx, "New Math View", "Symbolic formulas, 2D & 3D plots", CommandId::FILE_NEW_MATH),
    ]
    .spacing(12);
    let row2 = row![
        card(crate::fascia::icons::IconId::ExampleBolt, "Browse Examples", "Run Rube, Karst, Labyrinth & Fleck", CommandId::VIEW_OPEN_EXAMPLES),
        card(crate::fascia::icons::IconId::Files, "Open Explorer", "Browse workspace files & settings", CommandId::VIEW_OPEN_EXPLORER),
    ]
    .spacing(12);

    let content = column![header, subtitle, row1, row2]
        .spacing(14)
        .padding(32)
        .align_x(Alignment::Center);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

//-----------------------------------------------------------------------------------------------------------------------------

// Build the editor view
fn view_editor<'a>(content: &'a text_editor::Content, theme: FasciaTheme, palette: ThemePalette)
                   -> Element<'a, AppMessage>
{
    let font = default_code_font(theme);
    let editor = text_editor(content).font(font)
                                     .padding(12)
                                     .on_action(AppMessage::EditorAction);
    container(editor).width(Length::Fill)
                     .height(Length::Fill)
                     .style(move |_| FasciaStyle::content_container(palette))
                     .into()
}

// Run workspace search
fn run_workspace_search(
    root: &std::path::Path,
    query: &str,
    token: &crate::heist::token::CancellationToken,
) -> Vec<crate::fascia::WorkspaceSearchHit>
{
    let mut hits = Vec::new();
    let needle = query.to_lowercase();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if token.IsCancelled() || hits.len() >= 100 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue; };
        for entry in entries.flatten() {
            if token.IsCancelled() || hits.len() >= 100 {
                break;
            }
            let path = entry.path();
            if path.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !name.starts_with('.') && name != "target" {
                    stack.push(path);
                }
            } else if is_text_file(&path)
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                for (idx, line) in text.lines().enumerate() {
                    if line.to_lowercase().contains(&needle) {
                        hits.push(crate::fascia::WorkspaceSearchHit {
                            path:    path.clone(),
                            line:    idx + 1,
                            preview: line.trim().chars().take(80).collect(),
                        });
                        if hits.len() >= 100 {
                            break;
                        }
                    }
                }
            }
        }
    }
    return hits;
}

// Build the search sidebar view
fn view_search_sidebar<'a>(
    query: &'a str,
    hits: &'a [crate::fascia::WorkspaceSearchHit],
    is_running: bool,
    palette: ThemePalette,
) -> Element<'a, AppMessage>
{
    let header = row![
        text("SEARCH").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(Length::Fill),
        if is_running {
            text("Searching...").size(10).style(move |_| text::Style { color: Some(palette.accent) })
        } else {
            text(format!("{} hits", hits.len())).size(10).style(move |_| text::Style { color: Some(palette.text_muted) })
        },
    ]
    .align_y(Alignment::Center);

    let search_input = text_input("Search in files (Enter)...", query)
        .on_input(AppMessage::SearchQueryChanged)
        .on_submit(AppMessage::SearchSubmit)
        .padding([6, 10])
        .size(12);

    let mut results_col = column![].spacing(3).width(Length::Fill);
    if hits.is_empty() {
        let msg = if query.trim().is_empty() {
            "Type a query and press Enter to search via Heist."
        } else if is_running {
            "Scanning workspace..."
        } else {
            "No matches found."
        };
        results_col = results_col.push(
            text(msg).size(12).style(move |_| text::Style { color: Some(palette.text_muted) }),
        );
    } else {
        for hit in hits {
            let name = hit
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let path = hit.path.clone();
            let row_btn = button(
                column![
                    text(format!("{}:{}", name, hit.line)).size(11).style(move |_| text::Style {
                        color: Some(palette.accent),
                    }),
                    text(&hit.preview).size(11).style(move |_| text::Style {
                        color: Some(palette.text_secondary),
                    }),
                ]
                .spacing(1),
            )
            .width(Length::Fill)
            .padding([4, 6])
            .style(move |_, status| FasciaStyle::tree_row_button(palette, false, status))
            .on_press(AppMessage::OpenFile(path));
            results_col = results_col.push(row_btn);
        }
    }

    let layout = column![
        header,
        Space::new().height(Length::Fixed(8.0)),
        search_input,
        Space::new().height(Length::Fixed(10.0)),
        scrollable(results_col).width(Length::Fill).height(Length::Fill),
    ]
    .padding([10, 12])
    .width(Length::Fill)
    .height(Length::Fill);
    return container(layout)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| FasciaStyle::sidebar_container(palette))
        .into();
}

//-----------------------------------------------------------------------------------------------------------------------------

// Build the settings view
fn view_settings<'a>(current_theme: FasciaTheme, palette: ThemePalette, show_sidebar: bool,
                     show_status_bar: bool)
                     -> Element<'a, AppMessage>
{
    let header =
        text("Settings").size(28)
                        .style(move |_| text::Style { color: Some(palette.text_primary), });
    let theme_header =
        text("Appearance & Native Styling").size(16)
                                           .style(move |_| {
                                               text::Style { color: Some(palette.text_primary), }
                                           });
    let mut theme_buttons = column![].spacing(6);
    for &theme_choice in FasciaTheme::ALL {
        let is_selected = current_theme == theme_choice;
        let mark = if is_selected { "● " } else { "○ " };
        let btn = button(row![
            text(mark).size(14).style(move |_| {
                text::Style { color: if is_selected {
                                  Some(palette.accent)
                              } else {
                                  Some(palette.text_muted)
                              }, }
            }),
            Space::new().width(Length::Fixed(6.0)),
            text(theme_choice.display_name()).size(13).style(move |_| {
                text::Style { color: Some(palette.text_primary), }
            }),
        ].align_y(Alignment::Center)).padding([8, 14])
                                     .width(Length::Fixed(320.0))
                                     .style(move |_, status| {
                                         FasciaStyle::tree_row_button(palette, is_selected, status)
                                     })
                                     .on_press(AppMessage::SelectTheme(theme_choice));
        theme_buttons = theme_buttons.push(btn);
    }
    let layout_header =
        text("Layout Options").size(16)
                              .style(move |_| text::Style { color: Some(palette.text_primary), });
    let toggle_sidebar_btn = button(
        row![
            text(if show_sidebar {
                "✓ Sidebar Visible"
            } else {
                "✕ Sidebar Hidden"
            })
            .size(13),
        ]
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleSidebar);
    let toggle_statusbar_btn = button(
        row![
            text(if show_status_bar {
                "✓ Status Bar Visible"
            } else {
                "✕ Status Bar Hidden"
            })
            .size(13),
        ]
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleStatusBar);
    let content =
        column![header,
                Space::new().height(Length::Fixed(20.0)),
                theme_header,
                Space::new().height(Length::Fixed(8.0)),
                theme_buttons,
                Space::new().height(Length::Fixed(24.0)),
                layout_header,
                Space::new().height(Length::Fixed(8.0)),
                row![toggle_sidebar_btn, toggle_statusbar_btn].spacing(10),].padding([32, 48])
                                                                            .max_width(600.0);
    scrollable(container(content).width(Length::Fill)
                                 .align_x(Alignment::Center)).into()
}

//-----------------------------------------------------------------------------------------------------------------------------

impl AppState
{
    // Subscribe to window, keyboard, and background workbench events
    pub fn subscription(&self) -> iced::Subscription<AppMessage>
    {
        let events = iced::event::listen_with(|event, status, _| {
            if matches!(event, iced::Event::Window(iced::window::Event::CloseRequested)) {
                return Some(AppMessage::RequestExit);
            }
            if let iced::Event::Mouse(mouse::Event::CursorMoved { position }) = event {
                return Some(AppMessage::CursorMoved(position));
            }
            if matches!(event, iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))) {
                return Some(AppMessage::MouseButtonReleased);
            }
            if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modifiers,
                ..
            }) = &event
            {
                if matches!(key, iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape)) {
                    return Some(AppMessage::Popup(PopupAction::CloseModal));
                }
                use iced::keyboard::{Key, key::Named};
                let delta = match key {
                    Key::Named(Named::ArrowDown) => 1,
                    Key::Named(Named::ArrowUp)   => -1,
                    _                          => 0,
                };
                if delta != 0 {
                    return Some(if status == iced::event::Status::Ignored {
                        AppMessage::ExampleSchematicKey(Cask2dAction::SelectAdjacentNode(delta))
                    } else {
                        AppMessage::Popup(PopupAction::MoveSelection(delta))
                    });
                }
                if status == iced::event::Status::Ignored && modifiers.is_empty() {
                    let action = match key {
                        Key::Named(Named::ArrowLeft)  => Some(Cask2dAction::SelectAdjacentPin(-1)),
                        Key::Named(Named::ArrowRight) => Some(Cask2dAction::SelectAdjacentPin(1)),
                        Key::Named(Named::Enter)      => Some(Cask2dAction::InspectSelection),
                        Key::Named(Named::Backspace)  => Some(Cask2dAction::PopHierarchy),
                        _                           => None,
                    };
                    if let Some(action) = action {
                        return Some(AppMessage::ExampleSchematicKey(action));
                    }
                }
                if status == iced::event::Status::Ignored
                    && let iced::keyboard::Key::Character(character) = key
                {
                    let key_str = character.to_ascii_lowercase();
                    if let Some(cmd) = CommandRegistry::FindByShortcut(&key_str, *modifiers) {
                        return Some(AppMessage::Command(cmd));
                    }
                }
            }
            return None;
        });
        let heist = self.heist.Subscription().map(AppMessage::HeistEvent);
        return iced::Subscription::batch([events, heist]);
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

/// Launches the interactive Fascia desktop GUI application.
pub fn run_app() -> iced::Result
{
    iced::application(AppState::new, AppState::update, AppState::view).title(|state: &AppState| {
        if let Some(tab) = state.tab_manager.active_tab() {
            format!("{} - Fascia", tab.title)
        } else {
            "Fascia - Native Workspace Shell".to_string()
        }
    })
    .theme(AppState::theme)
    .exit_on_close_request(false)
    .subscription(AppState::subscription)
    .window_size(Size::new(1280.0, 800.0))
    .centered()
    .run()
}

//-----------------------------------------------------------------------------------------------------------------------------
