// road.rs ----------------------------------------------------------------------------------------
//! Inspect a one-road gate comparison without changing sketch geometry or undo history.

use super::{ SketchDocument, SketchViewerState, ThemePalette };
use crate::fascia::theme::FasciaStyle;
use crate::fascia::sketch_job::RoadFileJob;
use crate::silo::USeg;
use crate::traffic::{ GatePlan, RoadInput, RoadRun };
use iced::widget::canvas::{ self, Frame, Geometry, Path, Stroke };
use iced::widget::{ button, column, container, row, slider, text, text_input };
use iced::{ Alignment, Element, Length, Point, Rectangle, mouse };

// Run inputs are editable. Scrubbing the time cursor borrows the last completed trace.

//-------------------------------------------------------------------------------------------------

/// Controls for the selected line and its recorded gate alternatives.
#[derive( Clone, Debug, PartialEq)]
pub enum RoadAction
{
    Run,
    Replay,
    FilePath( String),
    Save,
    Load,
    Arrivals( String),
    GateA( String),
    GateB( String),
    Space( String),
    Duration( String),
    Second( u32),
    Close,
}

/// One sketch tab owns its controls and last successful comparison.
pub(super) struct RoadPanel
{
    _Arrivals:  String,
    _GateA:     String,
    _GateB:     String,
    _Space:     String,
    _Duration:  String,
    _Second:    u32,
    _Run:       Option< RoadRun>,
    _Message:   String,
    _Path:      String,
    _Loading:   bool,
}

impl Default for RoadPanel
{
    // Use the same defaults as headless runs.
    fn  default() -> Self
    {
        let     plan = GatePlan::default();
        Self {
            _Arrivals: plan.arrivals_per_second.to_string(),
            _GateA: plan.gates_per_second[0].to_string(), _GateB: plan.gates_per_second[1].to_string(),
            _Space: plan.metres_per_vehicle.to_string(), _Duration: plan.seconds.to_string(),
            _Second: 0, _Run: None, _Message: String::new(), _Path: String::new(), _Loading: false,
        }
    }
}

impl SketchViewerState
{
    pub fn  RoadResult( &self) -> Option< &RoadRun> { self._Road.as_ref()?._Run.as_ref() }

    // A file operation owns its path and, for export, a copy of the bounded trace.
    pub(crate) fn  PrepareRecording( &mut self, action: &RoadAction) -> Option< RoadFileJob>
    {
        let     panel = self._Road.as_mut()?;
        let     path = std::path::PathBuf::from( panel._Path.trim());
        panel._Message.clear();
        panel._Loading = *action == RoadAction::Load;
        match action
        {
            RoadAction::Save => Some( RoadFileJob::Save( path, panel._Run.as_ref()?.clone())),
            RoadAction::Load => Some( RoadFileJob::Load( path)),
            _ => None,
        }
    }

    // The app checks the job token. A newer edit or a closed panel also supersedes a read.
    pub(crate) fn  ReceiveRoad( &mut self, run: RoadRun) -> Result< String, String>
    {
        let Some( panel) = self._Road.as_mut().filter( |p| p._Loading) else {
            return Err( "Recording skipped because the road controls changed".into());
        };
        let     plan = run.Input().plan;
        panel._Arrivals = plan.arrivals_per_second.to_string();
        panel._GateA = plan.gates_per_second[0].to_string();
        panel._GateB = plan.gates_per_second[1].to_string();
        panel._Space = plan.metres_per_vehicle.to_string();
        panel._Duration = plan.seconds.to_string();
        panel._Second = plan.seconds;
        panel._Run = Some( run);
        panel._Loading = false;
        Ok( format!( "Verified and loaded {}", panel._Path))
    }

