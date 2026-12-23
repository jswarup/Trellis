// tabs.rs -------------------------------------------------------------------------------------
// src/fascia/tabs.rs
use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use crate::silo::Arr;
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Background, Border, Element, Length};
use std::path::PathBuf;

// Stable tab identifiers, open-tab ownership, selection, and closing behavior.

//-------------------------------------------------------------------------------------------------
/// Unique ID for a tab in the workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);
/// Represents the nature of content displayed in the tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind
{
    Welcome,
    FileEditor,
    VcdViewer,
    PtsViewer,
    ObjViewer,
    CaskViewer,
    Cask2dViewer,
    SketchViewer,
    FrescoViewer,
    Plot2d,
    ExamplesWorkspace,
    Settings,
    PythonConsole,
    Output,
}
/// Metadata and state for an open tab.
#[derive(Debug, Clone)]
pub struct TabItem
{
    pub id:       TabId,
    pub title:    String,
    pub path:     Option<PathBuf>,
    pub kind:     TabKind,
    pub is_dirty: bool,
    pub icon:     &'static str,
}
impl TabItem
{
    // Construct welcome
    pub fn new_welcome(id: TabId) -> Self
    {
        Self { id,
               title: "Welcome".to_string(),
               path: None,
               kind: TabKind::Welcome,
               is_dirty: false,
               icon: "👋" }
    }

    // Construct settings
    pub fn new_settings(id: TabId) -> Self
    {
        Self { id,
               title: "Settings".to_string(),
               path: None,
               kind: TabKind::Settings,
               is_dirty: false,
               icon: "⚙" }
    }

    // Construct python console
    pub fn new_python_console(id: TabId) -> Self
    {
        Self { id,
               title: "Python Console".to_string(),
               path: None,
               kind: TabKind::PythonConsole,
               is_dirty: false,
               icon: "🐍" }
    }

    // Construct output
    pub fn new_output(id: TabId) -> Self
    {
        Self { id,
               title: "Output".to_string(),
               path: None,
               kind: TabKind::Output,
               is_dirty: false,
               icon: "📋" }
    }

    // Construct file
    pub fn new_file(id: TabId, path: PathBuf) -> Self
    {
        let title = path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Untitled")
                        .to_string();
        let ext = path.extension()
                      .and_then(|e| e.to_str())
                      .unwrap_or("")
                      .to_lowercase();
        let icon = match ext.as_str() {
            "rs" => "🦀",
            "toml" | "json" | "yaml" | "yml" => "⚙",
            "md" | "txt" => "📝",
            "png" | "jpg" | "svg" => "🖼",
            "html" | "css" | "js" | "ts" => "🌐",
            _ => "📄",
        };
        let (kind, icon) = match ext.as_str() {
            "vcd" => (TabKind::VcdViewer, "VCD"),
            "pts" => (TabKind::PtsViewer, "PTS"),
            "e57" => ( TabKind::PtsViewer, "E57"),
            "obj" => (TabKind::ObjViewer, "OBJ"),
            "tsketch" | "flx" | "tflx" => (TabKind::SketchViewer, "✏️"),
            _ => (TabKind::FileEditor, icon),
        };
        Self { id,
               title,
               path: Some(path),
               kind,
               is_dirty: false,
               icon }
    }

    // Construct sketch
    pub fn new_sketch(id: TabId, path: Option<PathBuf>, title: String) -> Self
    {
        Self { id,
               title,
               path,
               kind: TabKind::SketchViewer,
               is_dirty: false,
               icon: "✏️" }
    }

    // Construct fresco
    pub fn NewFresco(id: TabId, title: String) -> Self
    {
        Self { id,
               title,
               path: None,
               kind: TabKind::FrescoViewer,
               is_dirty: false,
               icon: "📐" }
    }

    // Construct plot2d
    pub fn NewPlot2d(id: TabId, title: String) -> Self
    {
        Self { id,
               title,
               path: None,
               kind: TabKind::Plot2d,
               is_dirty: false,
               icon: "📈" }
    }

    // Construct examples workspace
    pub fn NewExamplesWorkspace(id: TabId) -> Self
    {
        Self { id,
               title: "Examples".to_string(),
               path: None,
               kind: TabKind::ExamplesWorkspace,
               is_dirty: false,
               icon: "⚡" }
    }

    // Construct cask
    pub fn new_cask(id: TabId, path: PathBuf, title: String) -> Self
    {
        Self { id,
               title,
               path: Some(path),
               kind: TabKind::CaskViewer,
               is_dirty: false,
               icon: "📦" }
    }

