//-- cask_view.rs ------------------------------------------------------------------------------------------------------
//! 2D visual canvas renderer for Cask UI hierarchies using Iced canvas.

use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::signal_color::{SignalColor, SignalColorFor};
use crate::fascia::tabs::TabId;
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use crate::fenst::cask::{Cask, CaskRenderCommand, Color as CaskColor, LayoutAndRenderCask, Point as CaskPoint};
use crate::fenst::cask2d::{
    Cask2dColorScheme, Cask2dLayout, Cask2dLayoutMode, Cask2dNode, Cask2dOptions, Cask2dPinNode,
};
use crate::fenst::xplr::{CircuitXplr, WithCircuitAtPath};
use iced::widget::canvas::{Frame, Geometry, Path, Program, Stroke, Text};
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, Size, mouse};
use crate::rube::engine::SimEngine;
use crate::rube::layout::Layout;
use crate::rube::vcdio::VcdModel;
use crate::silo::{Buff, IArr, Stash, USeg};
use std::path::PathBuf;

// Interactive 2D/3D circuit tabs, navigation, probing, and simulation controls.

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
    _Signals:       Buff<(String, LogicLevel)>,
    _Timestamp:     u64,
    _OverlayActive: bool,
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
    _Name: String,
    _Uri:  String,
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
    _Readouts:        Buff<WireReadout>,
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
    _View: Cask2dViewerState,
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

//---------------------------------------------------------------------------------------------------------------------------------
// Interactive Canvas Program

/// Canvas interaction record tracking the active mouse drag and click origin.
#[derive(Debug, Clone, Default)]
pub struct Cask2dCanvasInteraction
{
    pub drag: Option<(mouse::Button, Point)>,
    pub click_origin: Option<Point>,
}

/// Borrows schematic view state to draw the canvas and translate input events.
pub struct Cask2dCanvasProgram<'a, Message, F>
{
    pub state: &'a Cask2dViewerState,
    pub palette: ThemePalette,
    pub map: F,
    pub _phantom: std::marker::PhantomData<Message>,
}

