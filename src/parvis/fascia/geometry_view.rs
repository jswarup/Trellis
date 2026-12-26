// geometry_view.rs -------------------------------------------------------------------------------
//! Shared geometry document state, controls and Iced GPU viewport adapter.
use crate::fascia::camera::ViewCamera;
use crate::fascia::sketch_job::{ BoreReview, SketchJobKind };
use crate::fascia::geometry_nav::Navigation;
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use crate::fenst::geometry::GeometryAsset;
use crate::fleck::geometry::FaceHistoryEntry;
use crate::fleck::{ ExtrusionFace, WallCheck, WallReport };
use crate::silo::IArr;
use crate::fascia::geometry_wall::{ GapOverlay, WallControls };
use crate::swarm::viewport::{RenderMode, ViewFrame, ViewportRenderer};
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, scrollable, shader, slider, text,
};
use iced::{Alignment, Element, Event, Length, Point, Rectangle, keyboard, mouse};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

// Geometry-tab ownership, canvas interaction, and GPU viewport presentation.

//-------------------------------------------------------------------------------------------------

#[derive( Debug, Clone)]
pub enum GeometryAction
{
    Tool( DragTool),
    Orbit( f32, f32),
    Pan( f32, f32),
    Zoom( f32),
    ZoomAt( f32, f32, f32),
    PickFace( f32, f32),
    WallMinimum( String),
    FocusWall( ExtrusionFace),
    PreviewBore( ExtrusionFace),
    ApplyBore,
    Fit,
    Reset,
    Projection,
    Axis( u32),
    Resize( f32, f32),
    Mode( RenderMode),
    Color( PointColor),
    PointSize( f32),
    Opacity( f32),
    Directional( bool),
    MaxDepth( u32),
    Refresh,
    Cancel,
    GpuError( String),
}

#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragTool
{
    Orbit,
    Pan,
    Zoom,
}

impl DragTool
{
    // Resolve the requested resource or value
    pub(super) fn   Resolve( self, button: mouse::Button, shift: bool) -> Option<Self>
    {
        match button
        {
            mouse::Button::Middle => Some( Self::Pan),
            mouse::Button::Right => Some( Self::Zoom),
            mouse::Button::Left if shift => Some( Self::Pan),
            mouse::Button::Left => Some( self),
            _ => None,
        }
    }
}

#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointColor {
    Rgb,
    Intensity,
    Height,
}
impl std::fmt::Display for PointColor {
    // Format the label for the selected point coloring mode
    fn  fmt( &self, f: &mut std::fmt::Formatter< '_>) -> std::fmt::Result
    {
        f.write_str( match self {
            Self::Rgb => "RGB",
            Self::Intensity => "Intensity",
            Self::Height => "Height",
        })
    }
}

//-------------------------------------------------------------------------------------------------
/// Provenance retained by the preview after the source sketch changes or closes.
pub(super) struct SketchPreview
{
    pub model_id:  u64,
    pub source:    String,
    pub revision:  u64,
    pub operation: &'static str,
    pub detail:    String,
}

impl SketchPreview
{
    // Capture display information without retaining the source document
    pub fn  New( modelId: u64, source: &str, revision: u64, operation: &'static str, detail: String) -> Self
    {
        Self { model_id: modelId, source: source.into(), revision, operation, detail }
    }
}

//-------------------------------------------------------------------------------------------------
/// Owns a geometry tab's asset, camera, render resources, and interaction settings.
pub struct GeometryViewerState
{
    _Loading:       bool,
    _Asset:         Option< Arc< GeometryAsset>>,
    _Preview:       Option< SketchPreview>,
    _Selection:     Option< ExtrusionFace>,
    _BoundaryFace:  Option< u32>,
    _Minimum:       String,
    _Walls:         Option< WallReport>,
    _Review:        Option< Arc< BoreReview>>,
    _Error:         Option< String>,
    _ReloadError:   Option< String>,
    _Cancelled:     Arc< AtomicBool>,
    _Camera:        ViewCamera,
    _Tool:          DragTool,
    _Size:          [f32; 2],
    _Mode:          RenderMode,
    _Color:         PointColor,
    _PointSize:     f32,
    _Directional: bool,
    _Opacity:       f32,
    _MaxDepth:      u32,
    _RootDepth:     u32,
    _GpuError:      Arc< Mutex< Option< String>>>,
}
impl Default for GeometryViewerState
{
    // Construct the default GeometryViewerState
    fn default() -> Self
    {
        Self {
            _Loading:       true,
            _Asset:         None,
            _Preview:       None,
            _Selection:     None,
            _BoundaryFace:  None,
            _Minimum:       String::new(),
            _Walls:         None,
            _Review:        None,
            _Error:         None,
            _ReloadError:   None,
            _Cancelled:     Arc::new( AtomicBool::new( false)),
            _Camera:        ViewCamera::default(),
            _Tool:          DragTool::Orbit,
            _Size:          [0.0, 0.0],
            _Mode:          RenderMode::ShadedWire,
            _Color:         PointColor::Rgb,
            _PointSize:     3.0,
            _Directional: false,
            _Opacity:       1.0,
            _MaxDepth:      0,
            _RootDepth:     0,
            _GpuError:      Arc::new( Mutex::new( None)),
        }
    }
}
impl Drop for GeometryViewerState {
    // Release owned resources and finish scoped cleanup
    fn  drop( &mut self)
    {
        self._Cancelled.store( true, Ordering::Release);
    }
}
impl GeometryViewerState
{
    // Generated assets own a snapshot label and have no file to reload
    pub(super) fn  FromPreview( asset: Arc< GeometryAsset>, preview: SketchPreview) -> Self
    {
        let mut view = Self::default();
        view._Preview = Some( preview);
        view.Complete( Ok( asset));
        view
    }

