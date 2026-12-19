//-- cask.rs -----------------------------------------------------------------------------------------------------------
//! 2D UI layout hierarchy and Clay-style layout engine using iterative depth-first traversal.
//!
//! Provides the core layout data structures (`Cask`, `Rect`, `Padding`, `Sizing`, `CaskRenderCommand`)
//! and 2D layout calculation algorithms. Completely decoupled from any GUI framework.

use crate::fenst::xplr::{BranchXplr, LeafXplr, Xplr};
use crate::silo::IArr;

// Backend-neutral layout records, owned layout tree, and iterative box placement.

//---------------------------------------------------------------------------------------------------------------------------------

/// Two-dimensional coordinate record used by the layout engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point
{
    pub x: f32,
    pub y: f32,
}
impl Point
{
    // Construct Point
    pub const fn New(x: f32, y: f32) -> Self { Self { x, y } }

    // Construct the zero value
    pub const fn Zero() -> Self { Self { x: 0.0, y: 0.0 } }
}
impl Default for Point
{
    // Construct the default Point
    fn default() -> Self { Self::Zero() }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Width/height record used to measure a layout box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimensions
{
    pub width:  f32,
    pub height: f32,
}
impl Dimensions
{
    // Construct Dimensions
    pub const fn New(width: f32, height: f32) -> Self { Self { width, height } }

    // Construct the zero value
    pub const fn Zero() -> Self
    {
        Self { width:  0.0,
               height: 0.0, }
    }
}
impl Default for Dimensions
{
    // Construct the default Dimensions
    fn default() -> Self { Self::Zero() }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Position/size record describing a rectangular layout region.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect
{
    pub x:      f32,
    pub y:      f32,
    pub width:  f32,
    pub height: f32,
}
impl Rect
{
    // Construct Rect
    pub const fn New(x: f32, y: f32, width: f32, height: f32) -> Self
    {
        Self { x,
               y,
               width,
               height }
    }

    // Construct the zero value
    pub const fn Zero() -> Self
    {
        Self { x:      0.0,
               y:      0.0,
               width:  0.0,
               height: 0.0, }
    }
    pub fn Right(&self) -> f32 { self.x + self.width }
    pub fn Bottom(&self) -> f32 { self.y + self.height }

    // Test whether the point lies inside the rectangle including its edges
    pub fn Contains(&self, px: f32, py: f32) -> bool
    {
        px >= self.x && px <= self.Right() && py >= self.y && py <= self.Bottom()
    }

    // Compute the center coordinates
    pub fn Center(&self) -> Point { Point::New(self.x + self.width * 0.5, self.y + self.height * 0.5) }