    // Keep traffic actions independent of the drawing tool's draft and patch queues.
    pub(super) fn  UpdateRoad( &mut self, action: RoadAction)
    {
        if action == RoadAction::Close {
            self._Road = None;
            return;
        }
        let     panel = self._Road.get_or_insert_with( Box::default);
        let     road = self.tool_ctrl.SelectedEntityId();
        if !matches!( action, RoadAction::Second( _))
        {
            panel._Loading = false;
            panel._Message.clear();
        }
        match action {
            RoadAction::Run => {
                panel._Message = panel.Run( &self.doc, road).err().unwrap_or_default();
            }
            RoadAction::Replay => {
                if let Some( run) = &panel._Run {
                    panel._Message = match run.Replay() {
                        Ok(()) => "Replay matched every recorded count.".into(),
                        Err( reason) => reason,
                    };
                }
            }
            RoadAction::Second( second) => {
                if let Some( run) = &panel._Run {
                    panel._Second = second.min( run.Input().plan.seconds);
                }
            }
            RoadAction::Arrivals( s) => panel._Arrivals = s,
            RoadAction::GateA( s) => panel._GateA = s,
            RoadAction::GateB( s) => panel._GateB = s,
            RoadAction::Space( s) => panel._Space = s,
            RoadAction::Duration( s) => panel._Duration = s,
            RoadAction::FilePath( path) => panel._Path = path,
            RoadAction::Save | RoadAction::Load => {}
            RoadAction::Close => unreachable!(),
        }
    }
}

impl RoadPanel
{
    // Parse whole vehicle rates and leave unit and duration validation to the traffic model.
    fn  Plan( &self) -> Result< GatePlan, String>
    {
        let     count = |value: &str, label| value.trim().parse::< u32>()
            .map_err( |_| format!( "{label} requires a nonnegative whole number"));
        Ok( GatePlan {
            arrivals_per_second: count( &self._Arrivals, "Arrivals")?,
            gates_per_second: [count( &self._GateA, "Gate A")?, count( &self._GateB, "Gate B")?],
            metres_per_vehicle: self._Space.trim().parse().map_err( |_| "Enter metres per vehicle")?,
            seconds: count( &self._Duration, "Seconds")?,
        })
    }

    // Replace the stored trace only after all requested seconds have passed conservation checks.
    fn  Run( &mut self, doc: &SketchDocument, road: u32) -> Result< (), String>
    {
        if road == u32::MAX {
            return Err( "Select a straight line to run road flow".into());
        }
        let     run = RoadRun::Run( RoadInput::FromSketch( doc, road, self.Plan()?)?)?;
        self._Second = run.Input().plan.seconds;
        self._Run = Some( run);
        Ok(())
    }

    // A previous result remains inspectable but must never be drawn over a different road.
    fn  Current( &self, state: &SketchViewerState, run: &RoadRun) -> bool
    {
        let     input = run.Input();
        let     id = state.tool_ctrl.SelectedEntityId();
        self.Plan().ok() == Some( input.plan) && id == input.road_id
            && state.doc.Revision() == input.revision && state.doc.Units() == input.units
            && state.doc.FindEntity( id).is_some_and( |e| {
                state.doc.IsExportable( e) && e.Primitive() == &crate::fleck::SketchPrimitive::Line( input.line)
            })
    }

