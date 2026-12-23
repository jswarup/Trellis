// app/mod.rs ------------------------------------------------------------------------------------
//! Desktop workbench `AppState` shell, message definitions, command dispatch, and `iced` entry point.

pub mod close_flow;
pub mod math_examples;
mod sketch_jobs;
pub mod update;
pub mod view;

pub use close_flow::SketchCloseDecision;
use close_flow::PendingSketchSave;
use crate::fascia::document::{DocumentStore, IWorkbenchDocument};
pub use crate::fascia::document::TabDocument;
use crate::fascia::examples_workspace::{
    ExamplesWorkspaceAction, ExamplesWorkspaceState,
};
use crate::fascia::explorer::default_initial_dir;
use crate::fascia::geometry_view::{GeometryAction, GeometryViewerState};
use crate::fascia::output::{JobId, MathJobSource};
use crate::fascia::python_console::ConsoleExecutionResult;
use crate::fascia::{
    ActivityTab, Cask2dAction, Cask2dViewerState, CommandContext, CommandId,
    CommandRegistry, ExplorerAction, ExplorerState, FasciaTheme, HeistUiEvent,
    HeistUiRuntime, MenuAction, Plot2dAction, PopupAction, PopupState,
    PythonConsoleAction, PythonConsoleState,
    ShellAction, StatusBarInfo, TabBarAction, TabId, TabItem, TabKind, TabManager, ThemePalette, ToolBarAction, WaveformAction, WaveformState,
    WorkbenchLayout,
};
use crate::fenst::geometry::GeometryAsset;
use crate::fenst::rube_resource::DADDA_EXAMPLE_URI;
use crate::silo::{Arr, IArr, Stash};
use iced::widget::text_editor;
use iced::{Point, Size, Task, mouse};
use std::path::PathBuf;
use std::sync::Arc;

//-----------------------------------------------------------------------------------------------------------------------------

/// Keyboard shortcuts for paired Circuit + timing inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitTimingShortcut
{
    PreviousEdge,
    NextEdge,
    ToggleCursor,
    ClearProbes,
    RestartSim,
    ExtendSim,
}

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
    CircuitTimingKey(CircuitTimingShortcut),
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
    ResetSettings,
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

pub(super) const PLOT_3D_EXAMPLE_URI: &str = "example://Fresco/Plot3dSurface";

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
    _SketchSaves:            Stash<(JobId, PendingSketchSave)>,
    _CloseQueue:             Stash<TabId>,
    _ClosePrompt:            Option<TabId>,
    _CloseAfterSave:         Option<TabId>,
    _ExitAfterClose:         bool,
    _PersistSettings:        bool,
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
               _SketchSaves: Stash::New(), _CloseQueue: Stash::New(), _ClosePrompt: None,
               _CloseAfterSave: None, _ExitAfterClose: false, _PersistSettings: false }
    }
}

//-----------------------------------------------------------------------------------------------------------------------------

impl AppState
{
    // Construct AppState
    pub fn new() -> Self { Self::default() }

    // Construct AppState and load user preferences from `DefaultPath` if present
    pub fn WithPersistedSettings() -> Self
    {
        let mut state = Self { _PersistSettings: true, ..Self::default() };
        if let Some(path) = crate::fascia::settings::WorkbenchSettings::DefaultPath()
            && path.exists()
            && let Ok(loaded) = crate::fascia::settings::WorkbenchSettings::LoadFrom(&path)
        {
            state.ApplySettings(&loaded);
        }
        return state;
    }

    // Persist user preferences when running in interactive desktop mode
    pub(super) fn SavePersistedSettings(&self)
    {
        if !self._PersistSettings {
            return;
        }
        if let Some(path) = crate::fascia::settings::WorkbenchSettings::DefaultPath() {
            let _ = self.CaptureSettings().SaveTo(&path);
        }
    }

    // Capture current workbench layout and theme preferences
    pub fn CaptureSettings(&self) -> crate::fascia::settings::WorkbenchSettings
    {
        return crate::fascia::settings::WorkbenchSettings {
            theme:               self.theme,
            show_sidebar:        self.show_sidebar,
            show_bottom_tray:    self.show_bottom_tray,
            show_properties:     self.show_properties,
            sidebar_width:       self.layout.sidebar_width,
            properties_width:    self.layout.properties_width,
            bottom_tray_height:  self.layout.bottom_tray_height,
            circuit_split_ratio: self.examples_ws.CircuitSplit(),
        }.Normalized();
    }

    // Apply persisted workbench layout and theme preferences
    pub fn ApplySettings(&mut self, settings: &crate::fascia::settings::WorkbenchSettings)
    {
        let normalized = settings.clone().Normalized();
        self.theme = normalized.theme;
        self.show_sidebar = normalized.show_sidebar;
        self.show_bottom_tray = normalized.show_bottom_tray;
        self.show_properties = normalized.show_properties;
        self.layout.sidebar_width = normalized.sidebar_width;
        self.layout.properties_width = normalized.properties_width;
        self.layout.bottom_tray_height = normalized.bottom_tray_height;
        self.examples_ws.SetCircuitSplit(normalized.circuit_split_ratio);
    }

    pub fn palette(&self) -> ThemePalette { self.theme.palette() }
    pub fn Documents(&self) -> Arr<'_, (TabId, TabDocument)> { return self._Documents.Entries(); }

    pub fn Document(&self, id: TabId) -> Option<&TabDocument> { return self._Documents.Get(id); }

    pub fn DocumentCount(&self) -> u32 { return self._Documents.Len(); }

    /// Evaluates current UI and document state for command enablement.
    pub(super) fn RunnableExampleUri(&self) -> Option<&str>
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

    //---------------------------------------------------------------------------------------------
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

    pub(super) fn update_status_for_active_tab(&mut self)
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
    pub(super) fn HandlePythonConsole(&mut self, tab: Option<TabId>, action: PythonConsoleAction)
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
    pub(super) fn CompletePythonConsole(&mut self, tab: Option<TabId>, result: ConsoleExecutionResult)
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

}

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
                    if matches!(key, Key::Named(Named::Space)) {
                        return Some(AppMessage::CircuitTimingKey(CircuitTimingShortcut::ToggleCursor));
                    }
                }
                if status == iced::event::Status::Ignored
                    && let iced::keyboard::Key::Character(character) = key
                {
                    let key_str = character.to_ascii_lowercase();
                    if modifiers.is_empty() {
                        let shortcut = match key_str.as_str() {
                            "[" => Some(CircuitTimingShortcut::PreviousEdge),
                            "]" => Some(CircuitTimingShortcut::NextEdge),
                            "c" => Some(CircuitTimingShortcut::ClearProbes),
                            "r" => Some(CircuitTimingShortcut::RestartSim),
                            "e" => Some(CircuitTimingShortcut::ExtendSim),
                            _   => None,
                        };
                        if let Some(shortcut) = shortcut {
                            return Some(AppMessage::CircuitTimingKey(shortcut));
                        }
                    }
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
    iced::application(AppState::WithPersistedSettings, AppState::update, AppState::view).title(|state: &AppState| {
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
