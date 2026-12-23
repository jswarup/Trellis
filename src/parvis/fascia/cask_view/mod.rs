//-- cask_view.rs ------------------------------------------------------------------------------------------------------
//! 2D visual canvas renderer for Cask UI hierarchies using Iced canvas.

use crate::fascia::theme::ThemePalette;
use crate::fenst::cask::{Cask, CaskRenderCommand, Color as CaskColor, LayoutAndRenderCask, Point as CaskPoint};
use crate::fenst::cask2d::{
    Cask2dColorScheme, Cask2dLayout, Cask2dLayoutMode, Cask2dNode, Cask2dOptions, Cask2dPinNode,
};
use crate::fenst::xplr::{CircuitXplr, WithCircuitAtPath};
use iced::widget::canvas::{Frame, Geometry, Path, Program, Stroke, Text};
use iced::{Color, Element, Length, Point, Rectangle, Size, mouse};
use crate::rube::engine::SimEngine;
use crate::rube::layout::Layout;
use crate::rube::vcdio::VcdModel;
use crate::silo::{Buff, IArr, Stash, USeg};
use std::path::PathBuf;

// Interactive 2D/3D circuit tabs, navigation, probing, and simulation controls.

pub mod canvas_program;
pub mod view;
pub use canvas_program::{Cask2dCanvasInteraction, Cask2dCanvasProgram};
pub(crate) use view::ViewRunSchematic;
pub use view::view_cask2d_tab;

//---------------------------------------------------------------------------------------------------------------------------------

/// Owns the rendering resources used by a circuit scene view.
#[derive(Debug, Clone)]
pub struct CaskRenderer
{
    commands: Vec<CaskRenderCommand>,
    opacity: f32,
}
impl CaskRenderer
{
    // Construct CaskRenderer
    pub fn New(commands: Vec<CaskRenderCommand>) -> Self
    {
        Self { commands, opacity: 1.0 }
    }

    // Construct from root
    pub fn FromRoot(root: &Cask, origin_x: f32, origin_y: f32) -> Self
    {
        let commands = LayoutAndRenderCask(root, origin_x, origin_y);
        Self { commands, opacity: 1.0 }
    }

    // Construct from cask2d
    pub fn FromCask2d(layout: &Cask2dLayout) -> Self
    {
        Self {
            commands: layout.Commands().to_vec(),
            opacity: 1.0,
        }
    }

    pub fn Commands(&self) -> &[CaskRenderCommand]
    {
        &self.commands
    }

    // Construct with opacity
    pub fn WithOpacity(mut self, opacity: f32) -> Self
    {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }
}

impl<Message> Program<Message> for CaskRenderer
{
    type State = ();

