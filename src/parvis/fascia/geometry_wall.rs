// geometry_wall.rs -------------------------------------------------------------------------------
//! Wall rule controls and camera-relative measurement overlay for an extrusion preview.

use crate::fascia::camera::ViewCamera;
use crate::fascia::geometry_view::GeometryAction;
use crate::fascia::theme::ThemePalette;
use crate::fenst::geometry::GeometryAsset;
use crate::fleck::{ Extrusion, ExtrusionFace, WallCheck, WallReport, WallStatus };
use crate::silo::{ IArr, USeg };
use glam::{ Mat4, Vec3 };
use iced::widget::canvas::{ self, Frame, Geometry, Path, Stroke };
use iced::widget::{ button, column, text, text_input };
use iced::{ Element, Length, Point, Rectangle, mouse };

// The inspector and the annotation use the same checked pair of points.

//-------------------------------------------------------------------------------------------------

// Identify an edge within one source entity using one-based numbering in the viewer.
fn  WallName( face: ExtrusionFace) -> String
{
    match face {
        ExtrusionFace::Wall { source, edge } => format!( "#{source} · edge {}", edge + 1),
        _ => String::new(),
    }
}

// The default example rule is editable. A missing rule leaves the measured distances visible.
pub(super) fn  WallControls< 'a, Message: Clone + 'static>(
    model: &'a Extrusion, input: &'a str, report: Option< &'a WallReport>, selected: Option< WallCheck>,
    map: impl Fn( GeometryAction) -> Message + Copy + 'static,
) -> Element< 'a, Message>
{
    let     units = model.Units();
    let mut controls = column![
        text( format!( "Minimum outer wall ({units})")).size( 12),
        text_input( "Enter minimum", input).size( 13)
            .on_input( move |value| map( GeometryAction::WallMinimum( value))),
    ].spacing( 6);
    let Some( report) = report else {
        controls = controls.push( text( "Enter a finite value of zero or more to check the gaps.").size( 12));
        let mut i = 0;
        while i < model.Loops().Size() {
            let     boundary = model.Loops()[i];
            if let Some( gap) = boundary.wall_gap {
                let     prefix = if boundary.evidence.is_some_and( |w| w.sampled) { "≈ " } else { "" };
                controls = controls.push( text( format!( "Bore #{} · {prefix}{gap:.3} {units}", boundary.source)).size( 12));
            }
            i += 1;
        }
        return controls.into();
    };
    let mut i = 0;
    while i < report.checks.Size() {
        let     check = report.checks[i];
        let     status = match check.status {
            WallStatus::Thin => "Thin wall",
            WallStatus::MeetsMinimum => "Meets limit",
            WallStatus::Sampled => "Estimate only",
        };
        let     title = format!( "{status} · {:.3} {units}\nBore {}", check.measured, WallName( check.bore));
        controls = controls.push( button( text( title).size( 12)).width( Length::Fill)
            .on_press( map( GeometryAction::FocusWall( check.bore))));
        if selected == Some( check) {
            controls = controls.push( text( format!( "Outer wall {}", WallName( check.wall))).size( 12));
            if check.status == WallStatus::Thin {
                controls = controls.push( text( format!( "Shortfall {:.3} {units}", check.shortfall)).size( 12));
                let     advice = match check.radius_limit {
                    Some( limit) => format!( "At this centre, the radius limit for this wall is {limit} {units}."),
                    None => "No positive radius meets this limit at the current centre.".into(),
                };
                controls = controls.push( text( advice).size( 12));
                if check.radius_limit.is_some() {
                    controls = controls.push( button( "Preview smaller bore")
                        .on_press( map( GeometryAction::PreviewBore( check.bore))));
                }
            }
        }
        i += 1;
    }
    controls.into()
}

//-------------------------------------------------------------------------------------------------