    pub(super) fn  Preview( &self) -> Option< &SketchPreview> { self._Preview.as_ref() }

    pub(super) fn  Review( &self) -> Option< &Arc< BoreReview>> { self._Review.as_ref() }

    // Bind the proposed radius to the exact wall rule displayed in this preview.
    pub(super) fn  BoreJob( &self, face: ExtrusionFace) -> Option< SketchJobKind>
    {
        if self._Review.is_some() {
            return None;
        }
        let     report = self.Walls()?;
        let     check = report.ForFace( face)?;
        let     ExtrusionFace::Wall { source, .. } = check.bore else { return None; };
        Some( SketchJobKind::PreviewBore {
            base: self._Asset.as_ref()?.clone(), model_id: report.model_id, bore: source,
            radius: check.radius_limit?, minimum: report.minimum,
        })
    }

    // Keep the rule read-only while the user is deciding on this specific proposal.
    pub(super) fn  FromReview( review: Arc< BoreReview>, preview: SketchPreview) -> Self
    {
        let mut view = Self::FromPreview( review.asset.clone(), preview);
        view._Minimum = review.proposal.After().minimum.to_string();
        view._Walls = Some( review.proposal.After().clone());
        view._Selection = Some( review.proposal.Proposed().bore);
        view._Review = Some( review);
        view
    }

    // Turn the checked mesh into an ordinary read-only snapshot of the accepted revision.
    pub(super) fn  MarkApplied( &mut self, revision: u64)
    {
        self._Review = None;
        if let Some( preview) = &mut self._Preview {
            preview.operation = "Bore applied";
            preview.revision = revision;
        }
    }

    pub fn  SelectedFace( &self) -> Option< ExtrusionFace> { self._Selection }

    pub fn  SelectedBoundaryFace( &self) -> Option< u32> { self._BoundaryFace }

    pub fn  SelectedBoundaryHistory( &self) -> Option< &FaceHistoryEntry>
    {
        self.Asset()?.FaceHistoryFor( self._BoundaryFace?)
    }

    /// Replace the displayed asset with a rebuilt boundary solid and remap the selected face ID.
    pub fn  RebindBoundarySelection( &mut self, rebuilt: Arc< GeometryAsset>) -> Option< u32>
    {
        let     resolved = self._BoundaryFace.and_then( |id| rebuilt.ResolveFaceAfterRebuild( id));
        self._Selection = None;
        self._BoundaryFace = resolved;
        self.Complete( Ok( rebuilt));
        resolved
    }

    pub fn  Walls( &self) -> Option< &WallReport> { self._Walls.as_ref() }

    // A selection on either face links back to the same measurement.
    pub fn  SelectedWall( &self) -> Option< WallCheck>
    {
        self.Walls()?.ForFace( self._Selection?)
    }

    // Compute a new report only when the rule or the published geometry changes.
    fn  CheckWalls( &mut self)
    {
        let     id = self.Preview().map_or( 0, |p| p.model_id);
        self._Walls = self.Asset().and_then( GeometryAsset::Extrusion).and_then( |model| {
            model.CheckWalls( id, self._Minimum.trim().parse().ok()?).ok()
        });
    }

    // Centre the view on the selected wall measurement without changing the sketch.
    fn  FocusWall( &mut self, face: ExtrusionFace, aspect: f32)
    {
        let Some( check) = self.Walls().and_then( |r| r.ForFace( face)) else { return; };
        let Some( asset) = self.Asset() else { return; };
        let Some( model) = asset.Extrusion() else { return; };
        let Some( a) = asset.DisplayPosition( check.wall_point) else { return; };
        let Some( b) = asset.DisplayPosition( check.bore_point) else { return; };
        self._Camera.FocusGap( model.Frame(), a.into(), b.into(), aspect);
        self._Selection = Some( face);
        self._Mode = RenderMode::ShadedWire;
    }