    // Show the recorded inputs alongside the cursor values, even after a rejected run.
    pub(super) fn  View< 'a, Message: 'static + Clone>( &'a self, state: &SketchViewerState, palette: ThemePalette,
                                                       map: impl Fn( RoadAction) -> Message + Copy + 'static)
        -> Element< 'a, Message>
    {
        let     field = |name: &'static str, value: &'a str, change: fn( String) -> RoadAction| {
            column![text( name).size( 11), text_input( "", value).size( 12).padding( 4).width( 76)
                .on_input( move |s| map( change( s)))].spacing( 3)
        };
        let     controls = row![
            field( "Arrivals/s", &self._Arrivals, RoadAction::Arrivals),
            field( "Gate A/s", &self._GateA, RoadAction::GateA),
            field( "Gate B/s", &self._GateB, RoadAction::GateB),
            field( "m/vehicle", &self._Space, RoadAction::Space),
            field( "Seconds", &self._Duration, RoadAction::Duration),
            button( text( "Run selected").size( 12)).on_press( map( RoadAction::Run)),
            button( text( "Replay").size( 12)).on_press_maybe( self._Run.as_ref().map( |_| map( RoadAction::Replay))),
            button( text( "Close").size( 12)).on_press( map( RoadAction::Close)),
        ].spacing( 8).align_y( Alignment::End);
        let     pathReady = !self._Path.trim().is_empty();
        let     files = row![
            text_input( "Recording path (.flx or .tflx)", &self._Path).size( 12).padding( 4)
                .on_input( move |s| map( RoadAction::FilePath( s))),
            button( text( "Save new").size( 12))
                .on_press_maybe( ( pathReady && self._Run.is_some()).then( || map( RoadAction::Save))),
            button( text( "Open run").size( 12)).on_press_maybe( pathReady.then( || map( RoadAction::Load))),
        ].spacing( 8).align_y( Alignment::Center);
        let mut body = column![controls, files].spacing( 5);
        if !self._Message.is_empty() {
            body = body.push( text( &self._Message).size( 12));
        }
        if let Some( run) = &self._Run {
            let     input = run.Input();
            let     stale = if !self.Current( state, run) {
                "Previous run · "
            } else { "" };
            let     sample = run.Samples()[self._Second];
            let     [a, b] = sample.gates;
            let     [ga, gb] = input.plan.gates_per_second;
            let     heading = format!( "{stale}Road #{} · revision {} · {:.3} m · {} spaces · {} m/vehicle · {}/s arriving",
                input.road_id, input.revision, run.Metres(), run.Capacity(), input.plan.metres_per_vehicle,
                input.plan.arrivals_per_second);
            let     counts = column![
                text( format!( "{} s of {} s · {} arrived", sample.second, input.plan.seconds, sample.arrived)).size( 13),
                text( format!( "A ({ga}/s)   {} on road   {} outside   {} through", a.on_road, a.outside, a.departed)).size( 12),
                text( format!( "B ({gb}/s)   {} on road   {} outside   {} through", b.on_road, b.outside, b.departed)).size( 12),
                slider( 0..=input.plan.seconds, self._Second, move |s| map( RoadAction::Second( s))),
            ].spacing( 7).width( 330);
            let     chart = canvas::Canvas::new( RoadGraphic::Plot( run, self._Second, palette))
                .width( Length::Fill).height( 96);
            body = body.push( text( heading).size( 12).color( palette.text_secondary))
                .push( row![counts, chart].spacing( 12));
        }
        container( body).width( Length::Fill).padding( [7, 12])
            .style( move |_| FasciaStyle::sidebar_container( palette)).into()
    }
}

//-------------------------------------------------------------------------------------------------

// Only a currently selected line with the original geometry may carry the queue overlay.
pub(super) fn  Overlay< 'a, Message: 'static>( state: &'a SketchViewerState, palette: ThemePalette)
    -> Option< Element< 'a, Message>>
{
    let     panel = state._Road.as_ref()?;
    let     run = panel._Run.as_ref()?;
    if !panel.Current( state, run) {
        return None;
    }
    let     line = run.Input().line;
    let     a = state.ModelToScreen( line._Start);
    let     b = state.ModelToScreen( line._End);
    let     sample = run.Samples()[panel._Second];
    let     layer = RoadGraphic::Queue( a, b, sample.gates[0], run.Capacity(), palette);
    Some( canvas::Canvas::new( layer).width( Length::Fill).height( Length::Fill).into())
}

/// Read-only views of the same sample, in model and elapsed-time coordinates.
enum RoadGraphic< 'a>
{
    Queue( Point, Point, crate::traffic::GateCounts, u32, ThemePalette),
    Plot( &'a RoadRun, u32, ThemePalette),
}

impl< Message> canvas::Program< Message> for RoadGraphic< '_>
{
    type State = ();

    // Draw the occupied fraction back from the gate, or total waiting vehicles over time.
    fn  draw( &self, _: &(), renderer: &iced::Renderer, _: &iced::Theme,
              bounds: Rectangle, _: mouse::Cursor) -> Vec< Geometry>
    {
        let mut frame = Frame::new( renderer, bounds.size());
        let     stroke = Stroke::default();
        match *self {
            Self::Queue( a, b, counts, capacity, palette) => {
                let     fraction = counts.on_road as f32 / capacity.max( 1) as f32;
                let     tail = b + ( a - b) * fraction;
                if counts.on_road > 0 {
                    frame.stroke( &Path::line( tail, b), stroke.with_width( 7.0).with_color( palette.accent));
                }
                frame.fill( &Path::circle( b, 5.0), palette.text_primary);
                let     label = format!( "Gate A · {} on road · {} outside", counts.on_road, counts.outside);
                let     at = Point::new( ( b.x - 101.0).clamp( 0.0, ( bounds.width - 202.0).max( 0.0)),
                                         ( b.y - 32.0).max( 0.0));
                frame.fill_rectangle( at, iced::Size::new( 202.0, 22.0), palette.content_bg);
                frame.fill_text( canvas::Text {
                    content: label, position: at + iced::Vector::new( 5.0, 3.0),
                    size: 12.0.into(), color: palette.text_primary, ..Default::default()
                });
            }
            Self::Plot( run, second, palette) => {
                let     rows = run.Samples();
                let     end = run.Input().plan.seconds;
                let     waiting = |s: u32, g: usize| rows[s].arrived - rows[s].gates[g].departed;
                let     peak = waiting( end, 0).max( waiting( end, 1)).max( 1);
                let     x = |s| 28.0 + ( bounds.width - 42.0).max( 1.0) * s as f32 / end as f32;
                let     point = |s, g| Point::new( x( s), 76.0 - 50.0 * waiting( s, g) as f32 / peak as f32);
                let     label = |content, x, y, color| canvas::Text {
                    content, position: Point::new( x, y), color, size: 11.0.into(), ..Default::default()
                };
                let     muted = palette.text_muted;
                frame.fill_text( label( "Waiting vehicles".into(), 0.0, 0.0, palette.text_primary));
                frame.fill_text( label( "A ━".into(), 111.0, 0.0, palette.accent));
                frame.fill_text( label( "B •".into(), 154.0, 0.0, palette.status_warning()));
                frame.fill_text( label( peak.to_string(), 0.0, 19.0, muted));
                frame.fill_text( label( "0".into(), 0.0, 69.0, muted));
                frame.fill_text( label( "0 s".into(), 24.0, 81.0, muted));
                frame.fill_text( label( format!( "{end} s"), x( end) - 18.0, 81.0, muted));
                frame.stroke( &Path::line( point( 0, 0), Point::new( x( end), 76.0)), stroke.with_color( muted));
                frame.stroke( &Path::line( Point::new( x( second), 21.0), Point::new( x( second), 80.0)),
                              stroke.with_color( muted));
                USeg::FromLen( 2).Traverse( |g| {
                    let     color = if g == 0 { palette.accent } else { palette.status_warning() };
                    let     g = g as usize;
                    let     path = Path::new( |path| {
                        path.move_to( point( 0, g));
                        USeg::WithLen( 1, end).Traverse( |s| path.line_to( point( s, g)));
                    });
                    frame.stroke( &path, stroke.with_width( 2.0).with_color( color));
                    if g == 1 {
                        USeg::FromLen( end.min( 16) + 1).Traverse( |i| {
                            frame.fill( &Path::circle( point( i * end / end.min( 16), g), 2.5), color);
                        });
                    }
                    frame.fill( &Path::circle( point( second, g), 4.0), color);
                });
            }
        }
        vec![frame.into_geometry()]
    }
}

//-------------------------------------------------------------------------------------------------