/// A read-only overlay projected through the same camera as the underlying shader.
pub(super) struct GapOverlay< 'a>
{
    _Asset:     &'a GeometryAsset,
    _Check:     WallCheck,
    _Camera:    ViewCamera,
    _Palette:   ThemePalette,
    _Wall:      Vec3,
    _Bore:      Vec3,
}

impl< 'a> GapOverlay< 'a>
{
    // Normalize in double precision before translating into display coordinates.
    pub(super) fn  New( asset: &'a GeometryAsset, check: WallCheck, camera: ViewCamera,
                       palette: ThemePalette) -> Option< Self>
    {
        Some( Self {
            _Asset: asset, _Check: check, _Camera: camera, _Palette: palette,
            _Wall: asset.DisplayPosition( check.wall_point)?.into(),
            _Bore: asset.DisplayPosition( check.bore_point)?.into(),
        })
    }
}

impl< Message> canvas::Program< Message> for GapOverlay< '_>
{
    type State = ();

    // Highlight the two wall sections and mark their closest points with a dashed dimension.
    fn  draw( &self, _: &(), renderer: &iced::Renderer, _: &iced::Theme,
              bounds: Rectangle, _: mouse::Cursor) -> Vec< Geometry>
    {
        let     mut frame = Frame::new( renderer, bounds.size());
        let     matrix = Mat4::from_cols_array( &self._Camera.Matrix( bounds.width / bounds.height.max( 1.0)));
        let     project = |v: Vec3| {
            let     p = matrix.project_point3( v);
            ( p.is_finite() && (0.0..=1.0).contains( &p.z)).then( || {
                Point::new( ( 1.0 + p.x) * bounds.width * 0.5, ( 1.0 - p.y) * bounds.height * 0.5)
            })
        };
        let     check = self._Check;
        let     model = self._Asset.Extrusion().unwrap();
        let     vertices = self._Asset.Vertices();
        let     mid = |i| {
            let     a = Vec3::from_array( vertices[i].Position());
            let     b = Vec3::from_array( vertices[i + model.Section().Size()].Position());
            project( ( a + b) * 0.5)
        };
        let     ink = self._Palette.text_primary;
        let     background = self._Palette.content_bg;
        let     accent = self._Palette.accent;
        let     stroke = Stroke::default();
        model.Edges().Traverse( |edge| {
            if edge.wall != check.wall && edge.wall != check.bore {
                return;
            }
            edge.samples.Traverse( |i| {
                let     j = if i == edge.samples.Last() { edge.end } else { i + 1 };
                if let ( Some( a), Some( b)) = ( mid( i), mid( j)) {
                    frame.stroke( &Path::line( a, b), stroke.with_color( accent).with_width( 3.0));
                }
            });
        });
        if let ( Some( a), Some( b)) = ( project( self._Wall), project( self._Bore)) {
            frame.stroke( &Path::line( a, b), stroke.with_color( background).with_width( 4.0));
            let     point = |t: f32| a + ( b - a) * t;
            USeg::FromLen( 8).Traverse( |i| {
                let     t = i as f32 / 8.0;
                frame.stroke( &Path::line( point( t), point( t + 0.075)), stroke.with_color( ink).with_width( 2.0));
            });
            frame.fill( &Path::circle( a, 4.0), ink);
            frame.fill( &Path::circle( b, 4.0), ink);
            let     prefix = if check.status == WallStatus::Sampled { "≈ " } else { "" };
            let     label = format!( "{prefix}{:.3} {}", check.measured, model.Units());
            let     middle = point( 0.5);
            let     width = 14.0 + 8.0 * label.chars().count() as f32;
            let     corner = Point::new( middle.x - width * 0.5, middle.y - 31.0);
            frame.fill_rectangle( corner, iced::Size::new( width, 22.0), background);
            frame.fill_text( canvas::Text {
                content: label, position: Point::new( middle.x, middle.y - 20.0),
                align_x: iced::alignment::Horizontal::Center.into(),
                align_y: iced::alignment::Vertical::Center, size: 13.0.into(), color: ink,
                ..Default::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

//-------------------------------------------------------------------------------------------------
