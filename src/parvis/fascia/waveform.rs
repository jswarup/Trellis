//-- waveform.rs ----------------------------------------------------------------------------------------------------
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use crate::fenst::rube_resource::{DaddaRunError, DaddaSample, DaddaTrace, RubeTrace};
use crate::fenst::waveform::{CursorMarker, ParseWaveform, WaveformModel, WaveformRadix, WaveformSignal};
use crate::silo::{ Buff, IArr, Stash };
use crate::fascia::signal_color::SignalColorFor;
use iced::widget::{Space, button, canvas, column, container, row, scrollable, slider, text, text_input};
use iced::{Alignment, Color, Element, Length, Point, Rectangle, mouse};
use std::sync::Arc;

// Waveform-tab state, signal selection, trace binding, and timeline rendering.

const K_VISIBLE_SIGNALS: u32 = 64;
const K_WAVEFORM_ROW_HEIGHT: f32 = 28.0;

//---------------------------------------------------------------------------------------------------------------------------------

/// Empty timeline implementation used before a waveform model is available.
struct EmptyWaveform;
impl WaveformModel for EmptyWaveform
{
    fn TimeMin(&self) -> u64 { 0 }
    fn TimeMax(&self) -> u64 { 0 }

    // Signal count
    fn SignalCount(&self) -> u32 { 0 }

    // Resolve the requested waveform signal
    fn Signal(&self, _index: u32) -> Option<&dyn WaveformSignal> { None }
    fn FindSignal(&self, _name: &str) -> u32 { u32::MAX }

    // Next transition
    fn NextTransition(&self, _time: u64) -> Option<u64> { None }
    fn PreviousTransition(&self, _time: u64) -> Option<u64> { None }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaveformAction
{
    Fit,
    ZoomIn,
    ZoomOut,
    PreviousChange,
    NextChange,
    SelectSignal(u32),
    SetCursorA(u64),
    SetCursorB(u64),
    ToggleActiveMarker,
    CycleRadix,
    SetRadix(WaveformRadix),
    ClearProbes,
    RemoveProbe( u32),
    SetFilter(String),
    TogglePin(u32),
}

/// Associates a displayed waveform row with its source signal.
#[derive( Clone)]
pub(super) struct TraceBinding
{
    pub Signal: u32,
    pub Scope:  String,
    pub Net:    String,
}

//---------------------------------------------------------------------------------------------------------------------------------

/// The parsed trace and settled samples from one completed Dadda job.
pub struct DaddaRecording
{
    _Model:   Arc<dyn WaveformModel>,
    _Samples: Buff<DaddaSample>,
    _Vectors: Buff<(String, u64)>,
}

impl DaddaRecording
{
    // Prepare resources for the next rendering pass
    pub(super) fn Prepare(trace: DaddaTrace) -> Result<(String, Arc<Self>), DaddaRunError>
    {
        let     model = ParseWaveform("vcd", &trace.vcd).map_err(DaddaRunError::Failed)?;
        let     mut vectors = Stash::WithCapacity(trace.samples.Size());
        trace.samples.Arr().Traverse(|s| {
            vectors.Push((format!("{}×{}={}", s.a, s.b, s.product), s.cycle));
        });
        let     recording = Self { _Model: model.into(), _Samples: trace.samples, _Vectors: vectors.IntoBuff() };
        return Ok((trace.vcd, Arc::new(recording)));
    }

    // Prepare rube
    pub(super) fn PrepareRube(trace: RubeTrace) -> Result<(String, Arc<Self>), DaddaRunError>
    {
        let     model = ParseWaveform("vcd", &trace.vcd).map_err(DaddaRunError::Failed)?;
        let     recording = Self { _Model: model.into(), _Samples: trace.samples, _Vectors: trace.vectors };
        return Ok((trace.vcd, Arc::new(recording)));
    }

    // Construct an independent waveform viewer from the recording's shared model
    pub(super) fn View(&self) -> WaveformState { return WaveformState::New(self._Model.clone()); }

    pub(super) fn Samples(&self) -> &[DaddaSample] { return self._Samples.Arr().into(); }

