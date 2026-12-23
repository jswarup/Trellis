// cask_view/canvas_program.rs -------------------------------------------------------------------
//! Iced Canvas program rendering and hit-testing 2D Cask schematics.

use super::*;
use crate::fascia::signal_color::{SignalColor, SignalColorFor};
use crate::fascia::theme::ThemePalette;
use crate::fenst::cask2d::Cask2dLayout;
use crate::silo::IArr;
use iced::widget::canvas::{Frame, Geometry, Path, Stroke, Text};
use iced::{Color, Point, Rectangle, Size, mouse};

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