    // Construct cask2d
    pub fn new_cask2d(id: TabId, path: PathBuf, title: String) -> Self
    {
        Self { id,
               title,
               path: Some(path),
               kind: TabKind::Cask2dViewer,
               is_dirty: false,
               icon: "🗺" }
    }
}

//-------------------------------------------------------------------------------------------------
/// Actions emitted by the tab bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabBarAction
{
    SelectTab(usize),
    CloseTab(usize),
    NewTab,
    CloseAll,
}
/// Maps a `TabItem` to its crisp vector `IconId`.
pub fn icon_for_tab(tab: &TabItem) -> IconId
{
    match tab.kind {
        TabKind::Welcome => IconId::Welcome,
        TabKind::Settings => IconId::Sliders,
        TabKind::PythonConsole => IconId::Terminal,
        TabKind::Output => IconId::OutputLog,
        TabKind::VcdViewer => IconId::Waveform,
        TabKind::PtsViewer | TabKind::ObjViewer | TabKind::CaskViewer | TabKind::Cask2dViewer => {
            IconId::Mesh3d
        }
        TabKind::SketchViewer => IconId::Sketch,
        TabKind::FrescoViewer | TabKind::Plot2d => IconId::MathFx,
        TabKind::ExamplesWorkspace => IconId::ExampleBolt,
        TabKind::FileEditor => {
            let ext = tab
                .path
                .as_ref()
                .and_then(|p| p.extension())
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            match ext.as_str() {
                "rs" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "hpp" | "html" | "css" => {
                    IconId::FileCode
                }
                "toml" | "json" | "yaml" | "yml" => IconId::Sliders,
                _ => IconId::FileText,
            }
        }
    }
}

/// Constructs the VS Code-style horizontal tab bar.
pub fn view_tab_bar<'a, Message: 'static + Clone>(tabs: Arr<'a, TabItem>,
                                                  active_index: Option<usize>,
                                                  palette: ThemePalette,
                                                  map_action: impl Fn(TabBarAction) -> Message
                                                  + Copy
                                                  + 'static)
                                                  -> Element<'a, Message>
{
    let mut tab_elements = row![].spacing(1).align_y(Alignment::Center);
    let mut index = 0u32;
    while index < tabs.Len() {
        let tab = tabs.Get(index).unwrap();
        let is_active = active_index == Some(index as usize);
        let icon_color = if is_active { palette.accent } else { palette.text_muted };
        let dirty_or_spacer: Element<'a, Message> = if tab.is_dirty {
            container(Space::new().width(Length::Fixed(6.0)).height(Length::Fixed(6.0)))
                .style(move |_| container::Style {
                    background: Some(Background::Color(palette.accent)),
                    border:     Border { radius: 3.0.into(), ..Default::default() },
                    ..Default::default()
                })
                .into()
        } else {
            Space::new().width(Length::Fixed(6.0)).into()
        };
        let close_btn = button(ViewIcon(IconId::Close, 10.0, palette.text_secondary))
            .padding([3, 5])
            .style(move |_, status| FasciaStyle::tab_close_button(palette, status))
            .on_press(map_action(TabBarAction::CloseTab(index as usize)));
        let tab_inner = row![
            ViewIcon(icon_for_tab(tab), 13.0, icon_color),
            Space::new().width(Length::Fixed(6.0)),
            text(&tab.title).size(12).style(move |_| {
                text::Style {
                    color: Some(if is_active {
                        palette.text_primary
                    } else {
                        palette.text_secondary
                    }),
                }
            }),
            Space::new().width(Length::Fixed(6.0)),
            dirty_or_spacer,
            Space::new().width(Length::Fixed(2.0)),
            close_btn,
        ]
        .align_y(Alignment::Center);
        let accent_bar = container(Space::new().width(Length::Fill).height(Length::Fixed(2.0)))
            .style(move |_| container::Style {
                background: if is_active { Some(Background::Color(palette.accent)) } else { None },
                ..Default::default()
            });
        let tab_btn = button(column![accent_bar, container(tab_inner).padding([6, 12])])
            .padding(0)
            .style(move |_, status| FasciaStyle::tab_button(palette, is_active, status))
            .on_press(map_action(TabBarAction::SelectTab(index as usize)));
        tab_elements = tab_elements.push(tab_btn);
        index += 1;
    }
    let add_btn = button(ViewIcon(IconId::Plus, 12.0, palette.text_secondary))
        .padding([4, 8])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(map_action(TabBarAction::NewTab));
    tab_elements = tab_elements.push(Space::new().width(Length::Fixed(4.0)))
                               .push(add_btn);
    let     scrollable_tabs = scrollable( tab_elements)
        .direction( scrollable::Direction::Horizontal(
            scrollable::Scrollbar::default().width( 4.0),
        ))
        .width( Length::Fill);
    let bar = row![scrollable_tabs].align_y(Alignment::Center)
                                   .width(Length::Fill);
    container(bar).width(Length::Fill)
                  .style(move |_| FasciaStyle::tab_bar_container(palette))
                  .into()
}

