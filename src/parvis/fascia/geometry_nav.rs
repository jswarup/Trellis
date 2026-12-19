// geometry_nav.rs --------------------------------------------------------------------------------
//! Camera-relative navigation dial. Drawing and hit testing share the same projected handles.

use crate::fascia::camera::ViewCamera;
use crate::fascia::geometry_view::{ DragTool, GeometryAction };
use crate::fascia::icons::{ IconId, ViewIcon };
use crate::fascia::theme::{ FasciaStyle, ThemePalette };
use crate::silo::{ MutArr, USeg };
use glam::{ Quat, Vec3 };
use iced::widget::canvas::{ self, Frame, Geometry, Path, Stroke };
use iced::widget::{ button, column, row, text };
use iced::{ Alignment, Color, Element, Event, Length, Point, Rectangle, mouse };

// Interactive camera compass, axis handles, and navigation dial state.

//-------------------------------------------------------------------------------------------------

// Build the camera navigation controls
pub(super) fn   Navigation<'a, Message: Clone + 'static>(
    camera: ViewCamera, selected: DragTool, palette: ThemePalette,
    map: impl Fn( GeometryAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let     tool = |mode, icon, label: &'static str| {
        let     active = mode == selected;
        let     color  = if active { palette.accent } else { palette.text_primary };
        button( column![ViewIcon( icon, 18.0, color), text( label).size( 11)]
            .spacing( 4).width( Length::Fill).align_x( Alignment::Center))
            .width( Length::Fill).padding( 6)
            .style( move |_, status| {
                let     mut style = FasciaStyle::toolbar_button( palette, status);
                if active
                {
                    style.background = Some( palette.selected_bg.into());
                    style.border.color = palette.accent;
                    style.border.width = 1.0;
                }
                style
            })
            .on_press( map( GeometryAction::Tool( mode)))
    };
    let     dial: Element<'a, GeometryAction> = iced::widget::canvas( Compass {
        _Camera:    camera,
        _Palette:   palette,
    }).width( Length::Fill).height( 156).into();
    column![
        text( "Navigation").size( 14),
        dial.map( map),
        text( "Drag to orbit or click an axis").size( 11).color( palette.text_secondary),
        row![tool( DragTool::Orbit, IconId::Orbit, "Orbit"),
             tool( DragTool::Pan, IconId::Pan, "Pan"),
             tool( DragTool::Zoom, IconId::Search, "Zoom")].spacing( 4),
    ].spacing( 7).into()
}

//-------------------------------------------------------------------------------------------------

/// Canvas program for the geometry viewer's camera-orientation compass.
struct Compass
{
    _Camera:    ViewCamera,
    _Palette:   ThemePalette,
}

/// Interactive navigation handle associated with a camera direction.
#[derive( Clone, Copy)]
struct Handle
{
    _Axis:      u32,
    _Position:  Point,
    _Depth:     f32,
}

const RADIUS: f32 = 56.0;

// Compute camera navigation handle positions
fn  Handles( camera: ViewCamera, center: Point) -> [Handle; 6]
{
    let     view = Quat::from_array( camera.Orientation()).conjugate();
    let     mut handles = std::array::from_fn( |i| {
        let     direction = [Vec3::Z, Vec3::X, Vec3::Y][i % 3];
        let     v = view * if i < 3 { direction } else { -direction };
        Handle {
            _Axis:      i as u32,
            _Position:  Point::new( center.x + RADIUS * v.x, center.y - RADIUS * v.y),
            _Depth:     v.z,
        }
    });
    MutArr::from( &mut handles).QSort( |a, b| a._Depth < b._Depth);
    handles
}

// Check navigation handle visibility
fn  Visible( handles: &[Handle; 6], i: u32) -> bool
{
    let     p = handles[i as usize]._Position;
    USeg::WithLen( i + 1, 5 - i).Span( |j| p.distance( handles[j as usize]._Position) > 19.0)
}

// Find the navigation handle under the pointer
fn  Hit( handles: &[Handle; 6], point: Point) -> u32
{
    let     mut hit = u32::MAX;
    USeg::FromLen( 6).Traverse( |i| {
        let     h = handles[i as usize];
        if point.distance( h._Position) <= 13.0 && Visible( handles, i)
        {
            hit = h._Axis;
        }
    });
    hit
}

// Snap axis
pub(super) fn   SnapAxis( camera: ViewCamera, center: Point, point: Point) -> u32
{
    let     handles = Handles( camera, center);
    let     axis = Hit( &handles, point);
    // When looking straight down an axis the far handle is hidden. Click again to flip.
    if axis == handles[5]._Axis && handles[5]._Depth > 0.9999
    {
        return ( axis + 3) % 6;
    }
    axis
}

//-------------------------------------------------------------------------------------------------

/// Tracks pointer interaction for the geometry navigation dial.
struct DialState
{
    _Drag:      Option<Point>,
    _Hover:     u32,
    _Pressed:   u32,
}

impl Default for DialState
{
    // Construct the default DialState
    fn  default() -> Self
    {
        Self { _Drag: None, _Hover: u32::MAX, _Pressed: u32::MAX }
    }
}

impl canvas::Program<GeometryAction> for Compass
{
    type State = DialState;