    pub(super) fn Vectors(&self) -> &[(String, u64)] { return self._Vectors.Arr().into(); }
}

impl std::fmt::Debug for DaddaRecording
{
    // Format the Dadda recording's sample count for debugging
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result
    {
        return formatter.debug_struct("DaddaRecording").field("samples", &self._Samples).finish();
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Owns waveform-tab selection, visible time range, and recorded signal bindings.
#[derive(Clone)]
pub struct WaveformState
{
    _Model:          Arc<dyn WaveformModel>,
    _ViewStart:      u64,
    _ViewEnd:        u64,
    _CursorA:        u64,
    _CursorB:        u64,
    _ActiveMarker:   CursorMarker,
    _Radix:          WaveformRadix,
    _SelectedSignal: u32,
    _Error:          Option<String>,
    _Bindings:       Stash<TraceBinding>,
    _FilterQuery:    String,
    _PinnedSignals:  Stash<u32>,
}

impl WaveformState
{
    // Construct WaveformState
    pub fn New(model: Arc<dyn WaveformModel>) -> Self
    {
        let viewStart = model.TimeMin();
        let viewEnd = model.TimeMax().max(viewStart.saturating_add(1));
        Self {
            _Model:          model,
            _ViewStart:      viewStart,
            _ViewEnd:        viewEnd,
            _CursorA:        viewStart,
            _CursorB:        viewEnd,
            _ActiveMarker:   CursorMarker::MarkerA,
            _Radix:          WaveformRadix::Hex,
            _SelectedSignal: u32::MAX,
            _Error:          None,
            _Bindings:       Stash::New(),
            _FilterQuery:    String::new(),
            _PinnedSignals:  Stash::New(),
        }
    }

    // Construct from error
    pub fn FromError(error: String) -> Self
    {
        Self {
            _Model:          Arc::new(EmptyWaveform),
            _ViewStart:      0,
            _ViewEnd:        1,
            _CursorA:        0,
            _CursorB:        1,
            _ActiveMarker:   CursorMarker::MarkerA,
            _Radix:          WaveformRadix::Hex,
            _SelectedSignal: u32::MAX,
            _Error:          Some(error),
            _Bindings:       Stash::New(),
            _FilterQuery:    String::new(),
            _PinnedSignals:  Stash::New(),
        }
    }

    pub fn FilterQuery(&self) -> &str { return &self._FilterQuery; }

    pub fn IsPinned(&self, index: u32) -> bool
    {
        let mut found = false;
        self._PinnedSignals.Arr().Span(|&id| {
            if id == index {
                found = true;
                return false;
            }
            return true;
        });
        return found;
    }

    // Resolve visible signal indices with pinned signals first and optional substring filter
    pub fn VisibleSignalIndices(&self) -> Vec<u32>
    {
        let total = if self._Bindings.IsEmpty() {
            self._Model.SignalCount().min(K_VISIBLE_SIGNALS)
        } else {
            self._Bindings.Size()
        };
        let needle = self._FilterQuery.trim().to_lowercase();
        let mut pinned = Vec::new();
        let mut unpinned = Vec::new();
        let mut i = 0;
        while i < total {
            let index = if self._Bindings.IsEmpty() { i } else { self._Bindings[i].Signal };
            let matches = needle.is_empty()
                || self._Model.Signal(index).is_some_and(|s| s.FullName().to_lowercase().contains(&needle));
            if matches {
                if self.IsPinned(index) {
                    pinned.push(index);
                } else {
                    unpinned.push(index);
                }
            }
            i += 1;
        }
        pinned.extend(unpinned);
        return pinned;
    }

    pub fn Model(&self) -> &dyn WaveformModel { self._Model.as_ref() }

    // Bind the operation inputs
    pub(super) fn   Bind( &mut self, signal: u32, scope: String, net: String)
    {
        if signal >= self._Model.SignalCount() { return; }
        let     mut existing = u32::MAX;
        self._Bindings.Arr().USeg().Span( |i| {
            if self._Bindings[i].Signal == signal { existing = i; return false; }
            return true;
        });
        if existing != u32::MAX
        {
            self._Bindings[existing] = TraceBinding { Signal: signal, Scope: scope, Net: net };
            self._SelectedSignal = signal;
            return;
        }
        self._Bindings.Push( TraceBinding { Signal: signal, Scope: scope, Net: net });
        self._SelectedSignal = signal;
    }

    pub(super) fn   Bindings( &self) -> crate::silo::Arr<'_, TraceBinding>
    {
        return self._Bindings.Arr();
    }

    // Resolve the signal color, preferring the bound circuit net's color
    pub(super) fn ColorFor(&self, index: u32, is_dark: bool) -> Color
    {
        let mut color = self._Model.Signal(index).map_or(
            if is_dark { Color::WHITE } else { Color::BLACK },
            |s| SignalColorFor(s.FullName(), is_dark),
        );
        self._Bindings.Arr().Traverse(|b| {
            if b.Signal == index { color = SignalColorFor(&b.Net, is_dark); }
        });
        return color;
    }

    pub(super) fn   Color( &self, index: u32) -> Color
    {
        return self.ColorFor(index, true);
    }

    pub fn CursorTime(&self) -> u64
    {
        match self._ActiveMarker {
            CursorMarker::MarkerA => self._CursorA,
            CursorMarker::MarkerB => self._CursorB,
        }
    }

    pub fn CursorA(&self) -> u64 { self._CursorA }
    pub fn CursorB(&self) -> u64 { self._CursorB }
    pub fn DeltaTime(&self) -> u64 { self._CursorB.abs_diff(self._CursorA) }
    pub fn ActiveMarker(&self) -> CursorMarker { self._ActiveMarker }
    pub fn Radix(&self) -> WaveformRadix { self._Radix }
    pub fn SelectedSignal(&self) -> u32 { self._SelectedSignal }
    pub fn ViewStart(&self) -> u64 { self._ViewStart }
    pub fn ViewEnd(&self) -> u64 { self._ViewEnd }

    // Calculate frequency from the nonzero interval between cursor markers
    pub fn Frequency(&self) -> Option<f64>
    {
        let delta = self.DeltaTime();
        if delta == 0 {
            return None;
        }
        let timescale = self._Model.Timescale().trim();
        let stepSec = parse_timescale_seconds(timescale);
        let periodSec = (delta as f64) * stepSec;
        if periodSec > 0.0 {
            Some(1.0 / periodSec)
        } else {
            None
        }
    }

    // Apply an input event to the canvas state
    pub fn Update(&mut self, action: WaveformAction)
    {
        match action {
            WaveformAction::ClearProbes => {
                self._Bindings.Clear();
                self._SelectedSignal = u32::MAX;
            }
            WaveformAction::RemoveProbe( index) => {
                let     mut kept = Stash::New();
                self._Bindings.Arr().Traverse( |b| {
                    if b.Signal != index { kept.Push( b.clone()); }
                });
                self._Bindings = kept;
                if self._SelectedSignal == index { self._SelectedSignal = u32::MAX; }
            }
            WaveformAction::Fit => {
                self._ViewStart = self._Model.TimeMin();
                self._ViewEnd = self._Model.TimeMax().max(self._ViewStart.saturating_add(1));
                self._CursorA = self._CursorA.clamp(self._ViewStart, self._ViewEnd);
                self._CursorB = self._CursorB.clamp(self._ViewStart, self._ViewEnd);
            }
            WaveformAction::ZoomIn => self.Zoom(1, 2),
            WaveformAction::ZoomOut => self.Zoom(2, 1),
            WaveformAction::PreviousChange => self.MoveActiveCursor(false),
            WaveformAction::NextChange => self.MoveActiveCursor(true),
            WaveformAction::SelectSignal(index) => {
                if index < self._Model.SignalCount() {
                    self._SelectedSignal = index;
                }
            }
            WaveformAction::SetCursorA(time) => {
                self._CursorA = time.clamp(self._Model.TimeMin(), self._Model.TimeMax());
            }
            WaveformAction::SetCursorB(time) => {
                self._CursorB = time.clamp(self._Model.TimeMin(), self._Model.TimeMax());
            }
            WaveformAction::ToggleActiveMarker => {
                self._ActiveMarker = self._ActiveMarker.Other();
            }
            WaveformAction::CycleRadix => {
                self._Radix = self._Radix.Next();
            }
            WaveformAction::SetRadix(radix) => {
                self._Radix = radix;
            }
            WaveformAction::SetFilter(query) => {
                self._FilterQuery = query;
            }
            WaveformAction::TogglePin(index) => {
                if index >= self._Model.SignalCount() {
                    return;
                }
                if self.IsPinned(index) {
                    let mut kept = Stash::New();
                    self._PinnedSignals.Arr().Traverse(|&id| {
                        if id != index {
                            kept.Push(id);
                        }
                    });
                    self._PinnedSignals = kept;
                } else {
                    self._PinnedSignals.Push(index);
                }
            }
        }
    }

    // Adjust the camera distance or projection scale
    fn Zoom(&mut self, numerator: u64, denominator: u64)
    {
        let span = self._ViewEnd.saturating_sub(self._ViewStart).max(1);
        let newSpan = (span.saturating_mul(numerator) / denominator).max(1);
        let curTime = self.CursorTime();
        let relative = curTime.saturating_sub(self._ViewStart);
        self._ViewStart = curTime.saturating_sub(relative.saturating_mul(newSpan) / span);
        self._ViewEnd = self._ViewStart.saturating_add(newSpan);
    }

    // Move active cursor
    fn MoveActiveCursor(&mut self, forward: bool)
    {
        let index = self._SelectedSignal;
        let curTime = self.CursorTime();
        let target = if let Some( signal) = self._Model.Signal( index) {
            if forward { signal.NextChange( curTime) } else { signal.PreviousChange( curTime) }
        } else if forward {
            self._Model.NextTransition( curTime)
        } else {
            self._Model.PreviousTransition( curTime)
        };
        let nextTime = target.unwrap_or(curTime);
        match self._ActiveMarker {
            CursorMarker::MarkerA => self._CursorA = nextTime,
            CursorMarker::MarkerB => self._CursorB = nextTime,
        }
    }
}

// Parse timescale seconds
fn parse_timescale_seconds(ts: &str) -> f64
{
    let lower = ts.to_lowercase();
    let digits: String = lower.chars().take_while(|c| c.is_ascii_digit()).collect();
    let mult = digits.parse::<f64>().unwrap_or(1.0);
    let unit: String = lower.chars().skip_while(|c| c.is_ascii_digit() || c.is_whitespace()).collect();
    let unitSec = match unit.as_str() {
        "fs" => 1e-15,
        "ps" => 1e-12,
        "ns" => 1e-9,
        "us" => 1e-6,
        "ms" => 1e-3,
        "s" => 1.0,
        _ => 1e-9,
    };
    mult * unitSec
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Canvas program drawing one selected signal over the visible time range.
struct WaveformLane<'a>
{
    _Signal:    &'a dyn WaveformSignal,
    _ViewStart: u64,
    _ViewEnd:   u64,
    _CursorA:   u64,
    _CursorB:   u64,
    _Radix:     WaveformRadix,
    _Palette:   ThemePalette,
    _Color:     Color,
    _ActiveMarker: CursorMarker,
}

impl WaveformLane<'_>
{
    // Map simulation time into the visible waveform's horizontal pixel range
    fn time_to_x(&self, time: u64, width: f32) -> f32
    {
        let span = self._ViewEnd.saturating_sub(self._ViewStart).max(1) as f32;
        time.saturating_sub(self._ViewStart) as f32 * width / span
    }

    // Compute the waveform display level
    fn level(value: &str, height: f32) -> f32
    {
        match value {
            "1" => height * 0.25,
            "0" => height * 0.75,
            _ => height * 0.5,
        }
    }

    // Draw single bit
    fn draw_single_bit(&self, frame: &mut canvas::Frame, bounds: Rectangle, stroke: canvas::Stroke)
    {
        let changes = self._Signal.ChangesBetween(self._ViewStart, self._ViewEnd);
        let mut previous_time = self._ViewStart;
        let mut previous_value: &str = self._Signal.ValueAt(self._ViewStart);
        changes.USeg().Traverse(|index| {
            let (time, value) = &changes[index];
            if *time <= self._ViewStart || *time > self._ViewEnd {
                return;
            }
            let x = self.time_to_x(*time, bounds.width);
            frame.stroke(
                &canvas::Path::line(
                    Point::new(self.time_to_x(previous_time, bounds.width), Self::level(previous_value, bounds.height)),
                    Point::new(x, Self::level(previous_value, bounds.height)),
                ),
                stroke,
            );
            frame.stroke(
                &canvas::Path::line(
                    Point::new(x, Self::level(previous_value, bounds.height)),
                    Point::new(x, Self::level(value, bounds.height)),
                ),
                stroke,
            );
            previous_time = *time;
            previous_value = value.as_str();
        });
        frame.stroke(
            &canvas::Path::line(
                Point::new(self.time_to_x(previous_time, bounds.width), Self::level(previous_value, bounds.height)),
                Point::new(bounds.width, Self::level(previous_value, bounds.height)),
            ),
            stroke,
        );
    }

    // Draw multi bit
    fn draw_multi_bit(&self, frame: &mut canvas::Frame, bounds: Rectangle, stroke: canvas::Stroke)
    {
        let topY = bounds.height * 0.22;
        let botY = bounds.height * 0.78;
        let midY = bounds.height * 0.50;
        let dW = 4.0f32;

        let changes = self._Signal.ChangesBetween(self._ViewStart, self._ViewEnd);
        let mut prevX = 0.0f32;
        let mut prevVal = self._Signal.ValueAt(self._ViewStart);

        changes.USeg().Traverse(|index| {
            let (time, value) = &changes[index];
            if *time <= self._ViewStart || *time > self._ViewEnd {
                return;
            }
            let transX = self.time_to_x(*time, bounds.width);

            let leftRail = (prevX + dW).min(transX - dW);
            let rightRail = (transX - dW).max(leftRail);
            if rightRail > leftRail {
                frame.stroke(&canvas::Path::line(Point::new(leftRail, topY), Point::new(rightRail, topY)), stroke);
                frame.stroke(&canvas::Path::line(Point::new(leftRail, botY), Point::new(rightRail, botY)), stroke);
            }

            let dLeft = (transX - dW).max(0.0);
            let dRight = (transX + dW).min(bounds.width);
            frame.stroke(&canvas::Path::line(Point::new(dLeft, topY), Point::new(transX, midY)), stroke);
            frame.stroke(&canvas::Path::line(Point::new(transX, midY), Point::new(dRight, topY)), stroke);
            frame.stroke(&canvas::Path::line(Point::new(dLeft, botY), Point::new(transX, midY)), stroke);
            frame.stroke(&canvas::Path::line(Point::new(transX, midY), Point::new(dRight, botY)), stroke);

            let cellW = rightRail - leftRail;
            if cellW >= 28.0 {
                let formatted = self._Radix.Format(prevVal, self._Signal.Bits());
                let textX = (leftRail + rightRail) * 0.5;
                frame.fill_text(canvas::Text {
                    content: formatted,
                    position: Point::new(textX, midY - 5.0),
                    color: Color::from_rgb8(220, 225, 235),
                    size: 10.0.into(),
                    ..Default::default()
                });
            }

            prevX = transX;
            prevVal = value.as_str();
        });

        let tailLeft = (prevX + dW).min(bounds.width);
        if bounds.width > tailLeft {
            frame.stroke(&canvas::Path::line(Point::new(tailLeft, topY), Point::new(bounds.width, topY)), stroke);
            frame.stroke(&canvas::Path::line(Point::new(tailLeft, botY), Point::new(bounds.width, botY)), stroke);

            let cellW = bounds.width - tailLeft;
            if cellW >= 28.0 {
                let formatted = self._Radix.Format(prevVal, self._Signal.Bits());
                let textX = (tailLeft + bounds.width) * 0.5;
                frame.fill_text(canvas::Text {
                    content: formatted,
                    position: Point::new(textX, midY - 5.0),
                    color: Color::from_rgb8(220, 225, 235),
                    size: 10.0.into(),
                    ..Default::default()
                });
            }
        }
    }

    // Draw cursors
    fn draw_cursors(&self, frame: &mut canvas::Frame, bounds: Rectangle)
    {
        if self._CursorA >= self._ViewStart && self._CursorA <= self._ViewEnd {
            let xA = self.time_to_x(self._CursorA, bounds.width);
            let strokeA = canvas::Stroke::default().with_color(Color::from_rgb8(56, 189, 248)).with_width(1.5);
            frame.stroke(&canvas::Path::line(Point::new(xA, 0.0), Point::new(xA, bounds.height)), strokeA);
        }

        if self._CursorB >= self._ViewStart && self._CursorB <= self._ViewEnd {
            let xB = self.time_to_x(self._CursorB, bounds.width);
            let strokeB = canvas::Stroke::default().with_color(Color::from_rgb8(245, 158, 11)).with_width(1.5);
            frame.stroke(&canvas::Path::line(Point::new(xB, 0.0), Point::new(xB, bounds.height)), strokeB);
        }
    }
}

impl canvas::Program<WaveformAction> for WaveformLane<'_>
{
    type State = bool;

    // Apply an input event to the canvas state
    fn  update( &self, dragging: &mut bool, event: &iced::Event, bounds: Rectangle, cursor: mouse::Cursor)
        -> Option<canvas::Action<WaveformAction>>
    {
        match event
        {
            iced::Event::Mouse( mouse::Event::ButtonPressed( mouse::Button::Left)) if cursor.is_over( bounds) =>
                *dragging = true,
            iced::Event::Mouse( mouse::Event::ButtonReleased( mouse::Button::Left)) =>
            {
                *dragging = false;
                return None;
            }
            iced::Event::Window( iced::window::Event::Unfocused) | iced::Event::Mouse( mouse::Event::CursorLeft) =>
            {
                *dragging = false;
                return None;
            }
            iced::Event::Mouse( mouse::Event::CursorMoved { .. }) if *dragging => {}
            _ => return None,
        }
        if *dragging && let Some( position) = cursor.position()
        {
            let     fraction = ((position.x - bounds.x) / bounds.width.max( 1.0)).clamp( 0.0, 1.0);
            let     time = self._ViewStart.saturating_add(
                (f64::from( fraction) * self._ViewEnd.saturating_sub( self._ViewStart) as f64).round() as u64);
            let     action = if self._ActiveMarker == CursorMarker::MarkerA
                { WaveformAction::SetCursorA( time) } else { WaveformAction::SetCursorB( time) };
            return Some( canvas::Action::publish( action).and_capture());
        }
        return None;
    }

    // Show the crosshair when the pointer is inside the waveform
    fn  mouse_interaction( &self, _: &bool, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction
    {
        return if cursor.is_over( bounds) { mouse::Interaction::Crosshair } else { mouse::Interaction::default() };
    }

    // Draw the current canvas contents
    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry>
    {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), self._Palette.content_bg);
        crate::silo::USeg::FromLen( 11).Traverse( |tick| {
            let     x = bounds.width * tick as f32 / 10.0;
            frame.stroke( &canvas::Path::line( Point::new( x, 0.0), Point::new( x, bounds.height)),
                canvas::Stroke::default().with_color( self._Palette.border_subtle).with_width( 1.0));
        });
        let wave_color = self._Color;
        let stroke = canvas::Stroke::default().with_color(wave_color).with_width(1.5);

        if self._Signal.IsSingleBit() {
            self.draw_single_bit(&mut frame, bounds, stroke);
        } else {
            self.draw_multi_bit(&mut frame, bounds, stroke);
        }

        self.draw_cursors(&mut frame, bounds);
        vec![frame.into_geometry()]
    }
}

// Build the waveform view
pub fn view_waveform<'a, Message: 'static + Clone>(
    state: &'a WaveformState,
    palette: ThemePalette,
    map_action: impl Fn(WaveformAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    if let Some(error) = &state._Error {
        return container(
            column![
                text("VCD Parse Error").size(18),
                Space::new().height(Length::Fixed(8.0)),
                text(error).size(13),
            ]
            .padding(24)
            .spacing(6),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| FasciaStyle::content_container(palette))
        .into();
    }
    let model = state.Model();
    let activeMarkerStr = match state.ActiveMarker() {
        CursorMarker::MarkerA => "Marker [A]",
        CursorMarker::MarkerB => "Marker [B]",
    };
    let     control = |icon, label: &'static str, action| {
        button( row![crate::fascia::icons::ViewIcon( icon, 14.0, palette.accent), text( label).size( 12)]
            .spacing( 6).align_y( Alignment::Center))
            .padding( [5, 8]).style( move |_, status| FasciaStyle::toolbar_button( palette, status))
            .on_press( map_action( action))
    };
    let     signalCountText = if state._Bindings.IsEmpty()
        { format!( "{} signals", model.SignalCount()) }
        else { format!( "{}/{} signals", state._Bindings.Size(), model.SignalCount()) };
    let header = row![
        text("WAVEFORM").size(14),
        Space::new().width(Length::Fixed(12.0)),
        text(signalCountText).size(12),
        Space::new().width(Length::Fixed(10.0)),
        text(format!("timescale: {}", model.Timescale())).size(12),
        Space::new().width(Length::Fill),
        button(text(activeMarkerStr).size(12)).on_press(map_action(WaveformAction::ToggleActiveMarker)),
        button(text(format!("Radix: {}", state.Radix().AsStr())).size(12)).on_press(map_action(WaveformAction::CycleRadix)),
        control( crate::fascia::icons::IconId::Undo, "Previous edge", WaveformAction::PreviousChange),
        control( crate::fascia::icons::IconId::Play, "Next edge", WaveformAction::NextChange),
        control( crate::fascia::icons::IconId::Search, "−", WaveformAction::ZoomOut),
        control( crate::fascia::icons::IconId::Search, "+", WaveformAction::ZoomIn),
        control( crate::fascia::icons::IconId::Monitor, "Fit", WaveformAction::Fit),
    ]
    .spacing(5)
    .padding([8, 12])
    .align_y(Alignment::Center);

    let freqStr = if let Some(freq) = state.Frequency() {
        if freq >= 1e9 {
            format!(" ({:.2} GHz)", freq / 1e9)
        } else if freq >= 1e6 {
            format!(" ({:.2} MHz)", freq / 1e6)
        } else if freq >= 1e3 {
            format!(" ({:.2} kHz)", freq / 1e3)
        } else {
            format!(" ({:.2} Hz)", freq)
        }
    } else {
        String::new()
    };
    let ruler = row![
        text("SIGNAL").size(11),
        Space::new().width(Length::Fixed(190.0)),
        text(format!(
            "A: #{}   B: #{}   ΔT: #{}{}   View: [#{}-#{}]",
            state.CursorA(),
            state.CursorB(),
            state.DeltaTime(),
            freqStr,
            state.ViewStart(),
            state.ViewEnd()
        ))
        .size(11),
    ]
    .padding([6, 12]);

    let filterInput = text_input("Filter signals...", state.FilterQuery())
        .on_input(move |q| map_action(WaveformAction::SetFilter(q)))
        .size(11)
        .padding([3, 6])
        .width(Length::Fixed(135.0));

    let mut rows = column![].spacing(1);
    for index in state.VisibleSignalIndices() {
        let color = state.ColorFor(index, palette.is_dark());
        let signal = model.Signal(index).expect("Visible signal index is valid");
        let selected = state.SelectedSignal() == index;
        let pinned = state.IsPinned(index);
        let pinBtn = button(text(if pinned { "★" } else { "☆" }).size(11).color(color))
            .padding([3, 5])
            .style(move |_, status| FasciaStyle::tree_row_button(palette, pinned, status))
            .on_press(map_action(WaveformAction::TogglePin(index)));
        let name = format!("{} [{}]", signal.FullName(), signal.Bits());
        let signalButton = button(text(name).size(12).color(color))
            .width(Length::Fixed(226.0))
            .padding([5, 8])
            .style(move |_, status| FasciaStyle::tree_row_button(palette, selected, status))
            .on_press(map_action(WaveformAction::SelectSignal(index)));

        let rawVal = signal.ValueAt(state.CursorTime());
        let dispVal = if signal.IsSingleBit() {
            rawVal.to_string()
        } else {
            state.Radix().Format(rawVal, signal.Bits())
        };

        let waveform: Element<'a, WaveformAction> = canvas(WaveformLane {
            _Signal:       signal,
            _ViewStart:    state.ViewStart(),
            _ViewEnd:      state.ViewEnd(),
            _CursorA:      state.CursorA(),
            _CursorB:      state.CursorB(),
            _Radix:        state.Radix(),
            _Palette:      palette,
            _Color:        color,
            _ActiveMarker: state.ActiveMarker(),
        })
        .width(Length::Fill)
        .height(Length::Fixed(K_WAVEFORM_ROW_HEIGHT))
        .into();

        rows = rows.push(
            row![pinBtn, signalButton, text(dispVal).size(12).color(color).width(Length::Fixed(80.0)), waveform.map(map_action)]
                .align_y(Alignment::Center),
        );
    }
    let body = scrollable(rows.padding([2, 8])).height(Length::Fill);
    let     scrub = slider( 0.0..=1.0, (state.CursorTime().saturating_sub( model.TimeMin())) as f64
        / model.TimeMax().saturating_sub( model.TimeMin()).max( 1) as f64, move |fraction| {
        let     time = model.TimeMin().saturating_add( (fraction * model.TimeMax().saturating_sub( model.TimeMin()) as f64).round() as u64);
        map_action( if state.ActiveMarker() == CursorMarker::MarkerA { WaveformAction::SetCursorA( time) } else { WaveformAction::SetCursorB( time) })
    }).step( 0.0001);
    container(column![scrollable( row![header, filterInput].spacing(6).align_y(Alignment::Center)).direction( scrollable::Direction::Horizontal( Default::default())), ruler,
        container( scrub).padding( [0, 12]), body].height(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| FasciaStyle::content_container(palette))
        .into()
}

//-------------------------------------------------------------------------------------------------

// Build the probe dock view
pub(super) fn   ViewProbeDock<'a, Message: Clone + 'static>(
    state: &'a WaveformState, palette: ThemePalette,
    map: impl Fn( WaveformAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    use crate::fascia::icons::{ IconId, ViewIcon };
    let     mut tiles: Vec<Element<'a, Message>> = Vec::new();
    state.Bindings().Traverse( |binding| {
        let     Some( signal) = state.Model().Signal( binding.Signal) else { return; };
        let     color = state.ColorFor( binding.Signal, palette.is_dark());
        let     selected = state.SelectedSignal() == binding.Signal;
        let     value = state.Radix().Format( signal.ValueAt( state.CursorTime()), signal.Bits());
        let     tile = button( column![
            row![ViewIcon( IconId::Pin, 13.0, color), text( binding.Net.clone()).size( 11).color( color)].spacing( 6),
            text( value).size( 23).color( palette.text_primary),
            text( signal.FullName().to_string()).size( 10).color( palette.text_secondary),
        ].spacing( 3)).padding( [7, 12])
            .style( move |_, status| {
                let     mut style = FasciaStyle::toolbar_button( palette, status);
                style.border = iced::Border { color, width: if selected { 2.0 } else { 1.0 }, radius: 7.0.into() };
                style.background = Some( palette.sidebar_bg.into());
                style
            }).on_press( map( WaveformAction::SelectSignal( binding.Signal)));
        tiles.push( row![tile,
            button( ViewIcon( IconId::Close, 11.0, palette.text_secondary))
                .padding( [4, 6])
                .style( move |_, status| FasciaStyle::toolbar_button( palette, status))
                .on_press( map( WaveformAction::RemoveProbe( binding.Signal)))].spacing( 2).into());
    });
    let     values: Element<'a, Message> = if tiles.is_empty()
    {
        text( "Click a wire in the circuit above to probe its value over time.")
            .size( 11).color( palette.text_secondary).into()
    }
    else
    {
        tiles.push( button( row![
            ViewIcon( IconId::Trash, 12.0, palette.text_secondary),
            text( "Clear").size( 11)
        ].spacing( 4)).padding( [4, 8])
            .style( move |_, status| FasciaStyle::toolbar_button( palette, status))
            .on_press( map( WaveformAction::ClearProbes)).into());
        scrollable( iced::widget::Row::with_children( tiles).spacing( 8).align_y( Alignment::Center))
            .direction( scrollable::Direction::Horizontal( Default::default())).into()
    };
    return column![container( values).padding( [6, 10]),
        view_waveform( state, palette, map)].height( Length::Fill).into();
}

//-------------------------------------------------------------------------------------------------