    // Compute the bounding rectangle covering both non-empty rectangles
    pub fn Union(&self, other: &Rect) -> Rect
    {
        if self.width <= 0.0 && self.height <= 0.0 {
            return *other;
        }
        if other.width <= 0.0 && other.height <= 0.0 {
            return *self;
        }
        let min_x = self.x.min(other.x);
        let min_y = self.y.min(other.y);
        let max_x = self.Right().max(other.Right());
        let max_y = self.Bottom().max(other.Bottom());
        Rect::New(min_x, min_y, max_x - min_x, max_y - min_y)
    }
}
impl Default for Rect
{
    // Construct the default Rect
    fn default() -> Self { Self::Zero() }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Color-component record used by backend-neutral layout commands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color
{
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
impl Color
{
    pub const WHITE: Self = Self::Rgb(1.0, 1.0, 1.0);
    pub const BLACK: Self = Self::Rgb(0.0, 0.0, 0.0);
    pub const TRANSPARENT: Self = Self::Rgba(0.0, 0.0, 0.0, 0.0);

    // Construct an opaque RGB color
    pub const fn Rgb(r: f32, g: f32, b: f32) -> Self { Self { r, g, b, a: 1.0 } }

    // Construct an RGBA color
    pub const fn Rgba(r: f32, g: f32, b: f32, a: f32) -> Self { Self { r, g, b, a } }

    // Decode the hexadecimal color
    pub const fn Hex(hex: u32) -> Self
    {
        let r = ((hex >> 16) & 0xFF) as f32 / 255.0;
        let g = ((hex >> 8) & 0xFF) as f32 / 255.0;
        let b = (hex & 0xFF) as f32 / 255.0;
        Self { r, g, b, a: 1.0 }
    }
}
impl Default for Color
{
    // Construct the default Color
    fn default() -> Self { Self::WHITE }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Per-edge inset record controlling the space inside a layout box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Padding
{
    pub left:   f32,
    pub right:  f32,
    pub top:    f32,
    pub bottom: f32,
}
impl Padding
{
    // Construct the zero value
    pub const fn Zero() -> Self
    {
        Self { left:   0.0,
               right:  0.0,
               top:    0.0,
               bottom: 0.0, }
    }

    // Enumerate the registered commands
    pub const fn All(val: f32) -> Self
    {
        Self { left:   val,
               right:  val,
               top:    val,
               bottom: val, }
    }

    // Resolve the active layout axes
    pub const fn Axes(horizontal: f32, vertical: f32) -> Self
    {
        Self { left:   horizontal,
               right:  horizontal,
               top:    vertical,
               bottom: vertical, }
    }

    // Construct Padding
    pub const fn New(left: f32, right: f32, top: f32, bottom: f32) -> Self
    {
        Self { left,
               right,
               top,
               bottom }
    }
    pub fn TotalHorizontal(&self) -> f32 { self.left + self.right }
    pub fn TotalVertical(&self) -> f32 { self.top + self.bottom }
}
impl Default for Padding
{
    // Construct the default Padding
    fn default() -> Self { Self::Zero() }
}

//---------------------------------------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LayoutDirection
{
    LeftToRight,
    #[default]
    TopToBottom,
}

//---------------------------------------------------------------------------------------------------------------------------------

#[derive( Clone, Copy, Debug, PartialEq, Default)]
pub enum Sizing
{
    #[default]
    Fit,
    Fixed(f32),
    Grow,
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Visual-style record containing fill, border, corner, and text settings.
#[derive(Clone, Debug, PartialEq)]
pub struct CaskStyle
{
    pub background_color: Option<Color>,
    pub border_color:     Option<Color>,
    pub border_width:     f32,
    pub corner_radius:    f32,
    pub text_color:       Color,
    pub font_size:        f32,
}
impl Default for CaskStyle
{
    // Construct the default CaskStyle
    fn default() -> Self
    {
        Self { background_color: None,
               border_color:     None,
               border_width:     0.0,
               corner_radius:    0.0,
               text_color:       Color::WHITE,
               font_size:        14.0, }
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum CaskKind
{
    Window,
    Label(String),
}

//---------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum CaskRenderCommand
{
    Rectangle
    {
        bounds:        Rect,
        color:         Color,
        corner_radius: f32,
    },
    Border
    {
        bounds:        Rect,
        color:         Color,
        width:         f32,
        corner_radius: f32,
    },
    Text
    {
        bounds:    Rect,
        text:      String,
        color:     Color,
        font_size: f32,
    },
    Line
    {
        start: Point,
        end:   Point,
        color: Color,
        width: f32,
    },
    Triangle
    {
        p1:    Point,
        p2:    Point,
        p3:    Point,
        color: Color,
    },
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Owns a backend-neutral layout tree and computes its placed boxes.
#[derive(Clone, Debug)]
pub struct Cask
{
    _Id:           String,
    _Kind:         CaskKind,
    _Direction:    LayoutDirection,
    _Padding:      Padding,
    _ChildGap:     f32,
    _WidthSizing:  Sizing,
    _HeightSizing: Sizing,
    _Style:        CaskStyle,
    _Children:     Vec<Cask>,
    _Bounds:       Rect,
    _Cursor:       Point,
}
impl Cask
{
    // Construct window
    pub fn NewWindow(id: impl Into<String>) -> Self
    {
        Self { _Id:           id.into(),
               _Kind:         CaskKind::Window,
               _Direction:    LayoutDirection::TopToBottom,
               _Padding:      Padding::Zero(),
               _ChildGap:     0.0,
               _WidthSizing:  Sizing::Fit,
               _HeightSizing: Sizing::Fit,
               _Style:        CaskStyle::default(),
               _Children:     Vec::new(),
               _Bounds:       Rect::Zero(),
               _Cursor:       Point::Zero(), }
    }

    // Construct label
    pub fn NewLabel(id: impl Into<String>, text: impl Into<String>) -> Self
    {
        Self { _Id:           id.into(),
               _Kind:         CaskKind::Label(text.into()),
               _Direction:    LayoutDirection::TopToBottom,
               _Padding:      Padding::Zero(),
               _ChildGap:     0.0,
               _WidthSizing:  Sizing::Fit,
               _HeightSizing: Sizing::Fit,
               _Style:        CaskStyle::default(),
               _Children:     Vec::new(),
               _Bounds:       Rect::Zero(),
               _Cursor:       Point::Zero(), }
    }

    // Construct with direction
    pub fn WithDirection(mut self, direction: LayoutDirection) -> Self
    {
        self._Direction = direction;
        self
    }

    // Construct with padding
    pub fn WithPadding(mut self, padding: Padding) -> Self
    {
        self._Padding = padding;
        self
    }

    // Construct with child gap
    pub fn WithChildGap(mut self, gap: f32) -> Self
    {
        self._ChildGap = gap;
        self
    }

    // Construct with width
    pub fn WithWidth(mut self, sizing: Sizing) -> Self
    {
        self._WidthSizing = sizing;
        self
    }

    // Construct with height
    pub fn WithHeight(mut self, sizing: Sizing) -> Self
    {
        self._HeightSizing = sizing;
        self
    }

    // Construct with size
    pub fn WithSize(mut self, width: Sizing, height: Sizing) -> Self
    {
        self._WidthSizing = width;
        self._HeightSizing = height;
        self
    }

    // Construct with background
    pub fn WithBackground(mut self, color: Color) -> Self
    {
        self._Style.background_color = Some(color);
        self
    }

    // Construct with border
    pub fn WithBorder(mut self, color: Color, width: f32) -> Self
    {
        self._Style.border_color = Some(color);
        self._Style.border_width = width;
        self
    }

    // Construct with corner radius
    pub fn WithCornerRadius(mut self, radius: f32) -> Self
    {
        self._Style.corner_radius = radius;
        self
    }

    // Construct with text color
    pub fn WithTextColor(mut self, color: Color) -> Self
    {
        self._Style.text_color = color;
        self
    }

    // Construct with font size
    pub fn WithFontSize(mut self, size: f32) -> Self
    {
        self._Style.font_size = size;
        self
    }

    // Construct with child
    pub fn WithChild(mut self, child: Cask) -> Self
    {
        self._Children.push(child);
        self
    }

    // Construct with children
    pub fn WithChildren(mut self, children: impl IntoIterator<Item = Cask>) -> Self
    {
        self._Children.extend(children);
        self
    }

    // Add child
    pub fn AddChild(&mut self, child: Cask) { self._Children.push(child); }

    pub fn Bounds(&self) -> Rect { return self._Bounds; }

    // Set bounds
    pub fn SetBounds(&mut self, rect: Rect) { self._Bounds = rect; }

    pub fn Id(&self) -> &str { &self._Id }

    pub fn Kind(&self) -> &CaskKind { &self._Kind }

    pub fn Children(&self) -> &[Cask] { &self._Children }

    pub fn Style(&self) -> &CaskStyle { &self._Style }

    // Measure intrinsic
    pub fn MeasureIntrinsic(&self) -> (f32, f32)
    {
        match &self._Kind {
            CaskKind::Label(text) => {
                let char_width = self._Style.font_size * 0.55;
                let line_height = self._Style.font_size * 1.25;
                let width = (text.len() as f32 * char_width).max(0.0);
                (width, line_height)
            }
            CaskKind::Window => {
                let b = self._Bounds;
                (b.width, b.height)
            }
        }
    }

    // Traverse depth
    pub fn TraverseDepth<'a, F>(&'a self, lambda: F)
        where F: FnMut(&[&'a Cask], bool) -> bool
    {
        TraverseDepthRoots(&[self], lambda);
    }
}

impl Xplr for Cask
{
    fn Name(&self) -> &str { &self._Id }
    fn Path(&self) -> &str { &self._Id }
    fn IsLeaf(&self) -> bool { matches!(self._Kind, CaskKind::Label(_)) }
    fn Leaf(&self) -> Option<&dyn LeafXplr> { None }
    fn Branch(&self) -> Option<&dyn BranchXplr> { None }
}

//---------------------------------------------------------------------------------------------------------------------------------

/// Traversal cursor over an existing Cask layout hierarchy.
struct CaskCursor<'a>
{
    _Children: Option<&'a [Cask]>,
    _Index:    usize,
}
impl<'a> CaskCursor<'a>
{
    // Construct CaskCursor
    fn New() -> Self
    {
        Self { _Children: None,
               _Index:    0, }
    }
    fn IsNull(&self) -> bool { self._Children.is_none() }
    fn Size(&self) -> usize
    {
        match self._Children {
            Some(children) => children.len().saturating_sub(self._Index),
            None => 0,
        }
    }
    fn CurrentChild(&self) -> Option<&'a Cask>
    {
        match self._Children {
            Some(children) if self._Index < children.len() => Some(&children[self._Index]),
            _ => None,
        }
    }

    // Advance the current execution state
    fn Advance(&mut self) { self._Index += 1; }
}

/// Iterative depth-first traversal over multiple root `Cask` nodes without Arc or heap allocations.
///
/// - `lambda(ancestors, enter)` is called with the ancestor path slice `&[&Cask]` and `enter` flag.
/// - If `lambda` returns `false` on entry (`enter == true`), the node is treated as a leaf-node
///   (its children are not traversed and no exit call is made).
/// - If `lambda` returns `false` on exit (`enter == false`), the entire rewind process is aborted immediately.
pub fn TraverseDepthRoots<'a, F>(roots: &[&'a Cask], mut lambda: F)
    where F: FnMut(&[&'a Cask], bool) -> bool
{
    let mut tokStk: Vec<&'a Cask> = Vec::with_capacity(roots.len().max(16));
    let mut childStk: Vec<CaskCursor<'a>> = Vec::with_capacity(roots.len().max(16));
    let mut ancStk: Vec<&'a Cask> = Vec::with_capacity(32);

    for &root in roots.iter().rev() {
        tokStk.push(root);
        childStk.push(CaskCursor::New());
    }

    while let (Some(&tok), Some(childIter)) = (tokStk.last(), childStk.last_mut()) {
        let mut enterFlg = false;

        if childIter.IsNull() {
            ancStk.push(tok);
            enterFlg = true;
            let res = lambda(&ancStk, enterFlg);
            if res {
                childIter._Children = Some(tok.Children());
                childIter._Index = 0;
            } else {
                childIter._Children = Some(&[]);
                childIter._Index = 0;
            }
        }

        if childIter.Size() == 0 {
            if !enterFlg {
                let res = lambda(&ancStk, false);
                if !res {
                    return;
                }
            }
            tokStk.pop();
            childStk.pop();
            let tk = ancStk.pop();
            debug_assert_eq!(tk.map(|n| n as *const Cask), Some(tok as *const Cask));
            continue;
        }

        let nxChild = childIter.CurrentChild()
                               .expect("Valid child must exist when Size > 0");
        childIter.Advance();

        tokStk.push(nxChild);
        childStk.push(CaskCursor::New());
    }
}

//---------------------------------------------------------------------------------------------------------------------------------

// Measure descendants before updating each node's intrinsic bounds
fn MeasurePassMut(node: &mut Cask)
{
    match &node._Kind {
        CaskKind::Label(_) => {
            let (w, h) = node.MeasureIntrinsic();
            node._Bounds = Rect::New(0.0, 0.0, w, h);
            return;
        }
        CaskKind::Window => {
            if let Sizing::Fixed(w) = node._WidthSizing {
                node._Bounds.width = w;
            }
            if let Sizing::Fixed(h) = node._HeightSizing {
                node._Bounds.height = h;
            }
        }
    }
    let child_len = node._Children.len();
    crate::silo::USeg::FromLen(child_len as u32).Traverse(|i| {
        MeasurePassMut(&mut node._Children[i as usize]);
    });
    if let Sizing::Fit = node._WidthSizing {
        let mut content_w = 0.0f32;
        match node._Direction {
            LayoutDirection::LeftToRight => {
                crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_w += c._Bounds.width; });
                if child_len > 1 { content_w += (child_len - 1) as f32 * node._ChildGap; }
            }
            LayoutDirection::TopToBottom => {
                crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_w = content_w.max(c._Bounds.width); });
            }
        }
        node._Bounds.width = content_w + node._Padding.TotalHorizontal();
    }
    if let Sizing::Fit = node._HeightSizing {
        let mut content_h = 0.0f32;
        match node._Direction {
            LayoutDirection::TopToBottom => {
                crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_h += c._Bounds.height; });
                if child_len > 1 { content_h += (child_len - 1) as f32 * node._ChildGap; }
            }
            LayoutDirection::LeftToRight => {
                crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_h = content_h.max(c._Bounds.height); });
            }
        }
        node._Bounds.height = content_h + node._Padding.TotalVertical();
    }
}

// Place descendants within the parent bounds and padding
fn PositionPassMut(node: &mut Cask)
{
    let parent_b = node._Bounds;
    node._Cursor = Point::New(parent_b.x + node._Padding.left, parent_b.y + node._Padding.top);
    if matches!(node._Kind, CaskKind::Label(_)) { return; }
    let parent_inner_w = (parent_b.width - node._Padding.TotalHorizontal()).max(0.0);
    let parent_inner_h = (parent_b.height - node._Padding.TotalVertical()).max(0.0);
    let child_len = node._Children.len();
    let gaps = if child_len > 1 { (child_len - 1) as f32 * node._ChildGap } else { 0.0 };
    let mut grow_w = 0u32;
    let mut fixed_w = 0.0f32;
    let mut grow_h = 0u32;
    let mut fixed_h = 0.0f32;
    crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| {
        if c._WidthSizing == Sizing::Grow { grow_w += 1; } else { fixed_w += c._Bounds.width; }
        if c._HeightSizing == Sizing::Grow { grow_h += 1; } else { fixed_h += c._Bounds.height; }
    });
    let each_grow_w = if grow_w > 0 { (parent_inner_w - fixed_w - gaps).max(0.0) / grow_w as f32 } else { 0.0 };
    let each_grow_h = if grow_h > 0 { (parent_inner_h - fixed_h - gaps).max(0.0) / grow_h as f32 } else { 0.0 };
    let mut cur = node._Cursor;
    crate::silo::USeg::FromLen(child_len as u32).Traverse(|i| {
        let child = &mut node._Children[i as usize];
        if child._WidthSizing == Sizing::Grow {
            child._Bounds.width = if node._Direction == LayoutDirection::LeftToRight { each_grow_w } else { parent_inner_w };
        }
        if child._HeightSizing == Sizing::Grow {
            child._Bounds.height = if node._Direction == LayoutDirection::TopToBottom { each_grow_h } else { parent_inner_h };
        }
        child._Bounds.x = cur.x;
        child._Bounds.y = cur.y;
        match node._Direction {
            LayoutDirection::LeftToRight => cur.x += child._Bounds.width + node._ChildGap,
            LayoutDirection::TopToBottom => cur.y += child._Bounds.height + node._ChildGap,
        }
        PositionPassMut(child);
    });
    node._Cursor = cur;
}

// Append the render commands for the node's geometry and style
fn EmitCommands(node: &Cask, bounds: Rect, commands: &mut Vec<CaskRenderCommand>)
{
    if let Some(color) = node._Style.background_color {
        commands.push(CaskRenderCommand::Rectangle { bounds, color, corner_radius: node._Style.corner_radius });
    }
    if let Some(color) = node._Style.border_color && node._Style.border_width > 0.0 {
        commands.push(CaskRenderCommand::Border {
            bounds,
            color,
            width: node._Style.border_width,
            corner_radius: node._Style.corner_radius,
        });
    }
    if let CaskKind::Label(ref text) = node._Kind {
        commands.push(CaskRenderCommand::Text {
            bounds,
            text: text.clone(),
            color: node._Style.text_color,
            font_size: node._Style.font_size,
        });
    }
}

/// Solves the 2D layout bounding boxes for a `Cask` hierarchy in-place starting at `(origin_x, origin_y)`.
pub fn LayoutCask(root: &mut Cask, origin_x: f32, origin_y: f32)
{
    MeasurePassMut(root);
    root._Bounds.x = origin_x;
    root._Bounds.y = origin_y;
    PositionPassMut(root);
}

/// Solves 2D layout in-place and emits ordered `CaskRenderCommand` drawing commands.
pub fn LayoutAndRenderCaskMut(root: &mut Cask, origin_x: f32, origin_y: f32) -> Vec<CaskRenderCommand>
{
    LayoutCask(root, origin_x, origin_y);
    let mut commands = Vec::with_capacity(64);
    root.TraverseDepth(|ancStk, enter| {
        let node = *ancStk.last().unwrap();
        if enter {
            EmitCommands(node, node._Bounds, &mut commands);
            return !matches!(node._Kind, CaskKind::Label(_));
        }
        return true;
    });
    return commands;
}

/// Solves 2D layout for an immutable `Cask` hierarchy and emits ordered `CaskRenderCommand` drawing commands.
pub fn LayoutAndRenderCask(root: &Cask, origin_x: f32, origin_y: f32) -> Vec<CaskRenderCommand>
{
    let mut slots: Vec<(usize, Rect)> = Vec::with_capacity(64);
    fn key(node: &Cask) -> usize { return (node as *const Cask) as usize; }

    // Look up the measured rectangle associated with a node address
    fn get_rect(slots: &[(usize, Rect)], node: &Cask) -> Rect
    {
        let k = key(node);
        let mut found = Rect::Zero();
        crate::silo::Arr::from(slots).Span(|(sk, rect)| {
            if *sk == k { found = *rect; return false; }
            return true;
        });
        return found;
    }

    // Replace or append the measured rectangle associated with a node address
    fn set_rect(slots: &mut Vec<(usize, Rect)>, node: &Cask, rect: Rect)
    {
        let k = key(node);
        let mut updated = false;
        crate::silo::USeg::FromLen(slots.len() as u32).Span(|i| {
            if slots[i as usize].0 == k { slots[i as usize].1 = rect; updated = true; return false; }
            return true;
        });
        if !updated { slots.push((k, rect)); }
    }

    // Measure the borrowed node and store its bounds in the layout slots
    fn measure(node: &Cask, slots: &mut Vec<(usize, Rect)>) -> Rect
    {
        let mut b = node._Bounds;
        match &node._Kind {
            CaskKind::Label(_) => {
                let (w, h) = node.MeasureIntrinsic();
                b = Rect::New(0.0, 0.0, w, h);
                set_rect(slots, node, b);
                return b;
            }
            CaskKind::Window => {
                if let Sizing::Fixed(w) = node._WidthSizing { b.width = w; }
                if let Sizing::Fixed(h) = node._HeightSizing { b.height = h; }
            }
        }
        let child_len = node._Children.len();
        crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { measure(c, slots); });
        if let Sizing::Fit = node._WidthSizing {
            let mut content_w = 0.0f32;
            match node._Direction {
                LayoutDirection::LeftToRight => {
                    crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_w += get_rect(slots, c).width; });
                    if child_len > 1 { content_w += (child_len - 1) as f32 * node._ChildGap; }
                }
                LayoutDirection::TopToBottom => {
                    crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_w = content_w.max(get_rect(slots, c).width); });
                }
            }
            b.width = content_w + node._Padding.TotalHorizontal();
        }
        if let Sizing::Fit = node._HeightSizing {
            let mut content_h = 0.0f32;
            match node._Direction {
                LayoutDirection::TopToBottom => {
                    crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_h += get_rect(slots, c).height; });
                    if child_len > 1 { content_h += (child_len - 1) as f32 * node._ChildGap; }
                }
                LayoutDirection::LeftToRight => {
                    crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| { content_h = content_h.max(get_rect(slots, c).height); });
                }
            }
            b.height = content_h + node._Padding.TotalVertical();
        }
        set_rect(slots, node, b);
        return b;
    }

    // Position the borrowed node's descendants and append their render commands
    fn position(node: &Cask, parent_b: Rect, slots: &mut Vec<(usize, Rect)>, commands: &mut Vec<CaskRenderCommand>)
    {
        EmitCommands(node, parent_b, commands);
        if matches!(node._Kind, CaskKind::Label(_)) { return; }
        let parent_inner_w = (parent_b.width - node._Padding.TotalHorizontal()).max(0.0);
        let parent_inner_h = (parent_b.height - node._Padding.TotalVertical()).max(0.0);
        let child_len = node._Children.len();
        let gaps = if child_len > 1 { (child_len - 1) as f32 * node._ChildGap } else { 0.0 };
        let mut grow_w = 0u32;
        let mut fixed_w = 0.0f32;
        let mut grow_h = 0u32;
        let mut fixed_h = 0.0f32;
        crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| {
            let cb = get_rect(slots, c);
            if c._WidthSizing == Sizing::Grow { grow_w += 1; } else { fixed_w += cb.width; }
            if c._HeightSizing == Sizing::Grow { grow_h += 1; } else { fixed_h += cb.height; }
        });
        let each_grow_w = if grow_w > 0 { (parent_inner_w - fixed_w - gaps).max(0.0) / grow_w as f32 } else { 0.0 };
        let each_grow_h = if grow_h > 0 { (parent_inner_h - fixed_h - gaps).max(0.0) / grow_h as f32 } else { 0.0 };
        let mut cur = Point::New(parent_b.x + node._Padding.left, parent_b.y + node._Padding.top);
        crate::silo::Arr::from(node._Children.as_slice()).Traverse(|c| {
            let mut cb = get_rect(slots, c);
            if c._WidthSizing == Sizing::Grow {
                cb.width = if node._Direction == LayoutDirection::LeftToRight { each_grow_w } else { parent_inner_w };
            }
            if c._HeightSizing == Sizing::Grow {
                cb.height = if node._Direction == LayoutDirection::TopToBottom { each_grow_h } else { parent_inner_h };
            }
            cb.x = cur.x;
            cb.y = cur.y;
            match node._Direction {
                LayoutDirection::LeftToRight => cur.x += cb.width + node._ChildGap,
                LayoutDirection::TopToBottom => cur.y += cb.height + node._ChildGap,
            }
            position(c, cb, slots, commands);
        });
    }

    let mut root_b = measure(root, &mut slots);
    root_b.x = origin_x;
    root_b.y = origin_y;
    let mut commands = Vec::with_capacity(64);
    position(root, root_b, &mut slots, &mut commands);
    return commands;
}

//---------------------------------------------------------------------------------------------------------------------------------