impl<'a, Message: 'static + Clone, F: Fn(Cask2dAction) -> Message + Copy + 'static>
    Cask2dCanvasProgram<'a, Message, F>
{
    // Draw grid
    fn draw_grid(&self, frame: &mut Frame, bounds: Rectangle, zoom: f32, pan: [f32; 2])
    {
        let grid_spacing = 40.0 * zoom;
        if !(12.0..=200.0).contains(&grid_spacing) {
            return;
        }
        let offset_x = (pan[0] * zoom).rem_euclid(grid_spacing);
        let offset_y = (pan[1] * zoom).rem_euclid(grid_spacing);
        let dot_color = Color::from_rgba(self.palette.border.r, self.palette.border.g, self.palette.border.b, 0.22);
        let mut x = offset_x;
        while x < bounds.width {
            let mut y = offset_y;
            while y < bounds.height {
                frame.fill_rectangle(Point::new(x, y), Size::new(1.5, 1.5), dot_color);
                y += grid_spacing;
            }
            x += grid_spacing;
        }
    }

    // Draw commands
    fn draw_commands(&self, frame: &mut Frame, layout: &Cask2dLayout, bounds: Rectangle, zoom: f32, pan: [f32; 2])
    {
        for cmd in layout.Commands() {
            match cmd {
                CaskRenderCommand::Rectangle { bounds: r, color, corner_radius: _ } => {
                    let sx = (r.x + pan[0]) * zoom;
                    let sy = (r.y + pan[1]) * zoom;
                    let sw = r.width * zoom;
                    let sh = r.height * zoom;
                    if sx + sw >= 0.0 && sx <= bounds.width && sy + sh >= 0.0 && sy <= bounds.height {
                        let rect_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                        frame.fill_rectangle(Point::new(sx, sy), Size::new(sw, sh), rect_color);
                    }
                }
                CaskRenderCommand::Border { bounds: r, color, width, corner_radius: _ } => {
                    let sx = (r.x + pan[0]) * zoom;
                    let sy = (r.y + pan[1]) * zoom;
                    let sw = r.width * zoom;
                    let sh = r.height * zoom;
                    if sx + sw >= 0.0 && sx <= bounds.width && sy + sh >= 0.0 && sy <= bounds.height {
                        let border_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                        let stroke = Stroke::default().with_color(border_color).with_width((*width * zoom).max(1.0));
                        frame.stroke(&Path::rectangle(Point::new(sx, sy), Size::new(sw, sh)), stroke);
                    }
                }
                CaskRenderCommand::Text { bounds: r, text, color, font_size } => {
                    let sx = (r.x + pan[0]) * zoom;
                    let sy = (r.y + pan[1]) * zoom;
                    let scaled_font = *font_size * zoom;
                    if scaled_font >= 4.5 && sx >= -250.0 && sx <= bounds.width + 50.0 && sy >= -50.0 && sy <= bounds.height + 50.0 {
                        let text_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                        frame.fill_text(Text {
                            content: text.clone(),
                            position: Point::new(sx, sy),
                            color: text_color,
                            size: scaled_font.into(),
                            ..Default::default()
                        });
                    }
                }
                CaskRenderCommand::Line { start, end, color, width } => {
                    let p1 = Point::new((start.x + pan[0]) * zoom, (start.y + pan[1]) * zoom);
                    let p2 = Point::new((end.x + pan[0]) * zoom, (end.y + pan[1]) * zoom);
                    let stroke_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                    let stroke = Stroke::default().with_color(stroke_color).with_width((*width * zoom).max(1.0));
                    frame.stroke(&Path::line(p1, p2), stroke);
                }
                CaskRenderCommand::Triangle { p1, p2, p3, color } => {
                    let sp1 = Point::new((p1.x + pan[0]) * zoom, (p1.y + pan[1]) * zoom);
                    let sp2 = Point::new((p2.x + pan[0]) * zoom, (p2.y + pan[1]) * zoom);
                    let sp3 = Point::new((p3.x + pan[0]) * zoom, (p3.y + pan[1]) * zoom);
                    let tri_color = Color::from_rgba(color.r, color.g, color.b, color.a);
                    let tri_path = Path::new(|builder| {
                        builder.move_to(sp1);
                        builder.line_to(sp2);
                        builder.line_to(sp3);
                        builder.close();
                    });
                    frame.fill(&tri_path, tri_color);
                }
            }
        }
    }

    // Draw highlights
    fn draw_highlights(&self, frame: &mut Frame, layout: &Cask2dLayout, zoom: f32, pan: [f32; 2])
    {
        // Draw a dark/light casing behind each route so unrelated crossings remain distinct.
        crate::silo::Arr::from( layout.Wires()).Traverse( |wire| {
            let     color = SignalColorFor( wire.NetName(), self.palette.is_dark());
            let     path = Path::new( |builder| {
                let     mut prev: Option<CaskPoint> = None;
                crate::silo::Arr::from( wire.Segments()).USeg().Traverse( |i| {
                    let     (a, b) = wire.Segments()[i as usize];
                    let     screen = |p: CaskPoint| Point::new( (p.x + pan[0]) * zoom, (p.y + pan[1]) * zoom);
                    if prev != Some( a) { builder.move_to( screen( a)); }
                    builder.line_to( screen( b));
                    prev = Some( b);
                });
            });
            frame.stroke( &path, Stroke::default().with_color( self.palette.content_bg).with_width( 6.0));
            frame.stroke( &path, Stroke::default().with_color( color).with_width( 2.2));
        });
        let query = self.state.search_query.trim().to_lowercase();
        if !query.is_empty() {
            let search_color = Color::from_rgba(1.0, 0.8, 0.2, 0.95);
            let stroke = Stroke::default().with_color(search_color).with_width(2.0);
            for node in layout.Nodes() {
                if node.Name().to_lowercase().contains(&query) {
                    let nb = node.Bounds();
                    let sx = (nb.x + pan[0]) * zoom;
                    let sy = (nb.y + pan[1]) * zoom;
                    let sw = nb.width * zoom;
                    let sh = nb.height * zoom;
                    frame.stroke(&Path::rectangle(Point::new(sx - 1.0, sy - 1.0), Size::new(sw + 2.0, sh + 2.0)), stroke);
                }
            }
        }

        let active_net = self.state.SelectedNet().or_else(|| self.state.HoveredNet());
        if let Some(net) = active_net
            && !net.is_empty()
        {
            let is_sel = self.state.SelectedNet() == Some(net);
            let stroke_width = if is_sel { 3.5 } else { 2.0 };
            let alpha = if is_sel { 1.0 } else { 0.65 };
            let identity = SignalColorFor( net, self.palette.is_dark());
            let net_color = Color::from_rgba(identity.r, identity.g, identity.b, alpha);
            let net_stroke = Stroke::default().with_color(net_color).with_width(stroke_width);
            for wire in layout.Wires() {
                if wire.NetName() == net {
                    for (p1, p2) in wire.Segments() {
                        let sx1 = (p1.x + pan[0]) * zoom;
                        let sy1 = (p1.y + pan[1]) * zoom;
                        let sx2 = (p2.x + pan[0]) * zoom;
                        let sy2 = (p2.y + pan[1]) * zoom;
                        frame.stroke(&Path::line(Point::new(sx1, sy1), Point::new(sx2, sy2)), net_stroke);
                    }
                }
            }

            let pin_halo_stroke = Stroke::default().with_color(net_color).with_width(1.8);
            for pin in layout.Pins() {
                if pin.NetName() == net {
                    let pb = pin.Bounds();
                    let px = (pb.x + pan[0]) * zoom;
                    let py = (pb.y + pan[1]) * zoom;
                    let pw = pb.width * zoom;
                    let ph = pb.height * zoom;
                    frame.stroke(&Path::rectangle(Point::new(px, py), Size::new(pw, ph)), pin_halo_stroke);
                }
            }
        }

        self.state._Readouts.Arr().Traverse( |readout| {
            let     mut drawn = false;
            crate::silo::Arr::from( layout.Wires()).Span( |wire| {
                if wire.NetName() != readout.Net { return true; }
                if let Some( (a, b)) = wire.Segments().first()
                {
                    let     width = (readout.Value.chars().count() as f32 * 7.5 + 12.0).max( 36.0);
                    let     p = Point::new(
                        (((a.x + b.x) * 0.5 + pan[0]) * zoom + 6.0).max( 2.0),
                        (((a.y + b.y) * 0.5 + pan[1]) * zoom - 25.0).max( 2.0));
                    let     selected = self.state.SelectedNet() == Some( readout.Net.as_str());
                    frame.fill_rectangle( p, Size::new( width, 22.0), self.palette.content_bg);
                    frame.stroke( &Path::rectangle( p, Size::new( width, 22.0)),
                        Stroke::default().with_color( SignalColorFor( &readout.Net, self.palette.is_dark())).with_width( if selected { 2.4 } else { 1.5 }));
                    frame.fill_text( Text { content: readout.Value.clone(), position: Point::new( p.x + 5.0, p.y + 3.0),
                        color: self.palette.text_primary, size: 12.0.into(), ..Default::default() });
                    drawn = true;
                }
                !drawn
            });
        });

        // Live Probe Signal Overlay
        if self.state.probe.IsOverlayActive() {
            for wire in layout.Wires() {
                if let Some(level) = self.state.probe.GetSignal(wire.NetName()) {
                    let probe_color = level.Color();
                    let stroke = Stroke::default().with_color(probe_color).with_width(2.5);
                    for (p1, p2) in wire.Segments() {
                        let sx1 = (p1.x + pan[0]) * zoom;
                        let sy1 = (p1.y + pan[1]) * zoom;
                        let sx2 = (p2.x + pan[0]) * zoom;
                        let sy2 = (p2.y + pan[1]) * zoom;
                        frame.stroke(&Path::line(Point::new(sx1, sy1), Point::new(sx2, sy2)), stroke);
                    }
                }
            }
            for pin in layout.Pins() {
                if let Some(level) = self.state.probe.GetSignal(pin.NetName()) {
                    let pb = pin.Bounds();
                    let px = (pb.x + pan[0]) * zoom;
                    let py = (pb.y + pan[1]) * zoom;
                    let pw = pb.width * zoom;
                    let ph = pb.height * zoom;
                    let badge_color = level.Color();
                    frame.fill_rectangle(Point::new(px, py), Size::new(pw, ph), badge_color);
                }
            }
        }
    }

    // Draw selection and tooltips
    fn draw_selection_and_tooltips(&self, frame: &mut Frame, bounds: Rectangle, zoom: f32, pan: [f32; 2])
    {
        if let Some(pin) = self.state.SelectedPin() {
            let pb = pin.Bounds();
            let px = (pb.x + pan[0]) * zoom;
            let py = (pb.y + pan[1]) * zoom;
            let pw = pb.width * zoom;
            let ph = pb.height * zoom;
            let sel_pin_stroke = Stroke::default().with_color(Color::WHITE).with_width(2.0);
            frame.stroke(&Path::rectangle(Point::new(px - 1.0, py - 1.0), Size::new(pw + 2.0, ph + 2.0)), sel_pin_stroke);
        }

        if let Some(node) = self.state.SelectedNode() {
            let nb = node.Bounds();
            let sx = (nb.x + pan[0]) * zoom;
            let sy = (nb.y + pan[1]) * zoom;
            let sw = nb.width * zoom;
            let sh = nb.height * zoom;
            let sel_stroke = Stroke::default().with_color(self.palette.accent).with_width(2.5);
            frame.stroke(&Path::rectangle(Point::new(sx - 2.0, sy - 2.0), Size::new(sw + 4.0, sh + 4.0)), sel_stroke);
        }

        if let Some(pin) = self.state.HoveredPin() {
            let pb = pin.Bounds();
            let tip_x = ((pb.x + pan[0]) * zoom + 12.0).min(bounds.width - 200.0).max(4.0);
            let tip_y = ((pb.y + pan[1]) * zoom - 44.0).max(4.0);
            let probe_info = self.state.probe.GetSignal(pin.NetName());
            let recorded_val = self.state.RecordedValue(pin.NetName());
            let tip_h = if probe_info.is_some() || recorded_val.is_some() { 44.0 } else { 32.0 };
            let tip_box = Rectangle::new(Point::new(tip_x - 4.0, tip_y - 2.0), Size::new(190.0, tip_h));
            frame.fill_rectangle(tip_box.position(), tip_box.size(), Color::from_rgba(0.1, 0.12, 0.16, 0.94));
            frame.stroke(&Path::rectangle(tip_box.position(), tip_box.size()), Stroke::default().with_color(self.palette.accent).with_width(1.0));
            frame.fill_text(Text {
                content: format!("{}.{} [{:?}]", pin.ModuleName(), pin.PortName(), pin.Direction()),
                position: Point::new(tip_x, tip_y),
                color: Color::WHITE,
                size: 11.0.into(),
                ..Default::default()
            });
            frame.fill_text(Text {
                content: format!("Net: {}", pin.NetName()),
                position: Point::new(tip_x, tip_y + 14.0),
                color: Color::from_rgba(0.7, 0.85, 1.0, 0.95),
                size: 10.0.into(),
                ..Default::default()
            });
            if let Some(level) = probe_info {
                frame.fill_text(Text {
                    content: format!("Live Value: {}", level.AsStr()),
                    position: Point::new(tip_x, tip_y + 28.0),
                    color: level.Color(),
                    size: 10.0.into(),
                    ..Default::default()
                });
            } else if let Some(val) = recorded_val {
                frame.fill_text(Text {
                    content: format!("Recorded: {val}"),
                    position: Point::new(tip_x, tip_y + 28.0),
                    color: Color::from_rgba(0.7, 0.95, 0.75, 0.95),
                    size: 10.0.into(),
                    ..Default::default()
                });
            }
        }
        else if let Some( net) = self.state.HoveredNet()
            && let Some( layout) = &self.state.layout
        {
            let     mut found_idx: Option<usize> = None;
            crate::silo::Arr::from( layout.Wires()).USeg().Span( |i| {
                if layout.Wires()[i as usize].NetName() == net { found_idx = Some( i as usize); return false; }
                return true;
            });
            if let Some( wire) = found_idx.and_then( |i| layout.Wires().get( i))
                && let Some( (a, b)) = wire.Segments().first()
            {
                let     route = format!( "{}.{} -> {}.{}", wire.DriverModule(), wire.DriverPort(),
                    wire.SinkModule(), wire.SinkPort());
                let     recorded = self.state.RecordedValue( net);
                let     detail = if let Some( val) = recorded { format!( "Recorded: {val}") }
                    else { "Click wire to probe".to_string() };
                let     box_w = ((route.chars().count().max( net.chars().count() + 5)) as f32 * 6.5 + 16.0)
                    .clamp( 180.0, 320.0);
                let     tip_x = (((a.x + b.x) * 0.5 + pan[0]) * zoom + 10.0)
                    .min( (bounds.width - box_w - 6.0).max( 4.0)).max( 4.0);
                let     tip_y = (((a.y + b.y) * 0.5 + pan[1]) * zoom - 52.0).max( 4.0);
                let     tip_box = Rectangle::new( Point::new( tip_x - 4.0, tip_y - 2.0), Size::new( box_w, 46.0));
                let     net_color = SignalColor( net);
                frame.fill_rectangle( tip_box.position(), tip_box.size(), Color::from_rgba( 0.1, 0.12, 0.16, 0.94));
                frame.stroke( &Path::rectangle( tip_box.position(), tip_box.size()),
                    Stroke::default().with_color( net_color).with_width( 1.2));
                frame.fill_text( Text { content: format!( "Net: {net}"), position: Point::new( tip_x, tip_y),
                    color: net_color, size: 11.0.into(), ..Default::default() });
                frame.fill_text( Text { content: route, position: Point::new( tip_x, tip_y + 14.0),
                    color: Color::WHITE, size: 10.0.into(), ..Default::default() });
                frame.fill_text( Text { content: detail, position: Point::new( tip_x, tip_y + 28.0),
                    color: if recorded.is_some() { Color::from_rgba( 0.7, 0.95, 0.75, 0.95) }
                        else { Color::from_rgba( 0.7, 0.85, 1.0, 0.9) },
                    size: 10.0.into(), ..Default::default() });
            }
        }
    }

    // Handle click
    fn handle_click(&self, orig: Point, pos: Point) -> Option<Cask2dAction>
    {
        let dist = ((pos.x - orig.x).powi(2) + (pos.y - orig.y).powi(2)).sqrt();
        if dist >= 6.0 {
            return None;
        }
        let layout = self.state.layout.as_ref()?;
        let world_x = pos.x / self.state.zoom - self.state.pan[0];
        let world_y = pos.y / self.state.zoom - self.state.pan[1];
        let click_pt = CaskPoint::New(world_x, world_y);

        if let Some(pin) = layout.FindPinAt(click_pt) {
            return Some(Cask2dAction::SelectPin(Some(pin.clone())));
        }
        if let Some(wire) = layout.FindWireAt(click_pt, 6.0) {
            return Some(Cask2dAction::SelectNet(Some(wire.NetName().to_string())));
        }
        let hit = layout.FindNodeIndexAt(click_pt);
        Some(Cask2dAction::SelectNode(hit))
    }

    // Handle hover
    fn handle_hover(&self, pos: Point) -> Option<Cask2dAction>
    {
        let layout = self.state.layout.as_ref()?;
        let world_x = pos.x / self.state.zoom - self.state.pan[0];
        let world_y = pos.y / self.state.zoom - self.state.pan[1];
        let hover_pt = CaskPoint::New(world_x, world_y);
        let pin = layout.FindPinAt(hover_pt).cloned();
        let net = if pin.is_none() {
            layout.FindWireAt(hover_pt, 6.0).map(|w| w.NetName().to_string())
        } else {
            None
        };
        if pin != self.state.hovered_pin || net != self.state.hovered_net {
            Some(Cask2dAction::Hover(pin, net))
        } else {
            None
        }
    }
}