    // Cast a segment from the near plane to the far plane in normalized display coordinates.
    // Only the source face survives the pick. Its triangle ordinals can change on the next build.
    fn  PickFace( &self, x: f32, y: f32) -> ( Option< ExtrusionFace>, Option< u32>)
    {
        use glam::{ DVec3, Mat4 };

        let     Some( asset) = self.Asset() else { return ( None, None); };
        let     model = asset.Extrusion();
        let     [w, h] = self._Size;
        if w <= 0.0 || h <= 0.0 || !matches!( self.Mode(), RenderMode::Solid | RenderMode::ShadedWire) {
            return ( None, None);
        }
        let     inverse = Mat4::from_cols_array( &self._Camera.Matrix( w / h)).as_dmat4().inverse();
        let     unproject = |z| inverse.project_point3( DVec3::new( ( 2.0 * x / w - 1.0) as f64,
                                                                    ( 1.0 - 2.0 * y / h) as f64, z));
        let     eye = unproject( 0.0);
        let     ray = unproject( 1.0) - eye;
        let     vertices = asset.Vertices();
        let     triangles = asset.Triangles();
        let mut closest = 1.0;
        let mut face = None;
        let mut boundaryFace = None;
        triangles.USeg().Traverse( |i| {
            let     [a, b, c] = triangles[i].map( |v| DVec3::from_array( vertices[v].Position().map( f64::from)));
            let     ( u, v) = ( b - a, c - a);
            let     p = ray.cross( v);
            let     det = u.dot( p);
            if det == 0.0 {
                return;
            }
            let     offset = eye - a;
            let     q = offset.cross( u);
            let     s = offset.dot( p) / det;
            let     t = ray.dot( q) / det;
            let     depth = v.dot( q) / det;
            if s >= 0.0 && t >= 0.0 && s + t <= 1.0 && depth >= 0.0 && depth < closest {
                if let Some( extrusion) = model
                {
                    face = extrusion.Face( i);
                    boundaryFace = None;
                }
                else
                {
                    face = None;
                    boundaryFace = asset.BoundaryFaceForTriangle( i);
                }
                closest = depth;
            }
        });
        ( face, boundaryFace)
    }

    // A depth change can alter which drawing primitives are available
    pub fn  Mode( &self) -> RenderMode
    {
        let Some( asset) = self.Asset() else { return self._Mode; };
        let     [_, triangles, edges] = asset.DrawCounts( self._MaxDepth);
        self._Mode.Resolve( triangles, edges)
    }

    // Begin reload
    pub fn BeginReload( &mut self) -> Arc<AtomicBool>
    {
        self._Cancelled.store( true, Ordering::Release);
        self._Cancelled = Arc::new( AtomicBool::new( false));
        self._Error = None;
        self._ReloadError = None;
        self._Loading = true;
        self.Cancellation()
    }
    pub fn MaxDepth( &self) -> u32 { self._MaxDepth }
    pub fn RootDepth( &self) -> u32 { self._RootDepth }
    pub fn Opacity( &self) -> f32 { self._Opacity }

    // Reload error
    pub fn    ReloadError( &self) -> Option<&str>
    {
        self._ReloadError.as_deref()
    }

    pub fn    IsLoading( &self) -> bool
    {
        self._Loading
    }

    pub fn CameraMatrix( &self) -> [f32; 16] { self._Camera.Matrix( 1.0) }
    pub fn  Cancellation( &self) -> Arc< AtomicBool>
    {
        self._Cancelled.clone()
    }
    pub fn  Asset( &self) -> Option< &GeometryAsset>
    {
        self._Asset.as_deref()
    }
    pub fn  Error( &self) -> Option< &str>
    {
        self._Error.as_deref()
    }

    // Build the current scene view box from the loaded asset and viewport
    pub fn CurrentViewBox( &self) -> Option<crate::fenst::cask_scene::ViewBox>
    {
        let asset = self._Asset.as_ref()?;
        if self._Size[0] <= 0.0 || self._Size[1] <= 0.0 {
            return None;
        }
        return Some( self._Camera.ViewBox( self._Size, asset.Bounds()));
    }