    // Apply an input event to the canvas state
    fn  update( &self, state: &mut Self::State, event: &Event, bounds: Rectangle, cursor: mouse::Cursor)
        -> Option<canvas::Action<GeometryAction>>
    {
        match event
        {
            Event::Mouse( mouse::Event::ButtonPressed( mouse::Button::Left)) if cursor.is_over( bounds) =>
            {
                let     point = cursor.position()?;
                if point.distance( bounds.center()) <= RADIUS + 16.0
                {
                    state._Pressed = SnapAxis( self._Camera, bounds.center(), point);
                    state._Drag = Some( point);
                    return Some( canvas::Action::request_redraw().and_capture());
                }
            }
            Event::Mouse( mouse::Event::CursorMoved { position }) =>
            {
                if let Some( previous) = &mut state._Drag
                {
                    if state._Pressed != u32::MAX && position.distance( *previous) < 3.0
                    {
                        return Some( canvas::Action::capture());
                    }
                    state._Pressed = u32::MAX;
                    let     delta = *position - *previous;
                    *previous = *position;
                    let     orbit = GeometryAction::Orbit( delta.x * 2.0, delta.y * 2.0);
                    return Some( canvas::Action::publish( orbit).and_capture());
                }
                let     hover = cursor.position_over( bounds)
                    .map_or( u32::MAX, |p| Hit( &Handles( self._Camera, bounds.center()), p));
                if hover != state._Hover
                {
                    state._Hover = hover;
                    return Some( canvas::Action::request_redraw());
                }
            }
            Event::Mouse( mouse::Event::ButtonReleased( mouse::Button::Left)) if state._Drag.take().is_some() =>
            {
                if state._Pressed != u32::MAX
                {
                    return Some( canvas::Action::publish( GeometryAction::Axis( state._Pressed)).and_capture());
                }
                return Some( canvas::Action::request_redraw().and_capture());
            }
            Event::Mouse( mouse::Event::CursorLeft) | Event::Window( iced::window::Event::Unfocused) =>
            {
                *state = DialState::default();
            }
            _ => {}
        }
        None
    }

    // Show the navigation cursor for the current drag and hover state
    fn  mouse_interaction( &self, state: &Self::State, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction
    {
        if state._Drag.is_some()
        {
            return mouse::Interaction::Grabbing;
        }
        if let Some( point) = cursor.position_over( bounds)
        {
            if SnapAxis( self._Camera, bounds.center(), point) != u32::MAX
            {
                return mouse::Interaction::Pointer;
            }
            if point.distance( bounds.center()) <= RADIUS + 16.0
            {
                return mouse::Interaction::Grab;
            }
        }
        mouse::Interaction::default()
    }

    // Draw the current canvas contents
    fn  draw( &self, state: &Self::State, renderer: &iced::Renderer, _: &iced::Theme,
              bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry>
    {
        let     mut frame = Frame::new( renderer, bounds.size());
        let     palette = self._Palette;
        let     center  = frame.center();
        let     handles = Handles( self._Camera, center);
        let     hover   = cursor.position_in( bounds).map_or( u32::MAX, |p| Hit( &handles, p));
        let     ring    = Path::circle( center, RADIUS + 16.0);
        let     stroke  = Stroke::default().with_width( 1.0);
        let     rim     = if state._Drag.is_some() { palette.accent } else { palette.border };
        frame.fill( &ring, palette.content_bg);
        frame.stroke( &ring, stroke.with_color( rim));
        USeg::FromLen( 24).Traverse( |i| {
            let     angle = i as f32 * std::f32::consts::TAU / 24.0;
            let     tick  = |r| Point::new( center.x + angle.cos() * r, center.y + angle.sin() * r);
            let     start = if i % 6 == 0 { 62.0 } else { 66.0 };
            frame.stroke( &Path::line( tick( start), tick( 70.0)), stroke.with_color( palette.border));
        });
        let     colors = [Color::from_rgb8( 52, 106, 215), Color::from_rgb8( 198, 59, 79), Color::from_rgb8( 12, 132, 99)];
        let     labels = ["Z", "X", "Y", "−Z", "−X", "−Y"];
        USeg::FromLen( 6).Traverse( |i| {
            let     h = handles[i as usize];
            let     color = colors[h._Axis as usize % 3];
            frame.stroke( &Path::line( center, h._Position),
                stroke.with_color( color).with_width( if h._Axis < 3 { 2.5 } else { 1.0 }));
        });
        frame.fill( &Path::circle( center, 3.5), palette.text_primary);
        USeg::FromLen( 6).Traverse( |i| {
            let     h = handles[i as usize];
            // Iced draws canvas text above paths. Suppress labels occluded by a nearer handle.
            if !Visible( &handles, i)
            {
                return;
            }
            let     color = colors[h._Axis as usize % 3];
            let     filled = h._Axis < 3 || hover == h._Axis;
            let     circle = Path::circle( h._Position, if hover == h._Axis { 13.0 } else { 11.0 });
            frame.fill( &circle, if filled { color } else { palette.content_bg });
            frame.stroke( &circle, stroke.with_color( color).with_width( 1.8));
            frame.fill_text( canvas::Text {
                content:    labels[h._Axis as usize].into(),
                position:   h._Position,
                align_x:    iced::alignment::Horizontal::Center.into(),
                align_y:    iced::alignment::Vertical::Center,
                size:       12.0.into(),
                color:      if filled { Color::WHITE } else { palette.text_primary },
                ..Default::default()
            });
        });
        vec![frame.into_geometry()]
    }
}

//-------------------------------------------------------------------------------------------------