impl<'a, Message: 'static + Clone, F: Fn(Cask2dAction) -> Message + Copy + 'static> Program<Message>
    for Cask2dCanvasProgram<'a, Message, F>
{
    type State = Cask2dCanvasInteraction;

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
        let bg_color = self.palette.content_bg;
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), bg_color);

        let Some(layout) = &self.state.layout else {
            return vec![frame.into_geometry()];
        };

        let zoom = self.state.zoom;
        let pan = self.state.pan;

        self.draw_grid(&mut frame, bounds, zoom, pan);
        self.draw_commands(&mut frame, layout, bounds, zoom, pan);
        self.draw_highlights(&mut frame, layout, zoom, pan);
        self.draw_selection_and_tooltips(&mut frame, bounds, zoom, pan);

        vec![frame.into_geometry()]
    }

    // Apply an input event to the canvas state
    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<iced::widget::Action<Message>>
    {
        let is_over = cursor.is_over(bounds);
        let publish = |action| Some(iced::widget::Action::publish((self.map)(action)).and_capture());

        match event {
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if is_over => {
                let lines = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 25.0,
                };
                let zoom_delta = (lines * 0.12).clamp(-0.4, 0.4);
                publish(Cask2dAction::Zoom(zoom_delta))
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(button)) if is_over => {
                if let Some(pos) = cursor.position_in(bounds) {
                    state.drag = Some((*button, pos));
                    state.click_origin = Some(pos);
                    Some(iced::widget::Action::capture())
                } else {
                    None
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(button)) => {
                let had_drag = state.drag.take();
                let click_orig = state.click_origin.take();

                if *button == mouse::Button::Left
                    && let (Some((mouse::Button::Left, _)), Some(orig), Some(pos)) =
                        (had_drag, click_orig, cursor.position_in(bounds))
                    && let Some(act) = self.handle_click(orig, pos)
                {
                    return publish(act);
                }
                None
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some((btn, prev)) = state.drag
                    && let Some(pos) = cursor.position_in(bounds)
                {
                    state.drag = Some((btn, pos));
                    let dx = pos.x - prev.x;
                    let dy = pos.y - prev.y;
                    if btn == mouse::Button::Middle
                        || btn == mouse::Button::Right
                        || (btn == mouse::Button::Left && (dx.abs() + dy.abs()) > 1.0)
                    {
                        let world_dx = dx / self.state.zoom;
                        let world_dy = dy / self.state.zoom;
                        return publish(Cask2dAction::Pan(world_dx, world_dy));
                    }
                }
                if is_over
                    && let Some(pos) = cursor.position_in(bounds)
                    && let Some(hover_act) = self.handle_hover(pos)
                {
                    return publish(hover_act);
                }
                None
            }
            iced::Event::Window(iced::window::Event::RedrawRequested(_))
                if self.state.size != [bounds.width, bounds.height]
                    && bounds.width > 0.0
                    && bounds.height > 0.0 =>
            {
                publish(Cask2dAction::Resize(bounds.width, bounds.height))
            }
            _ => None,
        }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------
// Full Interactive Tab View

// Build the circuit schematic tab view with mapped workbench actions
pub fn view_cask2d_tab<'a, Message: 'static + Clone>(
    _id: TabId,
    state: &'a Cask2dViewerState,
    palette: ThemePalette,
    map_action: impl Fn(Cask2dAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    return ViewCask2d(state, false, palette, map_action);
}

// Build the run schematic view
pub(super) fn  ViewRunSchematic<'a, Message: 'static + Clone>(
    schematic: &'a RunSchematic,
    palette: ThemePalette,
    mapAction: impl Fn(Cask2dAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    return ViewCask2d(schematic.Viewer(), true, palette, mapAction);
}

// Build the cask2d view
fn  ViewCask2d<'a, Message: 'static + Clone>(
    state: &'a Cask2dViewerState,
    retained: bool,
    palette: ThemePalette,
    map_action: impl Fn(Cask2dAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    if let Some(error) = &state.error {
        return container(
            column![
                text("Unable to layout Cask 2D tree").size(18).style(move |_| text::Style {
                    color: Some(palette.accent),
                }),
                Space::new().height(Length::Fixed(8.0)),
                text(error).size(13).style(move |_| text::Style {
                    color: Some(palette.text_secondary),
                }),
                Space::new().height(Length::Fixed(12.0)),
                button("Retry").padding([6, 12]).on_press(map_action(Cask2dAction::Refresh))
            ]
            .padding(24)
            .spacing(6),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| FasciaStyle::content_container(palette))
        .into();
    }

    // Top Controls Bar
    let zoom_group = row![
        button(text("-").size(12))
            .padding([3, 7])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(Cask2dAction::Zoom(-0.2))),
        text(format!("{:.0}%", state.zoom * 100.0)).size(12).style(move |_| text::Style {
            color: Some(palette.text_secondary),
        }),
        button(text("+").size(12))
            .padding([3, 7])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(Cask2dAction::Zoom(0.2))),
        button(text("Fit").size(11))
            .padding([3, 8])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(Cask2dAction::FitView)),
        button(text("1:1").size(11))
            .padding([3, 8])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(Cask2dAction::ResetView)),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let theme_btn = button(text(if state.dark_theme { "Dark" } else { "Light" }).size(11))
        .padding([3, 8])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(map_action(Cask2dAction::ToggleTheme));

    let refresh_btn = button(text("Refresh").size(11))
        .padding([3, 8])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(map_action(Cask2dAction::Refresh));

    let search_box = text_input("Filter nodes...", &state.search_query)
        .size(12)
        .padding([3, 6])
        .width(if retained { Length::Fill } else { Length::Fixed(160.0) })
        .on_input(move |q| map_action(Cask2dAction::Search(q)));

    let toolbar = if retained {
        row![zoom_group, refresh_btn, search_box]
    } else {
        row![
            text("SCHEMATIC").size(12).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            Space::new().width(Length::Fixed(12.0)),
            zoom_group,
            Space::new().width(Length::Fixed(12.0)),
            theme_btn,
            refresh_btn,
            Space::new().width(Length::Fill),
            search_box,
        ]
    }
    .padding([5, 10])
    .spacing(6)
    .align_y(Alignment::Center);

    let toolbar_container = container(toolbar)
        .width(Length::Fill)
        .style(move |_| FasciaStyle::menubar_container(palette));

    // Breadcrumb Navigation & Probe Toolbar Bar
    let mut crumbs_row = row![
        text("📍").size(11),
        Space::new().width(Length::Fixed(4.0)),
    ].spacing(4).align_y(Alignment::Center);

    if state.CanPop() {
        crumbs_row = crumbs_row.push(
            button(text("⬅ Back").size(11))
                .padding([2, 6])
                .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                .on_press(map_action(Cask2dAction::PopHierarchy))
        );
    }

    let crumbs = state.Breadcrumbs();
    let first = if retained {
        crumbs.iter().position(|crumb| state.path.as_os_str() == crumb.Uri()).unwrap_or(0)
    } else {
        0
    };
    for (idx, crumb) in crumbs.iter().enumerate().skip(first) {
        let is_last = idx == crumbs.len() - 1;
        crumbs_row = crumbs_row.push(
            button(text(crumb.Name().to_string()).size(11).style(move |_| text::Style {
                color: if is_last { Some(palette.accent) } else { Some(palette.text_primary) },
            }))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(Cask2dAction::NavigateBreadcrumb(idx)))
        );
        if !is_last {
            crumbs_row = crumbs_row.push(text("›").size(11).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }));
        }
    }

    let probe_btn = button(
        text(if state.probe.IsOverlayActive() { "🟢 Probe ON" } else { "⚪ Probe OFF" }).size(11)
    )
    .padding([2, 6])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(map_action(Cask2dAction::ToggleProbeOverlay));

    crumbs_row = crumbs_row.push(Space::new().width(Length::Fill));
    if retained
    {
        crumbs_row = crumbs_row.push( row![
            ViewIcon( IconId::Pin, 14.0, palette.accent),
            text( "Click wires to probe").size( 11).color( palette.text_secondary)
        ].spacing( 6).align_y( Alignment::Center));
    }
    else
    {
        crumbs_row = crumbs_row.push(probe_btn);
    }

    let breadcrumbs_container = container(if retained {
        iced::widget::scrollable(crumbs_row)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()))
            .into()
    } else {
        Element::from(crumbs_row)
    })
        .width(Length::Fill)
        .padding([3, 10])
        .style(move |_| FasciaStyle::toolbar_container(palette));

    // Canvas element
    let canvas_element = iced::widget::canvas(Cask2dCanvasProgram {
        state,
        palette,
        map: map_action,
        _phantom: std::marker::PhantomData,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    // Bottom Inspector / Status Strip
    let bottom_content: Element<'_, Message> = if let Some(pin) = state.SelectedPin() {
        let dir_str = match pin.Direction() {
            crate::fenst::PortDirection::In => "InPort (West)",
            crate::fenst::PortDirection::Out => "OutPort (East)",
            crate::fenst::PortDirection::InOut => "InOutPort",
        };
        let net_info = if pin.NetName().is_empty() {
            "Net: unconnected".to_string()
        } else {
            format!("Net: {}", pin.NetName())
        };
        row![
            ViewIcon(IconId::Pin, 13.0, palette.accent),
            Space::new().width(Length::Fixed(4.0)),
            text(format!("{}.{}", pin.ModuleName(), pin.PortName())).size(13).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            Space::new().width(Length::Fixed(10.0)),
            text(dir_str).size(11).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }),
            Space::new().width(Length::Fixed(10.0)),
            text(net_info).size(11).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            Space::new().width(Length::Fixed(10.0)),
            text(format!("Pos: ({:.1}, {:.1})", pin.Point().x, pin.Point().y)).size(11).style(move |_| text::Style {
                color: Some(palette.text_muted),
            }),
            Space::new().width(Length::Fill),
            button(ViewIcon(IconId::Close, 11.0, palette.text_muted))
                .padding([3, 6])
                .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                .on_press(map_action(Cask2dAction::SelectPin(None))),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else if let Some(net) = state.SelectedNet() {
        row![
            ViewIcon(IconId::ExampleBolt, 13.0, palette.accent),
            Space::new().width(Length::Fixed(4.0)),
            text(format!("Net: {}", net)).size(13).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            Space::new().width(Length::Fill),
            button(ViewIcon(IconId::Close, 11.0, palette.text_muted))
                .padding([3, 6])
                .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                .on_press(map_action(Cask2dAction::SelectNet(None))),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    } else if let Some(node) = state.SelectedNode() {
        let is_leaf = node.IsLeaf();
        let path = PathBuf::from(node.Path());

        let icon_id = if is_leaf { IconId::FileText } else { IconId::FolderClosed };
        let mut row_elems = row![
            ViewIcon(icon_id, 13.0, palette.accent),
            Space::new().width(Length::Fixed(4.0)),
            text(node.Name()).size(13).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            Space::new().width(Length::Fixed(10.0)),
            text(format!("Depth {} • {:.0}×{:.0}", node.Depth(), node.Bounds().width, node.Bounds().height))
                .size(11)
                .style(move |_| text::Style {
                    color: Some(palette.text_secondary),
                }),
            Space::new().width(Length::Fixed(10.0)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if !retained {
            row_elems = row_elems.push(text(node.Path()).size(11).style(move |_| text::Style {
                color: Some(palette.text_muted),
            }));
        }
        row_elems = row_elems.push(Space::new().width(Length::Fill));

        if retained && node.Path() != state.uri {
            row_elems = row_elems.push(
                button(text("Inspect module").size(11))
                    .padding([2, 8])
                    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                    .on_press(map_action(Cask2dAction::PushHierarchy(node.Name().to_string()))),
            );
        } else if !retained && is_leaf {
            row_elems = row_elems.push(
                button(
                    row![ViewIcon(IconId::FileText, 11.0, palette.text_secondary), Space::new().width(4), text("Open File").size(11)]
                        .align_y(Alignment::Center),
                )
                    .padding([3, 8])
                    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                    .on_press(map_action(Cask2dAction::OpenFile(path))),
            );
        }

        row_elems = row_elems.push(
            button(ViewIcon(IconId::Close, 11.0, palette.text_muted))
                .padding([3, 6])
                .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                .on_press(map_action(Cask2dAction::SelectNode(None))),
        );

        row_elems.into()
    } else if retained {
        text("↑ ↓ Select module · ← → Select pin · Enter Inspect · Backspace Back")
            .size(11)
            .style(move |_| text::Style { color: Some(palette.text_secondary) })
            .into()
    } else if let Some(layout) = &state.layout {
        row![
            text(format!(
                "{} nodes ({} branches, {} leaves) • Max depth: {} • Canvas: {:.0}×{:.0}",
                layout.NodeCount(),
                layout.BranchCount(),
                layout.LeafCount(),
                layout.MaxDepth(),
                layout.Bounds().width,
                layout.Bounds().height
            ))
            .size(11)
            .style(move |_| text::Style {
                color: Some(palette.text_muted),
            }),
            Space::new().width(Length::Fill),
            text("💡 Click node to inspect • Drag or right-click to pan • Wheel to zoom")
                .size(11)
                .style(move |_| text::Style {
                    color: Some(palette.text_muted),
                }),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        text("Ready").size(11).into()
    };

    let bottom_bar = container(bottom_content)
        .width(Length::Fill)
        .padding([4, 10])
        .style(move |_| FasciaStyle::status_bar_container(palette));

    column![toolbar_container, breadcrumbs_container, canvas_element, bottom_bar]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

//---------------------------------------------------------------------------------------------------------------------------------