//-------------------------------------------------------------------------------------------------
/// Manages multi-tab state for the editor content area.
#[derive(Debug, Clone)]
pub struct TabManager
{
    tabs:         Vec<TabItem>,
    active_index: Option<usize>,
    next_id:      u64,
}
impl Default for TabManager
{
    // Construct the default TabManager
    fn default() -> Self
    {
        let mut manager = Self { tabs:         Vec::new(),
                                 active_index: None,
                                 next_id:      1, };
        manager.open_welcome();
        manager
    }
}
impl TabManager
{
    // Construct TabManager
    pub fn new() -> Self { Self::default() }
    pub fn tabs(&self) -> Arr<'_, TabItem> { self.tabs.as_slice().into() }
    pub fn active_index(&self) -> Option<usize> { self.active_index }
    pub fn active_tab(&self) -> Option<&TabItem>
    {
        self.active_index.and_then(|i| self.tabs.get(i))
    }

    // Active tab mutable
    pub fn active_tab_mut(&mut self) -> Option<&mut TabItem>
    {
        if let Some(i) = self.active_index {
            self.tabs.get_mut(i)
        } else {
            None
        }
    }

    // Allocate id
    fn allocate_id(&mut self) -> TabId
    {
        let id = TabId(self.next_id);
        self.next_id += 1;
        id
    }

    // Select tab
    pub fn select_tab(&mut self, index: usize)
    {
        if index < self.tabs.len() {
            self.active_index = Some(index);
        }
    }