    // Apply the completed background result
    pub fn Complete( &mut self, result: Result<Arc<GeometryAsset>, String>)
    {
        if self._Cancelled.load( Ordering::Acquire) {
            return;
        }
        self._Loading = false;
        match result {
            Ok( asset) => {
                self._Error = None;
                self._ReloadError = None;
                let first = self._Asset.is_none();
                self._RootDepth = if asset.Samples().is_some() { asset.MaxDepth() } else { 0 };
                if self._RootDepth > 0 {
                    self._MaxDepth = if first { self._RootDepth.min( 4) }
                        else { self._MaxDepth.clamp( 1, self._RootDepth) };
                    if first { self._Opacity = 0.0; self._Directional = true; }
                }
                if first && asset.IsPointCloud() {
                    self._Mode = RenderMode::Points;
                }
                self._Selection = self._Selection.filter( |&face| {
                    asset.Extrusion().is_some_and( |model| model.TraverseFace( face, |_| {}) > 0)
                });
                let     units = asset.Extrusion().map( |model| model.Units());
                if first || units != self.Asset().and_then( GeometryAsset::Extrusion).map( |m| m.Units()) {
                    self._Minimum = if units == Some( "mm") { "3".into() } else { String::new() };
                }
                self._Asset = Some( asset);
                self.CheckWalls();
                if first && self._Size[0] > 0.0 {
                    self._Camera.Fit( self._Size[0] / self._Size[1].max( 1.0));
                }
            }
            Err( error) =>
            {
                if self._Asset.is_some()
                {
                    self._ReloadError = Some( error);
                }
                else
                {
                    self._Error = Some( error);
                }
            }
        }
    }