    // Draw the current canvas contents
    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry>
    {
        let mut frame = Frame::new(renderer, bounds.size());

        for cmd in &self.commands {
            match cmd {
                CaskRenderCommand::Rectangle { bounds: r, color, corner_radius: _ } => {
                    let rect_color = Color::from_rgba(color.r, color.g, color.b, color.a * self.opacity);
                    let top_left = Point::new(r.x, r.y);
                    let size = Size::new(r.width, r.height);
                    frame.fill_rectangle(top_left, size, rect_color);
                }
                CaskRenderCommand::Border { bounds: r, color, width, corner_radius: _ } => {
                    let border_color = Color::from_rgba(color.r, color.g, color.b, color.a * self.opacity);
                    let stroke = Stroke::default().with_color(border_color).with_width(*width);
                    let top_left = Point::new(r.x, r.y);
                    let size = Size::new(r.width, r.height);
                    frame.stroke(&Path::rectangle(top_left, size), stroke);
                }
                CaskRenderCommand::Text { bounds: r, text, color, font_size } => {
                    let text_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                    frame.fill_text(Text {
                        content: text.clone(),
                        position: Point::new(r.x, r.y),
                        color: text_color,
                        size: (*font_size).into(),
                        ..Default::default()
                    });
                }
                CaskRenderCommand::Line { start, end, color, width } => {
                    let stroke_color = Color::from_rgba(color.r, color.g, color.b, color.a * self.opacity);
                    let stroke = Stroke::default().with_color(stroke_color).with_width(*width);
                    let line_path = Path::line(Point::new(start.x, start.y), Point::new(end.x, end.y));
                    frame.stroke(&line_path, stroke);
                }
                CaskRenderCommand::Triangle { p1, p2, p3, color } => {
                    let tri_color = Color::from_rgba(color.r, color.g, color.b, color.a * self.opacity);
                    let tri_path = Path::new(|builder| {
                        builder.move_to(Point::new(p1.x, p1.y));
                        builder.line_to(Point::new(p2.x, p2.y));
                        builder.line_to(Point::new(p3.x, p3.y));
                        builder.close();
                    });
                    frame.fill(&tri_path, tri_color);
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

// Build the cask view
pub fn view_cask<'a, Message: 'static>(
    commands: Vec<CaskRenderCommand>,
    width: Length,
    height: Length,
) -> Element<'a, Message>
{
    iced::widget::canvas(CaskRenderer::New(commands))
        .width(width)
        .height(height)
        .into()
}

// Build the cask root view
pub fn view_cask_root<'a, Message: 'static>(
    root: &Cask,
    origin_x: f32,
    origin_y: f32,
    width: Length,
    height: Length,
) -> Element<'a, Message>
{
    iced::widget::canvas(CaskRenderer::FromRoot(root, origin_x, origin_y))
        .width(width)
        .height(height)
        .into()
}

// Build the cask2d view
pub fn view_cask2d<'a, Message: 'static>(
    layout: &Cask2dLayout,
    width: Length,
    height: Length,
) -> Element<'a, Message>
{
    iced::widget::canvas(CaskRenderer::FromCask2d(layout))
        .width(width)
        .height(height)
        .into()
}

//---------------------------------------------------------------------------------------------------------------------------------
// Interactive Cask 2D Viewer State & Actions

/// Derives a `Cask2dColorScheme` from the active application `ThemePalette`.
pub fn cask2d_scheme_from_palette(palette: &ThemePalette) -> Cask2dColorScheme
{
    let to_cask = |c: iced::Color| CaskColor::Rgba(c.r, c.g, c.b, c.a);
    Cask2dColorScheme {
        background_root: to_cask(palette.cask_bg_root),
        background_branch: to_cask(palette.cask_bg_module),
        background_leaf: to_cask(palette.cask_bg_subbox),
        border_color: to_cask(palette.cask_border_subtle),
        border_highlight: to_cask(palette.cask_border),
        text_primary: to_cask(palette.text_primary),
        text_secondary: to_cask(palette.text_secondary),
        accent_color: to_cask(palette.accent),
        connector_color: to_cask(palette.border_subtle),
    }
}

//-------------------------------------------------------------------------------------------------

/// Digital logic state for interactive schematic net probing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum LogicLevel
{
    #[default]
    Unknown,
    Zero,
    One,
    HighZ,
}

impl LogicLevel
{
    pub fn Color(&self) -> iced::Color
    {
        match self {
            Self::Zero => iced::Color::from_rgb(0.23, 0.51, 0.96),    // #3b82f6 Blue
            Self::One => iced::Color::from_rgb(0.13, 0.77, 0.37),     // #22c55e Green
            Self::Unknown => iced::Color::from_rgb(0.94, 0.27, 0.27), // #ef4444 Red
            Self::HighZ => iced::Color::from_rgb(0.61, 0.64, 0.69),   // #9ca3af Gray
        }
    }

    pub fn AsStr(&self) -> &'static str
    {
        match self {
            Self::Zero => "0",
            Self::One => "1",
            Self::Unknown => "X",
            Self::HighZ => "Z",
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Signal probe state attached to an active schematic view.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SchematicProbeState
{
    pub(super) _Signals:       Buff<(String, LogicLevel)>,
    pub(super) _Timestamp:     u64,
    pub(super) _OverlayActive: bool,
}

impl SchematicProbeState
{
    // Construct SchematicProbeState
    pub fn New() -> Self
    {
        Self {
            _Signals:       Buff::New(),
            _Timestamp:     0,
            _OverlayActive: false,
        }
    }

    // Construct with signal
    pub fn WithSignal(mut self, net_name: impl Into<String>, level: LogicLevel) -> Self
    {
        self.SetSignal(&net_name.into(), level);
        self
    }

    // Set signal
    pub fn SetSignal(&mut self, net_name: &str, level: LogicLevel)
    {
        let mut stash = Stash::WithCapacity(self._Signals.Size() + 1);
        let mut updated = false;
        let arr = self._Signals.Arr();
        USeg::FromLen(arr.Len()).Traverse(|i| {
            let (name, lvl) = arr.Get(i).unwrap();
            if name == net_name {
                stash.Push((name.clone(), level));
                updated = true;
            } else {
                stash.Push((name.clone(), *lvl));
            }
        });
        if !updated {
            stash.Push((net_name.to_string(), level));
        }
        self._Signals = stash.IntoBuff();
    }

    // Get signal
    pub fn GetSignal(&self, net_name: &str) -> Option<LogicLevel>
    {
        let mut found = None;
        let arr = self._Signals.Arr();
        USeg::FromLen(arr.Len()).Traverse(|i| {
            let (name, lvl) = arr.Get(i).unwrap();
            if name == net_name
                || net_name.ends_with(&format!(".{}", name))
                || name.ends_with(&format!(".{}", net_name))
            {
                found = Some(*lvl);
            }
        });
        found
    }

    // Construct from engine
    pub fn FromEngine(engine: &SimEngine, layout: &Layout) -> Self
    {
        let mut stash = Stash::New();
        let port_count = layout.Ports().Size();
        USeg::FromLen(port_count).Traverse(|p_idx| {
            let port_id = crate::rube::port::PortId::In(p_idx);
            let trig_id = engine.GetPortTrigger(port_id);
            if trig_id != u32::MAX && trig_id < engine.Triggers().Size() {
                let val = engine.GetTrigger(trig_id);
                let is_x = engine.Triggers().IsX(trig_id);
                let is_z = engine.Triggers().IsI(trig_id);
                let level = if is_z {
                    LogicLevel::HighZ
                } else if is_x {
                    LogicLevel::Unknown
                } else if (val & 1) != 0 {
                    LogicLevel::One
                } else {
                    LogicLevel::Zero
                };
                if let Some(port) = layout.Ports().Get(p_idx) {
                    let full_name = port.Name().to_string();
                    let local_name = layout.LocalPortName(port_id).to_string();
                    stash.Push((full_name, level));
                    if local_name != port.Name() {
                        stash.Push((local_name, level));
                    }
                }
            }
        });
        Self {
            _Signals:       stash.IntoBuff(),
            _Timestamp:     engine.CycleCount() as u64,
            _OverlayActive: true,
        }
    }

    // Construct from VCD
    pub fn FromVcd(model: &VcdModel, timestamp: u64) -> Self
    {
        let mut stash = Stash::New();
        let mut id_to_name: Stash<(String, String)> = Stash::New();

        // Collect variables
        fn collect_vars(scopes: crate::silo::Arr<'_, crate::rube::vcdio::VcdScope>, out: &mut Stash<(String, String)>) {
            scopes.Traverse(|s| {
                s._Vars.Arr().Traverse(|v| {
                    out.Push((v._Id.clone(), v._Name.clone()));
                });
                collect_vars(s._Scopes.Arr(), out);
            });
        }
        collect_vars(model._Scopes.Arr(), &mut id_to_name);

        let mut id_to_val: Stash<(String, LogicLevel)> = Stash::New();
        model._TimeSteps.Arr().Traverse(|ts| {
            if ts._Time <= timestamp {
                ts._Values.Arr().Traverse(|val| {
                    let lvl = match val._ValStr.as_str() {
                        "1" | "b1" => LogicLevel::One,
                        "0" | "b0" => LogicLevel::Zero,
                        "z" | "Z" | "bz" | "bZ" => LogicLevel::HighZ,
                        _ => LogicLevel::Unknown,
                    };
                    let mut found = false;
                    USeg::FromLen(id_to_val.Size()).Traverse(|i| {
                        if id_to_val[i].0 == val._Id {
                            id_to_val[i].1 = lvl;
                            found = true;
                        }
                    });
                    if !found {
                        id_to_val.Push((val._Id.clone(), lvl));
                    }
                });
            }
        });

        id_to_val.Arr().Traverse(|(id, lvl)| {
            id_to_name.Arr().Traverse(|(var_id, name)| {
                if var_id == id {
                    stash.Push((name.clone(), *lvl));
                }
            });
        });

        Self {
            _Signals:       stash.IntoBuff(),
            _Timestamp:     timestamp,
            _OverlayActive: true,
        }
    }

    #[inline] pub const fn IsOverlayActive(&self) -> bool { self._OverlayActive }
    #[inline] pub fn SetOverlayActive(&mut self, active: bool) { self._OverlayActive = active; }
    #[inline] pub fn ToggleOverlay(&mut self) { self._OverlayActive = !self._OverlayActive; }
    #[inline] pub const fn Timestamp(&self) -> u64 { self._Timestamp }
    #[inline] pub const fn SignalCount(&self) -> u32 { self._Signals.Size() }
}

//-------------------------------------------------------------------------------------------------

/// A breadcrumb segment along a schematic hierarchy path.
#[derive(Clone, Debug, PartialEq)]
pub struct BreadcrumbSegment
{
    pub(super) _Name: String,
    pub(super) _Uri:  String,
}

impl BreadcrumbSegment
{
    // Construct BreadcrumbSegment
    pub fn New(name: impl Into<String>, uri: impl Into<String>) -> Self
    {
        Self {
            _Name: name.into(),
            _Uri:  uri.into(),
        }
    }

    #[inline] pub fn Name(&self) -> &str { &self._Name }
    #[inline] pub fn Uri(&self) -> &str { &self._Uri }
}

//-------------------------------------------------------------------------------------------------

/// Saved view coordinate frame for a hierarchy level in navigation history.
#[derive(Clone, Debug, PartialEq)]
pub struct NavStackEntry
{
    pub _Uri:  String,
    pub _Zoom: f32,
    pub _Pan:  [f32; 2],
}

//-------------------------------------------------------------------------------------------------

/// User interactions and events within the 2D Cask viewer tab.
#[derive(Debug, Clone, PartialEq)]
pub enum Cask2dAction
{
    Mode(Cask2dLayoutMode),
    MaxDepth(u32),
    Zoom(f32),
    Pan(f32, f32),
    ResetView,
    FitView,
    SelectNode(Option<usize>),
    SelectPin(Option<Cask2dPinNode>),
    SelectAdjacentNode(i32),
    SelectAdjacentPin(i32),
    InspectSelection,
    SelectNet(Option<String>),
    Hover(Option<Cask2dPinNode>, Option<String>),
    OpenFile(PathBuf),
    Search(String),
    ToggleTheme,
    Refresh,
    Resize(f32, f32),
    PushHierarchy(String),
    PopHierarchy,
    NavigateBreadcrumb(usize),
    ToggleProbeOverlay,
    SetProbeSignal(String, LogicLevel),
    ClearProbe,
}

/// Document state and view parameters for an interactive 2D Cask visualization tab.
#[derive(Debug, Clone)]
pub struct Cask2dViewerState
{
    pub path:         PathBuf,
    pub uri:          String,
    pub mode:         Cask2dLayoutMode,
    pub max_depth:    u32,
    pub dark_theme:   bool,
    pub palette:      Option<ThemePalette>,
    pub layout:       Option<Cask2dLayout>,
    pub error:        Option<String>,
    pub zoom:         f32,
    pub pan:          [f32; 2],
    pub selected_idx: Option<usize>,
    pub selected_pin: Option<Cask2dPinNode>,
    pub selected_net: Option<String>,
    pub hovered_pin:  Option<Cask2dPinNode>,
    pub hovered_net:  Option<String>,
    pub search_query: String,
    pub size:         [f32; 2],
    pub history:      Vec<NavStackEntry>,
    pub probe:        SchematicProbeState,
    pub(super) _Readouts:        Buff<WireReadout>,
}

/// Display record for a probed wire's identity and current signal value.
#[derive( Clone, Debug)]
pub(super) struct WireReadout
{
    pub Net:   String,
    pub Value: String,
}

impl Cask2dViewerState
{
    // Construct Cask2dViewerState
    pub fn New(path: PathBuf) -> Self
    {
        Self::NewWithPalette(path, crate::fascia::theme::FasciaTheme::default().palette())
    }

    // Construct with palette
    pub fn NewWithPalette(path: PathBuf, palette: ThemePalette) -> Self
    {
        let path_str = path.to_string_lossy();
        let uri = if path_str.contains("://") {
            path_str.to_string()
        } else if path_str.is_empty() {
            "file://".to_string()
        } else {
            format!("file://{}", path.display())
        };
        Self::FromUriWithPalette(uri, palette)
    }

    // Construct from uri
    pub fn FromUri(uri: String) -> Self
    {
        Self::FromUriWithPalette(uri, crate::fascia::theme::FasciaTheme::default().palette())
    }

    // Construct from uri with palette
    pub fn FromUriWithPalette(uri: String, palette: ThemePalette) -> Self
    {
        let mode = if let Ok((_, branch)) = crate::fenst::XplrRegistry::New().OpenRoot(&uri) {
            if branch.Circuit().is_some() {
                Cask2dLayoutMode::CircuitSchematic
            } else {
                Cask2dLayoutMode::NestedBoxes
            }
        } else {
            Cask2dLayoutMode::NestedBoxes
        };
        let mut state = Self::NewView(uri, mode, palette);
        state.Recompute();
        return state;
    }

    // Construct view
    fn  NewView( uri: String, mode: Cask2dLayoutMode, palette: ThemePalette) -> Self
    {
        return Self {
            path: PathBuf::from(&uri),
            uri,
            mode,
            max_depth: 8,
            dark_theme: palette.is_dark(),
            palette: Some(palette),
            layout: None,
            error: None,
            zoom: 1.0,
            pan: [40.0, 40.0],
            selected_idx: None,
            selected_pin: None,
            selected_net: None,
            hovered_pin: None,
            hovered_net: None,
            search_query: String::new(),
            size: [800.0, 600.0],
            history: Vec::new(),
            probe: SchematicProbeState::New(),
            _Readouts: Buff::New(),
        };
    }

    // Set palette
    pub fn SetPalette(&mut self, palette: ThemePalette)
    {
        self.palette = Some(palette);
        self.dark_theme = palette.is_dark();
        self.Recompute();
    }

    // Rebuild layout after the view state changes
    pub fn Recompute(&mut self)
    {
        let scheme = if let Some(pal) = self.palette {
            if pal.is_dark() == self.dark_theme {
                cask2d_scheme_from_palette(&pal)
            } else if self.dark_theme {
                cask2d_scheme_from_palette(&crate::fascia::theme::FasciaTheme::WindowsDark.palette())
            } else {
                cask2d_scheme_from_palette(&crate::fascia::theme::FasciaTheme::WindowsLight.palette())
            }
        } else if self.dark_theme {
            cask2d_scheme_from_palette(&crate::fascia::theme::FasciaTheme::WindowsDark.palette())
        } else {
            cask2d_scheme_from_palette(&crate::fascia::theme::FasciaTheme::WindowsLight.palette())
        };
        let opts = Cask2dOptions::New()
            .WithMode(self.mode)
            .WithMaxDepth(self.max_depth)
            .WithColorScheme(scheme);

        match Cask2dLayout::FromUri(&self.uri, &opts) {
            Ok(layout) => {
                if let Some(idx) = self.selected_idx
                    && idx >= layout.NodeCount()
                {
                    self.selected_idx = None;
                }
                self.layout = Some(layout);
                self.error = None;
            }
            Err(e) => {
                self.error = Some(e.to_string());
            }
        }
    }

    pub fn SelectedNode(&self) -> Option<&Cask2dNode>
    {
        let idx = self.selected_idx?;
        self.layout.as_ref()?.Nodes().get(idx)
    }

    pub fn SelectedPin(&self) -> Option<&Cask2dPinNode>
    {
        self.selected_pin.as_ref()
    }

    pub fn SelectedNet(&self) -> Option<&str>
    {
        self.selected_net.as_deref()
    }

    // Look up the recorded signal readout for the selected net
    pub fn  RecordedValue( &self, net: &str) -> Option<&str>
    {
        let     mut value = None;
        self._Readouts.Arr().USeg().Span( |i| {
            if self._Readouts[i].Net == net
            {
                value = Some( self._Readouts[i].Value.as_str());
                return false;
            }
            return true;
        });
        return value;
    }

    pub fn HoveredPin(&self) -> Option<&Cask2dPinNode>
    {
        self.hovered_pin.as_ref()
    }

    pub fn HoveredNet(&self) -> Option<&str>
    {
        return self.hovered_net.as_deref()
            .or_else(|| self.hovered_pin.as_ref().map(Cask2dPinNode::NetName));
    }

    // Split the current circuit URI into navigable hierarchy segments
    pub fn Breadcrumbs(&self) -> Vec<BreadcrumbSegment>
    {
        let mut crumbs = Vec::new();
        let uri = &self.uri;
        let (scheme, rest) = if let Some(pos) = uri.find("://") {
            (&uri[..pos], &uri[pos + 3..])
        } else {
            ("", uri.as_str())
        };
        let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        let mut accum = if scheme.is_empty() { String::new() } else { format!("{}://", scheme) };
        for (i, part) in parts.iter().enumerate() {
            if i > 0 || scheme.is_empty() {
                accum.push('/');
            }
            accum.push_str(part);
            crumbs.push(BreadcrumbSegment::New(*part, accum.clone()));
        }
        if crumbs.is_empty() {
            crumbs.push(BreadcrumbSegment::New("Root", uri.clone()));
        }
        crumbs
    }

    #[inline]
    pub fn CanPop(&self) -> bool
    {
        !self.history.is_empty()
    }

    // Push hierarchy
    pub fn PushHierarchy(&mut self, child_name: &str) -> bool
    {
        let prev_uri = self.uri.clone();
        let prev_zoom = self.zoom;
        let prev_pan = self.pan;
        self.history.push(NavStackEntry {
            _Uri: prev_uri,
            _Zoom: prev_zoom,
            _Pan: prev_pan,
        });
        self.uri = format!("{}/{}", self.uri.trim_end_matches('/'), child_name);
        self.zoom = 1.0;
        self.pan = [40.0, 40.0];
        self.selected_idx = None;
        self.selected_pin = None;
        self.selected_net = None;
        self.hovered_pin = None;
        self.hovered_net = None;
        self.Recompute();
        self.layout.is_some()
    }

    // Pop hierarchy
    pub fn PopHierarchy(&mut self) -> bool
    {
        if let Some(entry) = self.history.pop() {
            self.uri = entry._Uri;
            self.zoom = entry._Zoom;
            self.pan = entry._Pan;
            self.selected_idx = None;
            self.selected_pin = None;
            self.selected_net = None;
            self.hovered_pin = None;
            self.hovered_net = None;
            self.Recompute();
            true
        } else {
            false
        }
    }

    // Navigate to breadcrumb
    pub fn NavigateToBreadcrumb(&mut self, target_idx: usize) -> bool
    {
        let crumbs = self.Breadcrumbs();
        if target_idx < crumbs.len() {
            let target_uri = crumbs[target_idx].Uri().to_string();
            if target_uri != self.uri {
                self.history.push(NavStackEntry {
                    _Uri: self.uri.clone(),
                    _Zoom: self.zoom,
                    _Pan: self.pan,
                });
                self.uri = target_uri;
                self.zoom = 1.0;
                self.pan = [40.0, 40.0];
                self.selected_idx = None;
                self.selected_pin = None;
                self.selected_net = None;
                self.hovered_pin = None;
                self.hovered_net = None;
                self.Recompute();
                return self.layout.is_some();
            }
        }
        false
    }

    // Apply an input event to the canvas state
    pub fn Update(&mut self, action: Cask2dAction)
    {
        match action {
            Cask2dAction::PushHierarchy(name) => {
                self.PushHierarchy(&name);
            }
            Cask2dAction::PopHierarchy => {
                self.PopHierarchy();
            }
            Cask2dAction::NavigateBreadcrumb(idx) => {
                self.NavigateToBreadcrumb(idx);
            }
            Cask2dAction::Mode(mode) => {
                self.mode = mode;
                self.Recompute();
            }
            Cask2dAction::MaxDepth(depth) => {
                self.max_depth = depth.clamp(1, 12);
                self.Recompute();
            }
            Cask2dAction::ToggleTheme => {
                self.dark_theme = !self.dark_theme;
                self.Recompute();
            }
            Cask2dAction::Refresh => {
                self.Recompute();
            }
            other => self.UpdateInteraction(other),
        }
    }

    // Update interaction
    fn  UpdateInteraction( &mut self, action: Cask2dAction)
    {
        match action {
            Cask2dAction::ToggleProbeOverlay => self.probe.ToggleOverlay(),
            Cask2dAction::SetProbeSignal(name, level) => self.probe.SetSignal(&name, level),
            Cask2dAction::ClearProbe => self.probe = SchematicProbeState::New(),
            Cask2dAction::Zoom(factor) => {
                self.zoom = (self.zoom * (1.0 + factor)).clamp(0.08, 8.0);
            }
            Cask2dAction::Pan(dx, dy) => {
                self.pan[0] += dx;
                self.pan[1] += dy;
            }
            Cask2dAction::ResetView => {
                self.zoom = 1.0;
                self.pan = [40.0, 40.0];
            }
            Cask2dAction::FitView => {
                if let Some(layout) = &self.layout {
                    let b = layout.Bounds();
                    if b.width > 0.0 && b.height > 0.0 && self.size[0] > 0.0 && self.size[1] > 0.0 {
                        let margin = 50.0;
                        let available_w = (self.size[0] - margin * 2.0).max(100.0);
                        let available_h = (self.size[1] - margin * 2.0).max(100.0);
                        let zx = available_w / b.width;
                        let zy = available_h / b.height;
                        let new_zoom = zx.min(zy).clamp(0.08, 3.0);
                        self.zoom = new_zoom;
                        self.pan[0] = margin / new_zoom - b.x;
                        self.pan[1] = margin / new_zoom - b.y;
                    }
                }
            }
            Cask2dAction::SelectNode(idx) => {
                self.selected_idx = idx;
                self.selected_pin = None;
                self.selected_net = None;
            }
            Cask2dAction::SelectPin(pin) => {
                self.selected_net = pin.as_ref().map(|p| p.NetName().to_string());
                self.selected_pin = pin;
                self.selected_idx = None;
            }
            Cask2dAction::SelectNet(net) => {
                self.selected_net = net;
                self.selected_pin = None;
                self.selected_idx = None;
            }
            Cask2dAction::Hover(pin, net) => {
                self.hovered_pin = pin;
                self.hovered_net = net;
            }
            Cask2dAction::Search(query) => {
                self.search_query = query;
            }
            Cask2dAction::Resize(w, h) => {
                self.size = [w, h];
            }
            Cask2dAction::OpenFile(_) | Cask2dAction::Mode(_) | Cask2dAction::MaxDepth(_)
            | Cask2dAction::Refresh | Cask2dAction::ToggleTheme | Cask2dAction::PushHierarchy(_)
            | Cask2dAction::PopHierarchy | Cask2dAction::NavigateBreadcrumb(_)
            | Cask2dAction::SelectAdjacentNode(_) | Cask2dAction::SelectAdjacentPin(_)
            | Cask2dAction::InspectSelection => {}
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// The interactive view of a retained run. Rebuilding a layout borrows the run's circuit.
pub struct RunSchematic
{
    pub(super) _View: Cask2dViewerState,
}

impl RunSchematic
{
    // Construct RunSchematic
    pub(super) fn  New( root: &dyn CircuitXplr, palette: ThemePalette) -> Self
    {
        let     mut view = Cask2dViewerState::NewView(root.Path().to_string(),
                                                    Cask2dLayoutMode::CircuitSchematic, palette);
        view.layout = Some(crate::fascia::circuit_scene::CircuitSchematic(root, &palette));
        return Self { _View: view };
    }

    pub(super) fn  Viewer( &self) -> &Cask2dViewerState
    {
        return &self._View;
    }

    // Set readouts
    pub(super) fn   SetReadouts( &mut self, readouts: Buff<WireReadout>)
    {
        self._View._Readouts = readouts;
    }

    // Update the hovered geometry highlight
    pub(super) fn   Highlight( &mut self, net: String)
    {
        self._View.UpdateInteraction( Cask2dAction::SelectNet( Some( net)));
    }

    // Inspect module
    pub(super) fn  InspectModule<T>( &self, root: &dyn CircuitXplr,
                                   inspect: impl FnOnce( &dyn CircuitXplr) -> T) -> Option<T>
    {
        let     mut path = self._View.uri.clone();
        if let Some(node) = self._View.SelectedNode()
            && node.Path() != self._View.uri
        {
            path.push('/');
            path.push_str(node.Name());
        }
        return Self::InspectPath(root, &path, inspect);
    }

    // Set palette
    pub(super) fn  SetPalette( &mut self, root: &dyn CircuitXplr, palette: ThemePalette)
    {
        if self._View.palette != Some(palette)
            && let Some(layout) = Self::Layout(root, &self._View.uri, palette)
        {
            self._View.palette = Some(palette);
            self._View.dark_theme = palette.is_dark();
            self._View.layout = Some(layout);
        }
    }

    // Apply an input event to the canvas state
    pub(super) fn  Update( &mut self, root: &dyn CircuitXplr, action: Cask2dAction)
    {
        let     palette = self._View.palette.expect("Run schematic owns its palette");
        let     target  = match action {
            Cask2dAction::PushHierarchy(name) => format!("{}/{}", self._View.uri, name),
            Cask2dAction::InspectSelection =>
            {
                let Some(node) = self._View.SelectedNode().filter(|node| node.Path() != self._View.uri)
                else { return; };
                format!("{}/{}", self._View.uri, node.Name())
            }
            Cask2dAction::SelectAdjacentNode(delta) =>
            {
                let     count = self._View.layout.as_ref().map_or(0, Cask2dLayout::NodeCount);
                let     next  = Self::Adjacent(self._View.selected_idx, count, delta);
                self._View.UpdateInteraction(Cask2dAction::SelectNode(next));
                return;
            }
            Cask2dAction::SelectAdjacentPin(delta) =>
            {
                if let Some(layout) = &self._View.layout
                {
                    let     pins = layout.Pins();
                    let     current = self._View.SelectedPin()
                        .and_then(|selected| pins.iter().position(|pin| pin == selected));
                    let     next = Self::Adjacent(current, pins.len(), delta).map(|idx| pins[idx].clone());
                    self._View.UpdateInteraction(Cask2dAction::SelectPin(next));
                }
                return;
            }
            Cask2dAction::PopHierarchy =>
            {
                let Some(entry) = self._View.history.last() else
                {
                    return;
                };
                let Some(layout) = Self::Layout(root, &entry._Uri, palette) else
                {
                    return;
                };
                let     entry = self._View.history.pop().unwrap();
                self.Show(entry._Uri, layout, entry._Zoom, entry._Pan);
                return;
            }
            Cask2dAction::NavigateBreadcrumb(index) =>
            {
                let Some(crumb) = self._View.Breadcrumbs().get(index).cloned() else { return; };
                crumb.Uri().to_string()
            }
            Cask2dAction::Refresh =>
            {
                if let Some(layout) = Self::Layout(root, &self._View.uri, palette)
                {
                    self._View.layout = Some(layout);
                }
                return;
            }
            other =>
            {
                self._View.UpdateInteraction(other);
                return;
            }
        };
        if target != self._View.uri && let Some(layout) = Self::Layout(root, &target, palette)
        {
            self._View.history.push(NavStackEntry {
                _Uri:  self._View.uri.clone(),
                _Zoom: self._View.zoom,
                _Pan:  self._View.pan,
            });
            self.Show(target, layout, 1.0, [40.0, 40.0]);
        }
    }

    // Find the adjacent selectable schematic node
    fn  Adjacent( current: Option<usize>, count: usize, delta: i32) -> Option<usize>
    {
        if count == 0
        {
            return None;
        }
        return Some(match current {
            Some(index)        => (index as i64 + i64::from(delta)).rem_euclid(count as i64) as usize,
            None if delta < 0  => count - 1,
            None              => 0,
        });
    }

    // Inspect path
    fn  InspectPath<T>( root: &dyn CircuitXplr, path: &str,
                       inspect: impl FnOnce( &dyn CircuitXplr) -> T) -> Option<T>
    {
        if path == root.Path()
        {
            return Some(inspect(root));
        }
        let     relative = path.strip_prefix(root.Path())?.strip_prefix('/')?;
        return WithCircuitAtPath(root, relative, inspect);
    }

    // Compute the schematic placement
    fn  Layout( root: &dyn CircuitXplr, path: &str, palette: ThemePalette) -> Option<Cask2dLayout>
    {
        return Self::InspectPath(root, path, |module| crate::fascia::circuit_scene::CircuitSchematic(module, &palette));
    }

    // Render the stored layout commands
    fn  Show( &mut self, path: String, layout: Cask2dLayout, zoom: f32, pan: [f32; 2])
    {
        self._View.uri = path;
        self._View.layout = Some(layout);
        self._View.zoom = zoom;
        self._View.pan = pan;
        self._View.selected_idx = None;
        self._View.selected_pin = None;
        self._View.selected_net = None;
        self._View.hovered_pin = None;
        self._View.hovered_net = None;
    }
}