    // Open welcome
    pub fn open_welcome(&mut self)
    {
        if let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::Welcome) {
            self.active_index = Some(pos);
            return;
        }
        let id = self.allocate_id();
        self.tabs.push(TabItem::new_welcome(id));
        self.active_index = Some(self.tabs.len() - 1);
    }

    // Open settings
    pub fn open_settings(&mut self)
    {
        if let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::Settings) {
            self.active_index = Some(pos);
            return;
        }
        let id = self.allocate_id();
        self.tabs.push(TabItem::new_settings(id));
        self.active_index = Some(self.tabs.len() - 1);
    }

    // Open python console
    pub fn open_python_console(&mut self) -> (usize, bool, TabId)
    {
        if let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::PythonConsole) {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        self.tabs.push(TabItem::new_python_console(id));
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        return (new_idx, true, id);
    }

    // Open output
    pub fn open_output(&mut self) -> (usize, bool, TabId)
    {
        if let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::Output) {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        self.tabs.push(TabItem::new_output(id));
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        return (new_idx, true, id);
    }

    // Open file
    pub fn open_file(&mut self, path: PathBuf) -> (usize, bool)
    {
        if let Some(pos) = self.tabs
                               .iter()
                               .position(|t| t.path.as_ref() == Some(&path))
        {
            self.active_index = Some(pos);
            return (pos, false);
        }
        let id = self.allocate_id();
        let tab = TabItem::new_file(id, path);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true)
    }

    // Open cask
    pub fn open_cask(&mut self, path: PathBuf) -> (usize, bool, TabId)
    {
        if let Some(pos) =
            self.tabs
                .iter()
                .position(|t| t.kind == TabKind::CaskViewer && t.path.as_ref() == Some(&path))
        {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        let name = path.file_name()
                       .and_then(|n| n.to_str())
                       .unwrap_or("Workspace")
                       .to_string();
        let title = format!("📦 Cask: {}", name);
        let tab = TabItem::new_cask(id, path, title);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open sketch
    pub fn open_sketch(&mut self, path: Option<PathBuf>, title: String) -> (usize, bool, TabId)
    {
        if let Some(ref p) = path
            && let Some(pos) =
                self.tabs
                    .iter()
                    .position(|t| t.kind == TabKind::SketchViewer && t.path.as_ref() == Some(p))
        {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        let tab = TabItem::new_sketch(id, path, title);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open fresco
    pub fn OpenFresco(&mut self, title: String) -> (usize, bool, TabId)
    {
        let id = self.allocate_id();
        let tab = TabItem::NewFresco(id, title);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open plot2d
    pub fn OpenPlot2d(&mut self, title: String) -> (usize, bool, TabId)
    {
        let id = self.allocate_id();
        let tab = TabItem::NewPlot2d(id, title);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open examples workspace
    pub fn OpenExamplesWorkspace(&mut self) -> (usize, bool, TabId)
    {
        if let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::ExamplesWorkspace) {
            self.active_index = Some(pos);
            return (pos, false, self.tabs[pos].id);
        }
        let id = self.allocate_id();
        let tab = TabItem::NewExamplesWorkspace(id);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open fresco resource
    pub fn OpenFrescoResource(&mut self, path: PathBuf, title: String) -> (usize, bool, TabId)
    {
        if let Some(pos) = self.tabs.iter().position(|tab| {
            tab.kind == TabKind::FrescoViewer && tab.path.as_ref() == Some(&path)
        }) {
            self.active_index = Some(pos);
            return (pos, false, self.tabs[pos].id);
        }
        let (pos, isNew, id) = self.OpenFresco(title);
        self.tabs[pos].path = Some(path);
        return (pos, isNew, id);
    }

    // Open cask2d
    pub fn open_cask2d(&mut self, path: PathBuf) -> (usize, bool, TabId)
    {
        if let Some(pos) =
            self.tabs
                .iter()
                .position(|t| t.kind == TabKind::Cask2dViewer && t.path.as_ref() == Some(&path))
        {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        let name = path.file_name()
                       .and_then(|n| n.to_str())
                       .map(|s| s.to_string())
                       .unwrap_or_else(|| {
                           let s = path.to_string_lossy();
                           if s.is_empty() { "Workspace".to_string() } else { s.into_owned() }
                       });
        let title = format!("🗺 Cask 2D: {}", name);
        let tab = TabItem::new_cask2d(id, path, title);
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open geometry tab
    pub fn open_geometry_tab(&mut self, title: String) -> (usize, bool, TabId)
    {
        let id = self.allocate_id();
        let tab = TabItem {
            id,
            title,
            path: None,
            kind: TabKind::ObjViewer,
            is_dirty: false,
            icon: "🧊",
        };
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        (new_idx, true, id)
    }

    // Open waveform
    pub fn open_waveform(&mut self, title: String, path: Option<PathBuf>) -> (usize, bool, TabId)
    {
        if let Some(ref p) = path
            && let Some(pos) = self.tabs.iter().position(|t| t.kind == TabKind::VcdViewer && t.path.as_ref() == Some(p))
        {
            self.active_index = Some(pos);
            let id = self.tabs[pos].id;
            return (pos, false, id);
        }
        let id = self.allocate_id();
        let tab = TabItem {
            id,
            title,
            path,
            kind: TabKind::VcdViewer,
            is_dirty: false,
            icon: "VCD",
        };
        self.tabs.push(tab);
        let new_idx = self.tabs.len() - 1;
        self.active_index = Some(new_idx);
        return (new_idx, true, id);
    }

    // Open new file
    pub fn open_new_file(&mut self)
    {
        let id = self.allocate_id();
        let mut tab = TabItem::new_file(id, PathBuf::from(format!("Untitled-{}", id.0)));
        tab.path = None;
        tab.is_dirty = true;
        self.tabs.push(tab);
        self.active_index = Some(self.tabs.len() - 1);
    }

    // Close tab
    pub fn close_tab(&mut self, index: usize) -> Option<TabItem>
    {
        if index >= self.tabs.len() {
            return None;
        }
        let removed = self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active_index = None;
        } else if let Some(current) = self.active_index {
            if current >= self.tabs.len() {
                self.active_index = Some(self.tabs.len() - 1);
            } else if current > index {
                self.active_index = Some(current - 1);
            }
        }
        Some(removed)
    }

    // Close all
    pub fn close_all(&mut self)
    {
        self.tabs.clear();
        self.active_index = None;
    }

    // Mark dirty
    pub fn mark_dirty(&mut self, index: usize, dirty: bool)
    {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.is_dirty = dirty;
        }
    }

    // Set file identity
    pub(super) fn SetFileIdentity(&mut self, index: usize, path: PathBuf, title: String)
    {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.path = Some(path);
            tab.title = title;
        }
    }

    // Mark active dirty
    pub fn mark_active_dirty(&mut self, dirty: bool)
    {
        if let Some(idx) = self.active_index {
            self.mark_dirty(idx, dirty);
        }
    }
}

//-------------------------------------------------------------------------------------------------