    // Apply an input event to the canvas state
    pub fn Update( &mut self, action: GeometryAction)
    {
        let     aspect = self._Size[0] / self._Size[1].max( 1.0);
        match action {
            GeometryAction::Tool( tool) => self._Tool = tool,
            GeometryAction::Orbit( dx, dy) => self._Camera.Orbit( dx, dy),
            GeometryAction::Pan( dx, dy) => self._Camera.Pan( dx, dy, self._Size[1]),
            GeometryAction::Zoom( steps) => self._Camera.Zoom( steps),
            GeometryAction::ZoomAt( steps, x, y) => self._Camera.ZoomAt( steps, x, y, self._Size[1]),
            GeometryAction::PickFace( x, y) => {
                let     ( face, boundary) = self.PickFace( x, y);
                self._Selection = face;
                self._BoundaryFace = boundary;
            }
            GeometryAction::PreviewBore( _) | GeometryAction::ApplyBore => {},
            GeometryAction::WallMinimum( input) => {
                if self._Review.is_none() {
                    self._Minimum = input;
                    self.CheckWalls();
                }
            }
            GeometryAction::FocusWall( face) => self.FocusWall( face, aspect),
            GeometryAction::Fit => self._Camera.Fit( aspect),
            GeometryAction::Reset => self._Camera.Reset( aspect),
            GeometryAction::Projection => self._Camera.ToggleProjection(),
            GeometryAction::Axis( axis) => self._Camera.SetAxis( axis),
            GeometryAction::Resize( w, h) => {
                if self._Size[0] == 0.0 {
                    self._Camera.Fit( w / h.max( 1.0));
                }
                self._Size = [w, h];
            }
            GeometryAction::Mode( mode) => self._Mode = mode,
            GeometryAction::Color( color) => self._Color = color,
            GeometryAction::PointSize( size) => self._PointSize = size.clamp( 1.0, 12.0),
            GeometryAction::Directional( enabled) => self._Directional = enabled,
            GeometryAction::Opacity( value) => self._Opacity = value.clamp( 0.0, 1.0),
            GeometryAction::MaxDepth( value) => self._MaxDepth = value.clamp( 1, self._RootDepth.max( 1)),
            GeometryAction::GpuError( error) => self._Error = Some( error),
            GeometryAction::Refresh => {},
            GeometryAction::Cancel => {
                self._Loading = false;
                self._Cancelled.store( true, Ordering::Release);
                if self._Asset.is_some()
                {
                    self._ReloadError = Some( "Refresh cancelled. Showing the previous scene.".into());
                }
                else
                {
                    self._Error = Some( "Loading cancelled. Retry to load this document.".into());
                }
            }
        }
    }
}

//-------------------------------------------------------------------------------------------------

// Build the geometry view
pub fn ViewGeometry<'a, Message: Clone + 'static>( id: u64, state: &'a GeometryViewerState,
                                                  palette: ThemePalette,
                                                  map: impl Fn( GeometryAction) -> Message
                                                  + Copy
                                                  + 'static)
                                                  -> Element<'a, Message>
{
    if let      Some( error) = state.Error() {
        return container(
            column![
                text( "Unable to display geometry").size( 20),
                text( error).size( 14),
                button( "Retry").on_press( map( GeometryAction::Refresh))
            ]
            .spacing( 12)
            .padding( 28),
        )
        .width( Length::Fill)
        .height( Length::Fill)
        .style( move |_| FasciaStyle::content_container( palette))
        .into();
    }
    let     Some( asset) = &state._Asset else {
        return container(
            column![
                text( "Loading geometry...").size( 20),
                text( "Reading and preparing the file in the background.").size( 13),
                button( "Cancel").on_press( map( GeometryAction::Cancel))
            ]
            .spacing( 12),
        )
        .center( Length::Fill)
        .style( move |_| FasciaStyle::content_container( palette))
        .into();
    };
    let toolbar = ViewToolbar( state, palette, map);
    let inspector = ViewInspector( state, palette, map);
    let     viewport = shader( GeometryProgram {
        _Id:        id,
        _View:      state,
        _Palette:   palette,
        _Map:       map,
    })
    .width( Length::Fill)
    .height( Length::Fill);
    let mut viewport = iced::widget::stack![viewport].width( Length::Fill).height( Length::Fill);
    if let Some( check) = state.SelectedWall()
        && let Some( overlay) = GapOverlay::New( asset, check, state._Camera, palette) {
        viewport = viewport.push( iced::widget::canvas( overlay).width( Length::Fill).height( Length::Fill));
    }
    let     [vertices, triangles, edges] = asset.DrawCounts( state._MaxDepth);
    let     counts = match state.Mode() {
        RenderMode::Points => format!( "{} points", asset.PointDrawCount( state._MaxDepth)),
        RenderMode::Wireframe => format!( "{vertices} vertices  |  {edges} edges"),
        RenderMode::Solid => format!( "{vertices} vertices  |  {triangles} triangles"),
        RenderMode::ShadedWire => format!( "{vertices} vertices  |  {triangles} triangles  |  {edges} edges"),
    };
    let     footer = row![
        text( counts).size( 11),
        Space::new().width( Length::Fill),
        text( format!( "Drag to {:?}    Shift / middle drag to pan    Wheel to zoom", state._Tool)).size( 11)
    ]
    .spacing( 12)
    .padding( [6, 12]);
    container( column![toolbar, row![viewport, inspector].height( Length::Fill), footer])
        .width( Length::Fill)
        .height( Length::Fill)
        .style( move |_| FasciaStyle::content_container( palette))
        .into()
}

// Build the toolbar view
fn ViewToolbar<'a, Message: Clone + 'static>( state: &'a GeometryViewerState,
                                                palette: ThemePalette,
                                                map: impl Fn( GeometryAction) -> Message + Copy + 'static)
                                                -> Element<'a, Message>
{
    let asset = state._Asset.as_ref().unwrap();
    let     control = |label, action| {
        let     selected = matches!( &action, GeometryAction::Mode( mode) if *mode == state.Mode());
        button( text( label).size( 12))
            .padding( [6, 10])
            .style( move |_, status| {
                let     mut style = FasciaStyle::toolbar_button( palette, status);
                if selected {
                    style.text_color = palette.accent;
                    style.border.color = palette.accent;
                    style.border.width = 1.0;
                }
                style
            })
            .on_press( map( action))
    };
    let     [_, triangles, edges] = asset.DrawCounts( state._MaxDepth);
    let mut modes = row![].spacing( 3);
    if triangles > 0 {
        modes = modes.push( control( "Solid", GeometryAction::Mode( RenderMode::Solid)));
        if edges > 0 {
            modes = modes.push( control( "Solid + edges", GeometryAction::Mode( RenderMode::ShadedWire)));
        }
    }
    if edges > 0 {
        modes = modes.push( control( "Wire", GeometryAction::Mode( RenderMode::Wireframe)));
    }
    modes = modes.push( control( "Points", GeometryAction::Mode( RenderMode::Points)));
    let     label = match ( state._RootDepth, triangles, edges) {
        ( 1.., _, _) => "CASK 3D",
        ( _, 0, 0) => "POINT CLOUD",
        ( _, 0, _) => "WIREFRAME",
        _ => "MESH",
    };
    let mut toolbar = row![
        text( label).size( 12),
        modes,
        Space::new().width( Length::Fill),
        control(
            if state._Camera.IsOrthographic() {
                "Orthographic"
            }
            else {
                "Perspective"
            },
            GeometryAction::Projection
        ),
        control( "Fit  F", GeometryAction::Fit),
        control( "Reset", GeometryAction::Reset)
    ]
    .spacing( 12)
    .padding( [6, 12])
    .align_y( Alignment::Center);
    if state.Preview().is_none() {
        toolbar = toolbar.push( control( "Refresh", GeometryAction::Refresh));
    }
    toolbar.into()
}

// Build the inspector view
fn ViewInspector<'a, Message: Clone + 'static>( state: &'a GeometryViewerState,
                                                palette: ThemePalette,
                                                map: impl Fn( GeometryAction) -> Message + Copy + 'static)
                                                -> Element<'a, Message>
{
    let pointControls: Element<'_, Message> =
        if state.Mode() == RenderMode::Points {
            column![text( "Point color").size( 12),
                    pick_list( [PointColor::Rgb, PointColor::Intensity, PointColor::Height],
                              Some( state._Color),
                              move |color| map( GeometryAction::Color( color))).text_size( 12),
                    text( format!( "Point size: {:.0} px", state._PointSize)).size( 12),
                    slider( 1.0..=12.0, state._PointSize, move |size| {
                        map( GeometryAction::PointSize( size))
                    })].spacing( 8)
                       .into()
        } else {
            Space::new().height( 0).into()
        };
    let mut inspector = column![].spacing( 12).padding( 12).width( 222);
    if let Some( preview) = state.Preview() {
        inspector = inspector
            .push( text( format!( "{} · {}", preview.operation, preview.detail)).size( 14).color( palette.accent))
            .push( text( format!( "{} · revision {}", preview.source, preview.revision)).size( 12));
    }
    if let Some( model) = state.Asset().and_then( GeometryAsset::Extrusion) {
        let     units = model.Units();
        let     approx = if model.IsFaceted() { "≈ " } else { "" };
        inspector = inspector.push( text( format!( "Volume {approx}{:.3} {units}³", model.Volume())).size( 13));
        if let Some( review) = state.Review() {
            let     proposal = &review.proposal;
            let     before = proposal.Original();
            let     after = proposal.Proposed();
            let     minimum = proposal.After().minimum;
            inspector = inspector
                .push( text( "Proposed change · fixed centre").size( 13))
                .push( text( format!( "Radius {} → {} {units}", before.radius, after.radius)).size( 12))
                .push( text( format!( "Wall {} → {} {units}", before.measured, after.measured)).size( 12))
                .push( text( format!( "Required minimum {minimum} {units}")).size( 12))
                .push( button( "Focus on gap").on_press( map( GeometryAction::FocusWall( after.bore))));
            if proposal.CanApply() {
                inspector = inspector.push( button( "Apply to sketch").on_press( map( GeometryAction::ApplyBore)));
            } else {
                inspector = inspector.push( text( "The wall check did not pass.").size( 12));
            }
            inspector = inspector.push( text( "Close this tab to discard the proposal.").size( 12));
        } else if model.Loops().Any( |boundary| boundary.evidence.is_some()) {
            inspector = inspector.push( WallControls( model, &state._Minimum, state.Walls(), state.SelectedWall(), map));
        }
        let     label = match state.SelectedFace() {
            Some( ExtrusionFace::Start( id)) => format!( "Start cap · contour #{id}"),
            Some( ExtrusionFace::End( id)) => format!( "End cap · contour #{id}"),
            Some( ExtrusionFace::Wall { source, edge }) => format!( "Wall · entity #{source} · edge {}", edge + 1),
            None => "Ctrl+click a solid face to inspect it".into(),
        };
        inspector = inspector.push( text( label).size( 12).color( palette.accent));
    }
    inspector = inspector.push( Navigation( state._Camera, state._Tool, palette, map));
    let     surfaces = matches!( state.Mode(), RenderMode::Solid | RenderMode::ShadedWire);
    if surfaces || state.Mode() == RenderMode::Points {
        inspector = inspector.push( text( "Display").size( 14));
        if surfaces || !state._Directional {
            let     transparency = 1.0 - state._Opacity;
            let     label = if state._Directional { "Surface cutaway" } else { "Transparency" };
            inspector = inspector
                .push( text( format!( "{label} · {:.1}%", transparency * 100.0)).size( 12))
                .push( slider( 0.0..=1.0, transparency, move |value| {
                    map( GeometryAction::Opacity( 1.0 - value))
                }).step( 0.005_f32));
        }
        inspector = inspector.push( pointControls);
    }
    if surfaces {
        inspector =
            inspector.push( checkbox( state._Directional).label( "Directional surfaces")
                                                       .on_toggle( move |enabled| {
                                                           map( GeometryAction::Directional( enabled))
                                                       })
                                                       .text_size( 12));
        if state._Directional {
            inspector = inspector.push( text( "Facing walls fade; far walls remain. Point samples stay visible.").size( 11));
        }
    }
    if state._RootDepth > 0 {
        inspector = inspector.push( text( format!( "Max depth: {} / {}",
                                                state._MaxDepth, state._RootDepth)).size( 12));
        if state._RootDepth > 1 {
            inspector =
                inspector.push( slider( 1..=state._RootDepth, state._MaxDepth, move |depth| {
                                   map( GeometryAction::MaxDepth( depth))
                               }).step( 1_u32));
        }
        inspector =
            inspector.push( text( "Root is level 1. The maximum includes all leaves.").size( 11));
    }
    if state._Loading {
        inspector = inspector
            .push( text( "Refreshing...").size( 12))
            .push( button( "Cancel refresh").on_press( map( GeometryAction::Cancel)));
    }
    if let Some( error) = state.ReloadError()
    {
        inspector = inspector
            .push( text( "Showing the previous scene").size( 12))
            .push( text( error).size( 11))
            .push( button( "Retry refresh").on_press( map( GeometryAction::Refresh)));
    }
    container( scrollable( inspector).height( Length::Fill)).height( Length::Fill)
        .style( move |_| FasciaStyle::sidebar_container( palette)).into()
}

//-------------------------------------------------------------------------------------------------

/// Transient pointer interaction state for a geometry canvas.
#[derive( Default)]
struct Interaction
{
    _Id:            Option< u64>,
    _Drag:          Option< ( mouse::Button, DragTool, Point)>,
    _Modifiers:     keyboard::Modifiers,
    _Size:          [f32; 2],
    _Probes:        u8,
}

/// Borrows geometry-tab state to render the canvas and process input events.
struct GeometryProgram< 'a, F>
{
    _Id:        u64,
    _View:      &'a GeometryViewerState,
    _Palette:   ThemePalette,
    _Map:       F,
}
impl<Message, F: Fn( GeometryAction) -> Message> shader::Program<Message> for GeometryProgram<'_, F>
{
    type State = Interaction;
    type Primitive = GeometryPrimitive;

    // Apply an input event to the canvas state
    fn  update(
        &self, state: &mut Interaction, event: &Event, bounds: Rectangle, cursor: mouse::Cursor,
    ) -> Option< shader::Action< Message>>
    {
        if state._Id != Some( self._Id) {
            *state = Interaction {
                _Id: Some( self._Id),
                ..Default::default()
            };
        }
        let     publish = |action| Some( shader::Action::publish( ( self._Map)( action)).and_capture());
        match event {
            Event::Window( iced::window::Event::RedrawRequested( _)) => {
                if let      Some( error) = self._View._GpuError.lock().unwrap().take() {
                    return publish( GeometryAction::GpuError( error));
                }
                if state._Size != [bounds.width, bounds.height] {
                    state._Size = [bounds.width, bounds.height];
                    return publish( GeometryAction::Resize( bounds.width, bounds.height));
                }
                // Give GPU preparation errors one following frame in which to reach the UI.
                if state._Probes < 2 {
                    state._Probes += 1;
                    return Some( shader::Action::request_redraw());
                }
            }
            Event::Window( iced::window::Event::Unfocused)
            | Event::Mouse( mouse::Event::CursorLeft) => {
                state._Drag = None;
                state._Modifiers = keyboard::Modifiers::default();
            }
            Event::Keyboard( keyboard::Event::ModifiersChanged( modifiers)) => {
                state._Modifiers = *modifiers
            }
            Event::Mouse( mouse::Event::ButtonPressed( button)) if cursor.is_over( bounds) => {
                if *button == mouse::Button::Left && state._Modifiers.control()
                    && self._View.Asset().and_then( GeometryAsset::Extrusion).is_some()
                    && let Some( p) = cursor.position_in( bounds) {
                    return publish( GeometryAction::PickFace( p.x, p.y));
                }
                if state._Drag.is_none()
                    && let Some( tool) = self._View._Tool.Resolve( *button, state._Modifiers.shift())
                {
                    state._Drag = cursor.position().map( |p| ( *button, tool, p));
                    return Some( shader::Action::capture());
                }
            }
            Event::Mouse( mouse::Event::ButtonReleased( button)) => {
                if state._Drag.is_some_and( |( b, _, _)| b == *button) {
                    state._Drag = None;
                    return Some( shader::Action::capture());
                }
            }
            Event::Mouse( mouse::Event::CursorMoved { position }) => {
                if let Some( (button, tool, previous)) = state._Drag
                {
                    state._Drag = Some( (button, tool, *position));
                    let     delta = *position - previous;
                    return publish( match tool {
                        DragTool::Orbit => GeometryAction::Orbit( delta.x, delta.y),
                        DragTool::Pan => GeometryAction::Pan( delta.x, delta.y),
                        DragTool::Zoom => GeometryAction::Zoom( -delta.y * 0.05),
                    });
                }
            }
            Event::Mouse( mouse::Event::WheelScrolled { delta }) if cursor.is_over( bounds) => {
                let     steps = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let     offset = cursor.position()? - bounds.center();
                return publish( GeometryAction::ZoomAt( steps, offset.x, offset.y));
            }
            Event::Keyboard( keyboard::Event::KeyPressed { key, modifiers, .. })
                if cursor.is_over( bounds) && !modifiers.command() && !modifiers.alt() => {
                match key.as_ref() {
                    keyboard::Key::Character( "f" | "F") => return publish( GeometryAction::Fit),
                    keyboard::Key::Character( "1") => return publish( GeometryAction::Axis( 0)),
                    keyboard::Key::Character( "3") => return publish( GeometryAction::Axis( 1)),
                    keyboard::Key::Character( "7") => return publish( GeometryAction::Axis( 2)),
                    keyboard::Key::Character( "5") => return publish( GeometryAction::Projection),
                    keyboard::Key::Named( keyboard::key::Named::Home) => {
                        return publish( GeometryAction::Reset);
                    }
                    keyboard::Key::Named( keyboard::key::Named::Escape) => {
                        state._Drag = None;
                        return Some( shader::Action::capture());
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        None
    }

    // Draw the current canvas contents
    fn draw( &self, _state: &Interaction, _cursor: mouse::Cursor, _bounds: Rectangle)
            -> GeometryPrimitive
    {
        GeometryPrimitive {
            _Id:            self._Id,
            _Asset:         self._View._Asset.as_ref().unwrap().clone(),
            _Camera:        self._View._Camera,
            _Mode:          self._View._Mode,
            _Color:         self._View._Color,
            _PointSize:     self._View._PointSize,
            _Directional:   self._View._Directional,
            _Opacity:       self._View._Opacity,
            _MaxDepth:      self._View._MaxDepth,
            _Clear:         self._Palette.content_bg.into_linear(),
            _Error:         self._View._GpuError.clone(),
        }
    }

    // Select a geometry navigation cursor according to drag state and viewport bounds
    fn  mouse_interaction(
        &self, state: &Interaction, bounds: Rectangle, cursor: mouse::Cursor,
    ) -> mouse::Interaction
    {
        if state._Drag.is_none() && !cursor.is_over( bounds)
        {
            return mouse::Interaction::default();
        }
        let     tool = state._Drag.map( |(_, tool, _)| tool)
            .or_else( || self._View._Tool.Resolve( mouse::Button::Left, state._Modifiers.shift()));
        match tool
        {
            Some( DragTool::Pan) => mouse::Interaction::Move,
            Some( DragTool::Zoom) => mouse::Interaction::ResizingVertically,
            _ if state._Drag.is_some() => mouse::Interaction::Grabbing,
            _ => mouse::Interaction::Grab,
        }
    }
}

/// Canvas primitive retaining the GPU resources needed for one geometry view.
#[derive( Debug)]
struct GeometryPrimitive
{
    _Directional: bool,
    _MaxDepth:      u32,
    _Id:            u64,
    _Asset:         Arc< GeometryAsset>,
    _Camera:        ViewCamera,
    _Mode:          RenderMode,
    _Color:         PointColor,
    _PointSize:     f32,
    _Opacity:       f32,
    _Clear:         [f32; 4],
    _Error:         Arc< Mutex< Option< String>>>,
}
impl shader::Pipeline for ViewportRenderer {
    // Construct ViewportRenderer
    fn  new( device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self
    {
        Self::New( device, format)
    }

    // Release cached views whose assets have been dropped
    fn  trim( &mut self)
    {
        self.Trim();
    }
}
impl shader::Primitive for GeometryPrimitive
{
    type Pipeline = ViewportRenderer;

    // Prepare resources for the next rendering pass
    fn prepare( &self, pipeline: &mut ViewportRenderer, device: &wgpu::Device, queue: &wgpu::Queue,
               bounds: &Rectangle, viewport: &shader::Viewport)
    {
        if bounds.width < 1.0 || bounds.height < 1.0 {
            return;
        }
        let     scale = viewport.scale_factor();
        let     window = viewport.physical_size();
        let     size = [
            ( bounds.width * scale).ceil() as u32,
            ( bounds.height * scale).ceil() as u32,
        ];
        let     region = [
            bounds.x * scale / window.width.max( 1) as f32,
            bounds.y * scale / window.height.max( 1) as f32,
            bounds.width * scale / window.width.max( 1) as f32,
            bounds.height * scale / window.height.max( 1) as f32,
        ];
        let frame = ViewFrame::New( self._Camera.Matrix( bounds.width / bounds.height),
                                   size,
                                   region,
                                   self._Clear,
                                   self._Mode,
                                   self._Color as u32,
                                   self._PointSize * scale).WithOpacity( self._Opacity)
                                                           .WithDepth( self._MaxDepth)
                                                           .WithDirectional( self._Directional);
        if let      Err( error) = pipeline.Prepare( self._Id, &self._Asset, device, queue, frame) {
            *self._Error.lock().unwrap() = Some( error);
        }
    }

    // Render the prepared primitive
    fn  render(
        &self, pipeline: &ViewportRenderer, encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView, clip: &Rectangle< u32>,
    )
    {
        pipeline.Render(
            self._Id,
            encoder,
            target,
            [clip.x, clip.y, clip.width, clip.height],
        );
    }
}

//-------------------------------------------------------------------------------------------------
