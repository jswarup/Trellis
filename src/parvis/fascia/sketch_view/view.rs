// sketch_view/view.rs ----------------------------------------------------------------------------
//! Iced ribbon, contextual strip, context menu, statusbar, and tab layout for `SketchViewerState`.

use super::*;
use crate::fascia::sketch_inspector::view_sketch_inspector;
use crate::fascia::sketch_tool::SketchToolKind;
use crate::fascia::tabs::TabId;
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

fn sketch_menu_root_button<'a, Message: 'static>(title: String, palette: ThemePalette)
                                                 -> button::Button<'a, Message>
{
    button(text(title).size(12).style(move |_| text::Style {
        color: Some(palette.text_primary),
    }))
    .padding([4, 8])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
}

// Sketch menu item button
fn sketch_menu_item_button<'a, Message: 'static + Clone>(label: &'static str,
                                                         shortcut: Option<&'static str>,
                                                         action: Option<Message>,
                                                         palette: ThemePalette)
                                                         -> button::Button<'a, Message>
{
    let mut content = row![
        text(label).size(12).style(move |_| text::Style {
            color: Some(palette.text_primary),
        })
    ].align_y(Alignment::Center)
                      .width(Length::Fill);

    if let Some(sc) = shortcut {
        content = content.push(Space::new().width(Length::Fill))
                         .push(text(sc).size(10).style(move |_| {
                                                    text::Style { color: Some(palette.text_muted), }
                                                }));
    }
    let mut btn =
        button(content).padding([4, 8])
                       .width(Length::Fill)
                       .style(move |_, status| FasciaStyle::menu_item_button(palette, status));

    if let Some(msg) = action {
        btn = btn.on_press(msg);
    }
    btn
}

// Render sketch ribbon
fn render_sketch_ribbon<'a, Message: 'static + Clone>(state: &'a SketchViewerState,
                                                      palette: ThemePalette,
                                                      map_action: impl Fn(SketchViewAction) -> Message
                                                      + Copy
                                                      + 'static)
                                                      -> Element<'a, Message>
{
    let active_tool = state.tool_ctrl.Tool();

    let tool_btn =
        |icon: &'static str, name: &'static str, sc: &'static str, tool: SketchToolKind| {
            let is_active = active_tool == tool;
            let btn =
                button(text(icon).size(14).style(move |_| {
                                              text::Style { color: Some(if is_active {
                                                                            palette.accent
                                                                        } else {
                                                                            palette.text_primary
                                                                        }), }
                                          })).padding([4, 8])
                                             .style(move |_, status| {
                                                 FasciaStyle::tab_button(palette, is_active, status)
                                             })
                                             .on_press(map_action(SketchViewAction::SetTool(tool)));

            let tip = format!("{} ({})", name, sc);
            iced::widget::tooltip(btn, text(tip).size(11), iced::widget::tooltip::Position::Bottom)
            .gap(4).padding(6).style(move |_| FasciaStyle::sidebar_container(palette))
        };

    let sub_template = |items: Vec<_>| Menu::new(items).max_width(210.0).offset(2.0);

    // File Menu Dropdown
    let file_items = vec![
        Item::new(sketch_menu_item_button("💾 Save", Some("Ctrl+S"), Some(map_action(SketchViewAction::Save)), palette)),
        Item::new(sketch_menu_item_button("📁 Save As...", None, Some(map_action(SketchViewAction::SaveAs)), palette)),
        Item::new(sketch_menu_item_button("📦 Save Binary (.flx)", None, Some(map_action(SketchViewAction::SaveFormat(FluxFileFormat::Binary))), palette)),
        Item::new(sketch_menu_item_button("📝 Save Text (.tflx)", None, Some(map_action(SketchViewAction::SaveFormat(FluxFileFormat::Text))), palette)),
        Item::new(sketch_menu_item_button("⤓ Export SVG", None, Some(map_action(SketchViewAction::ExportSvg)), palette)),
        Item::new(sketch_menu_item_button("↺ Revert / Restore", None, Some(map_action(SketchViewAction::Restore)), palette)),
    ];
    let file_root = Item::with_menu(sketch_menu_root_button("💾 File ▾".to_string(), palette),
                                    sub_template(file_items));
    let file_menu = MenuBar::new(vec![file_root]);

    // Workplane Dropdown
    let plane_preset = state.doc.Plane().PresetName();
    let plane_label = match plane_preset {
        "XY (Front)" => "◫ Plane: XY ▾",
        "XZ (Top)" => "◫ Plane: XZ ▾",
        "YZ (Right)" => "◫ Plane: YZ ▾",
        _ => "◫ Plane: 3D ▾",
    };
    let plane_items = vec![
        Item::new(sketch_menu_item_button("◫ XY (Front)   [Z=0]", None, Some(map_action(SketchViewAction::SetWorkplane(SketchPlane::Xy()))), palette)),
        Item::new(sketch_menu_item_button("◫ XZ (Top)     [Y=0]", None, Some(map_action(SketchViewAction::SetWorkplane(SketchPlane::Xz()))), palette)),
        Item::new(sketch_menu_item_button("◫ YZ (Right)   [X=0]", None, Some(map_action(SketchViewAction::SetWorkplane(SketchPlane::Yz()))), palette)),
        Item::new(sketch_menu_item_button("↕ Offset +10 mm", None, Some(map_action(SketchViewAction::OffsetWorkplane(10.0))), palette)),
        Item::new(sketch_menu_item_button("↕ Offset -10 mm", None, Some(map_action(SketchViewAction::OffsetWorkplane(-10.0))), palette)),
    ];
    let plane_root = Item::with_menu(sketch_menu_root_button(plane_label.to_string(), palette),
                                     sub_template(plane_items));
    let plane_menu = MenuBar::new(vec![plane_root]);

    // 3D Extrude, Revolve & Wire Buttons
    let depth = state.inspector
                     .ExtrudeDepth()
                     .parse::<f64>()
                     .unwrap_or(10.0);
    let extrude_btn = {
        let btn = button(
            row![
                text("🧊").size(13),
                Space::new().width(Length::Fixed(4.0)),
                text(format!("Extrude ({:.0}mm)", depth)).size(11),
            ].align_y(Alignment::Center)
        )
        .padding([4, 8])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(map_action(SketchViewAction::Extrude3d(depth)));
        iced::widget::tooltip(btn, text("Extrude closed 2D profiles into watertight 3D solid").size(11), iced::widget::tooltip::Position::Bottom)
            .gap(4).padding(6).style(move |_| FasciaStyle::sidebar_container(palette))
    };

    let revolve_items = vec![
        Item::new(sketch_menu_item_button("🔄 Lathe 360° (Y-Spindle)", None, Some(map_action(SketchViewAction::Revolve3d { axis: crate::fleck::RevolveAxis::Y, angle_deg: 360.0 })), palette)),
        Item::new(sketch_menu_item_button("🔄 Lathe 180° (Y-Spindle)", None, Some(map_action(SketchViewAction::Revolve3d { axis: crate::fleck::RevolveAxis::Y, angle_deg: 180.0 })), palette)),
        Item::new(sketch_menu_item_button("🔄 Lathe 90° (Y-Spindle)", None, Some(map_action(SketchViewAction::Revolve3d { axis: crate::fleck::RevolveAxis::Y, angle_deg: 90.0 })), palette)),
        Item::new(sketch_menu_item_button("🔄 Shaft 360° (X-Axis)", None, Some(map_action(SketchViewAction::Revolve3d { axis: crate::fleck::RevolveAxis::X, angle_deg: 360.0 })), palette)),
    ];
    let revolve_root = Item::with_menu(sketch_menu_root_button("🔄 Revolve ▾".to_string(),
                                                               palette),
                                       sub_template(revolve_items));
    let revolve_menu = MenuBar::new(vec![revolve_root]);

    let wire_btn = {
        let btn = button(
            row![
                text("🌐").size(13),
                Space::new().width(Length::Fixed(4.0)),
                text("3D Wire").size(11),
            ].align_y(Alignment::Center)
        )
        .padding([4, 8])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(map_action(SketchViewAction::View3dWireframe));
        iced::widget::tooltip(btn, text("Project 2D sketch into 3D world wireframe").size(11), iced::widget::tooltip::Position::Bottom)
            .gap(4).padding(6).style(move |_| FasciaStyle::sidebar_container(palette))
    };

    let icon_action_btn = |icon: &'static str,
                           tip_text: &'static str,
                           action: SketchViewAction,
                           enabled: bool| {
        let btn = button(text(icon).size(13).style(move |_| {
                                                text::Style { color: Some(if enabled {
                                                                              palette.text_primary
                                                                          } else {
                                                                              palette.text_muted
                                                                          }), }
                                            })).padding([4, 8])
                                               .style(move |_, status| {
                                                   FasciaStyle::toolbar_button(palette, status)
                                               })
                                               .on_press_maybe(enabled.then(|| map_action(action)));

        iced::widget::tooltip(btn, text(tip_text).size(11), iced::widget::tooltip::Position::Bottom)
            .gap(4).padding(6).style(move |_| FasciaStyle::sidebar_container(palette))
    };

    let divider = || {
        container(Space::new().width(Length::Fixed(1.0))
                              .height(Length::Fixed(18.0))).style(move |_| {
                                                               container::Style {
                background: Some(iced::Background::Color(palette.border_subtle)),
                ..Default::default()
            }
                                                           })
    };

    let ribbon_content = row![
             text("SKETCH").size(11)
                           .style(move |_| text::Style { color: Some(palette.accent), }),
             text("·").size(11)
                      .style(move |_| text::Style { color: Some(palette.text_muted), }),
             text(&state.title).size(12)
                               .style(move |_| text::Style { color: Some(palette.text_primary), }),
             text(if state.IsDirty() { "●" } else { "○" }).size(9)
                                                          .style(move |_| {
                                                              text::Style {
            color: Some(if state.IsDirty() { palette.accent } else { palette.text_muted }),
        }
                                                          }),
             Space::new().width(Length::Fixed(6.0)),
             file_menu,
             Space::new().width(Length::Fixed(6.0)),
             divider(),
             Space::new().width(Length::Fixed(6.0)),
             tool_btn("↖", "Select / Transform", "V", SketchToolKind::Select),
             tool_btn("╱", "Line", "L", SketchToolKind::Line),
             tool_btn("⬡", "Polyline", "P", SketchToolKind::Polyline),
             tool_btn("◯", "Circle", "C", SketchToolKind::Circle),
             tool_btn("⌒", "Circular Arc", "A", SketchToolKind::Arc),
             tool_btn("⬭", "Ellipse", "E", SketchToolKind::Ellipse),
             tool_btn(
            "◜",
            "Elliptic Arc",
            "Shift+E",
            SketchToolKind::EllipticalArc
        ),
             tool_btn("◠", "Corner Fillet", "F", SketchToolKind::Fillet),
             tool_btn("◿", "Corner Chamfer", "Shift+F", SketchToolKind::Chamfer),
             tool_btn("📏", "Dimension", "D", SketchToolKind::Dimension),
             Space::new().width(Length::Fixed(6.0)),
             divider(),
             Space::new().width(Length::Fixed(6.0)),
             plane_menu,
             Space::new().width(Length::Fixed(4.0)),
             extrude_btn,
             revolve_menu,
             wire_btn,
             Space::new().width(Length::Fixed(6.0)),
             divider(),
             Space::new().width(Length::Fixed(6.0)),
             icon_action_btn(
            "↩",
            "Undo (Ctrl+Z)",
            SketchViewAction::Undo,
            state.CanUndo()
        ),
             icon_action_btn(
            "↪",
            "Redo (Ctrl+Y)",
            SketchViewAction::Redo,
            state.CanRedo()
        ),
             Space::new().width(Length::Fixed(4.0)),
             icon_action_btn("⛶", "Fit to Screen (F)", SketchViewAction::FitAll, true),
             icon_action_btn("1:1", "Reset 100% Zoom", SketchViewAction::ResetView, true),
             icon_action_btn(
            "◧",
            "Toggle Side Panel",
            SketchViewAction::TogglePanel,
            true
        ),
        ].spacing(4)
                         .padding([3, 10])
                         .align_y(Alignment::Center);

    container(
        scrollable(ribbon_content).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::default()))
    )
    .width(Length::Fill)
    .style(move |_| FasciaStyle::menubar_container(palette))
    .into()
}

// Render contextual strip
fn render_contextual_strip<'a, Message: 'static + Clone>(state: &'a SketchViewerState,
                                                         palette: ThemePalette,
                                                         map_action: impl Fn(SketchViewAction)
                                                            -> Message
                                                         + Copy
                                                         + 'static)
                                                         -> Element<'a, Message>
{
    match state.tool_ctrl.Tool() {
        SketchToolKind::Fillet => {
            let r = state.tool_ctrl.FilletRadius();
            let strip = row![
                text("Corner Fillet: Click two intersecting or connected lines.").size(11).style(move |_| text::Style { color: Some(palette.accent) }),
                Space::new().width(Length::Fixed(12.0)),
                text(format!("Radius: {:.1} mm", r)).size(11).style(move |_| text::Style { color: Some(palette.text_primary) }),
                Space::new().width(Length::Fixed(6.0)),
                button(text("2mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetFilletRadius(2.0))),
                button(text("5mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetFilletRadius(5.0))),
                button(text("10mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetFilletRadius(10.0))),
                button(text("20mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetFilletRadius(20.0))),
            ].spacing(4).align_y(Alignment::Center);

            return container(strip).padding([3, 12])
                                   .width(Length::Fill)
                                   .style(move |_| FasciaStyle::sidebar_container(palette))
                                   .into();
        }
        SketchToolKind::Chamfer => {
            let d = state.tool_ctrl.ChamferDistance();
            let strip = row![
                text("Corner Chamfer: Click two intersecting or connected lines.").size(11).style(move |_| text::Style { color: Some(palette.accent) }),
                Space::new().width(Length::Fixed(12.0)),
                text(format!("Distance: {:.1} mm", d)).size(11).style(move |_| text::Style { color: Some(palette.text_primary) }),
                Space::new().width(Length::Fixed(6.0)),
                button(text("2mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetChamferDistance(2.0))),
                button(text("5mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetChamferDistance(5.0))),
                button(text("10mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetChamferDistance(10.0))),
                button(text("20mm").size(11)).padding([1, 6]).style(move |_, s| FasciaStyle::toolbar_button(palette, s)).on_press(map_action(SketchViewAction::SetChamferDistance(20.0))),
            ].spacing(4).align_y(Alignment::Center);

            return container(strip).padding([3, 12])
                                   .width(Length::Fill)
                                   .style(move |_| FasciaStyle::sidebar_container(palette))
                                   .into();
        }
        SketchToolKind::Dimension => {
            let strip = row![
                text("📏 Dimension Tool (ISO/ANSI):").size(11).style(move |_| text::Style { color: Some(palette.accent) }),
                Space::new().width(Length::Fixed(8.0)),
                text("Click a line or two points to place linear dimension. Click a circle or arc for radius callout.").size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }),
            ].align_y(Alignment::Center);

            return container(strip).padding([3, 12])
                                   .width(Length::Fill)
                                   .style(move |_| FasciaStyle::sidebar_container(palette))
                                   .into();
        }
        _ => {}
    }

    let sel_dim_id = state.tool_ctrl.SelectedDimensionId();
    if sel_dim_id != u32::MAX
       && let Some(dim) = state.doc.FindDimension(sel_dim_id)
    {
        let del_btn = button(text("🗑 Delete").size(11))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::tab_close_button(palette, status))
            .on_press(map_action(SketchViewAction::DeleteDimension(dim._Id)));
        let strip = row![
            text(format!("📏 Dimension #{} ({:?})", dim._Id, dim._Kind)).size(11).style(move |_| text::Style { color: Some(palette.accent) }),
            Space::new().width(Length::Fixed(8.0)),
            text(format!("Value: {}", dim.FormattedText(state.doc.Units()))).size(11).style(move |_| text::Style { color: Some(palette.text_primary) }),
            Space::new().width(Length::Fixed(8.0)),
            text(format!("Offset: {:.1}", dim._Offset)).size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }),
            Space::new().width(Length::Fixed(12.0)),
            del_btn,
        ].spacing(4).align_y(Alignment::Center);
        return container(strip).padding([3, 12])
                               .width(Length::Fill)
                               .style(move |_| FasciaStyle::sidebar_container(palette))
                               .into();
    }

    let selected = state.doc.FindEntity(state.tool_ctrl.SelectedEntityId());
    if let Some(entity) = selected {
        let kind_icon = match entity.Primitive() {
            SketchPrimitive::Line(_) => "╱",
            SketchPrimitive::Circle(_) => "◯",
            SketchPrimitive::Arc(_) => "⌒",
            SketchPrimitive::Ellipse(_) => "⬭",
            SketchPrimitive::Polyline(_) => "⬡",
        };
        let const_btn_text = if entity.IsConstruction() {
            "📐 Construction"
        } else {
            "━ Solid"
        };
        let const_btn = button(text(const_btn_text).size(11))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(SketchViewAction::InspectorAction(
                SketchInspectorAction::ToggleEntityConstruction(entity.Id())
            )));

        let dup_btn = button(text("⧉ Duplicate").size(11))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(SketchViewAction::InspectorAction(
                SketchInspectorAction::DuplicateEntity(entity.Id())
            )));

        let del_btn = button(text("🗑 Delete").size(11))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::tab_close_button(palette, status))
            .on_press(map_action(SketchViewAction::DeleteSelected));

        let depth = state.inspector
                         .ExtrudeDepth()
                         .parse::<f64>()
                         .unwrap_or(10.0);
        let extrude_btn = button(text("🧊 Extrude").size(11))
            .padding([2, 6])
            .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
            .on_press(map_action(SketchViewAction::Extrude3d(depth)));

        let mut row = row![
            text(format!("{} #{}", kind_icon, entity.Id())).size(11).style(move |_| text::Style { color: Some(palette.accent) }),
            Space::new().width(Length::Fixed(8.0)),
            const_btn,
            dup_btn,
            del_btn,
            extrude_btn,
        ].spacing(6).align_y(Alignment::Center);

        if matches!( entity.Primitive(), SketchPrimitive::Line( _)) {
            row = row.push( button( text( "Road flow").size( 11)).padding( [2, 6])
                .on_press( map_action( SketchViewAction::Road( RoadAction::Run))));
        }
        if matches!(entity.Primitive(),
                    SketchPrimitive::Circle(_)
                    | SketchPrimitive::Arc(_)
                    | SketchPrimitive::Ellipse(_))
        {
            row = row.push(Space::new().width(Length::Fixed(12.0)))
                .push(text("Start:").size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }))
                .push(text_input("", &state._ArcStart).size(11).padding([2, 6]).width(55)
                    .on_input(move |v| map_action(SketchViewAction::ArcStart(v)))
                    .on_submit(map_action(SketchViewAction::ApplyArc)))
                .push(text("Sweep:").size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }))
                .push(text_input("", &state._ArcSweep).size(11).padding([2, 6]).width(55)
                    .on_input(move |v| map_action(SketchViewAction::ArcSweep(v)))
                    .on_submit(map_action(SketchViewAction::ApplyArc)))
                .push(button(text("✓ Apply").size(11)).padding([2, 6])
                    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
                    .on_press(map_action(SketchViewAction::ApplyArc)));
        }

        container(row).padding([3, 12])
                      .width(Length::Fill)
                      .style(move |_| FasciaStyle::sidebar_container(palette))
                      .into()
    } else {
        Space::new().height(Length::Fixed(0.0)).into()
    }
}

// Render sketch context menu
fn render_sketch_context_menu<'a, Message: 'static + Clone>(state: &'a SketchViewerState, x: f32,
                                                            y: f32, palette: ThemePalette,
                                                            map_action: impl Fn(SketchViewAction)
                                                               -> Message
                                                            + Copy
                                                            + 'static)
                                                            -> Element<'a, Message>
{
    let selected = state.doc.FindEntity(state.tool_ctrl.SelectedEntityId());
    let mut items = column![].spacing(3);

    let menu_btn = |icon: &'static str, label: &'static str, action: SketchViewAction| {
        button(row![
                text(icon).size(13),
                Space::new().width(Length::Fixed(6.0)),
                text(label).size(12).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
            ].align_y(Alignment::Center)).width(Length::Fixed(190.0))
                                         .padding([5, 8])
                                         .style(move |_, status| {
                                             FasciaStyle::menu_item_button(palette, status)
                                         })
                                         .on_press(map_action(action))
    };

    if let Some(entity) = selected {
        let title = format!("{} #{}", entity.Primitive().KindName(), entity.Id());
        items =
            items.push(text(title).size(11)
                                  .style(move |_| text::Style { color: Some(palette.accent), }));
        let const_label = if entity.IsConstruction() {
            "━ Solid Line"
        } else {
            "📐 Construction"
        };
        items = items.push(menu_btn("📐", const_label, SketchViewAction::InspectorAction(
            SketchInspectorAction::ToggleEntityConstruction(entity.Id())
        )));
        items = items.push(menu_btn("⧉", "Duplicate", SketchViewAction::InspectorAction(
            SketchInspectorAction::DuplicateEntity(entity.Id())
        )));
        items = items.push(menu_btn("🗑", "Delete", SketchViewAction::DeleteSelected));
        let depth = state.inspector
                         .ExtrudeDepth()
                         .parse::<f64>()
                         .unwrap_or(10.0);
        items = items.push(menu_btn("🧊",
                                    "Extrude Profile (3D)",
                                    SketchViewAction::Extrude3d(depth)));
        items = items.push(menu_btn("🔄",
                                    "Revolve Lathe 360° (3D)",
                                    SketchViewAction::Revolve3d { axis:
                                                                      crate::fleck::RevolveAxis::Y,
                                                                  angle_deg: 360.0, }));
    } else {
        items = items.push(text("Canvas Actions").size(11)
                                                 .style(move |_| {
                                                     text::Style { color: Some(palette.accent), }
                                                 }));
        items = items.push(menu_btn("⛶", "Fit All (F)", SketchViewAction::FitAll));
        items = items.push(menu_btn("1:1", "Reset 100% Zoom", SketchViewAction::ResetView));
        items = items.push(menu_btn("◫",
                                    "Workplane: XY (Front)",
                                    SketchViewAction::SetWorkplane(SketchPlane::Xy())));
        items = items.push(menu_btn("◫",
                                    "Workplane: XZ (Top)",
                                    SketchViewAction::SetWorkplane(SketchPlane::Xz())));
        items = items.push(menu_btn("◫",
                                    "Workplane: YZ (Right)",
                                    SketchViewAction::SetWorkplane(SketchPlane::Yz())));
        let depth = state.inspector
                         .ExtrudeDepth()
                         .parse::<f64>()
                         .unwrap_or(10.0);
        items = items.push(menu_btn("🧊",
                                    "Extrude Document (3D)",
                                    SketchViewAction::Extrude3d(depth)));
        items = items.push(menu_btn("🔄",
                                    "Revolve Lathe 360° (3D)",
                                    SketchViewAction::Revolve3d { axis:
                                                                      crate::fleck::RevolveAxis::Y,
                                                                  angle_deg: 360.0, }));
        items = items.push(menu_btn("◠",
                                    "Fillet Corner (F)",
                                    SketchViewAction::SetTool(SketchToolKind::Fillet)));
        items = items.push(menu_btn("◿",
                                    "Chamfer Corner",
                                    SketchViewAction::SetTool(SketchToolKind::Chamfer)));
        items = items.push(menu_btn("📏",
                                    "Dimension Tool (D)",
                                    SketchViewAction::SetTool(SketchToolKind::Dimension)));
        items = items.push(menu_btn("🌐",
                                    "3D Wireframe Preview",
                                    SketchViewAction::View3dWireframe));
    }

    let dismiss_btn =
        button(row![
            text("✕").size(11),
            Space::new().width(Length::Fixed(6.0)),
            text("Dismiss").size(11).style(move |_| text::Style {
                color: Some(palette.text_muted),
            }),
        ].align_y(Alignment::Center)).width(Length::Fixed(190.0))
                                     .padding([3, 8])
                                     .style(move |_, status| {
                                         FasciaStyle::menu_item_button(palette, status)
                                     })
                                     .on_press(map_action(SketchViewAction::DismissContextMenu));

    items = items.push(dismiss_btn);

    let popup_card = container(items).padding([6, 8])
                                     .style(move |_| FasciaStyle::sidebar_container(palette));

    let pad_left = x.clamp(8.0, (state.size[0] - 210.0).max(8.0));
    let pad_top = y.clamp(8.0, (state.size[1] - 220.0).max(8.0));

    container(
        row![
            Space::new().width(Length::Fixed(pad_left)),
            column![
                Space::new().height(Length::Fixed(pad_top)),
                popup_card,
            ]
        ]
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

// Render sketch statusbar
fn render_sketch_statusbar<'a, Message: 'static + Clone>(state: &'a SketchViewerState,
                                                         palette: ThemePalette)
                                                         -> Element<'a, Message>
{
    let tool_name = match state.tool_ctrl.Tool() {
        SketchToolKind::Select => "Select",
        SketchToolKind::Line => "Line",
        SketchToolKind::Polyline => "Polyline",
        SketchToolKind::Circle => "Circle",
        SketchToolKind::Arc => "Arc",
        SketchToolKind::Ellipse => "Ellipse",
        SketchToolKind::EllipticalArc => "Elliptic Arc",
        SketchToolKind::Fillet => "Fillet",
        SketchToolKind::Chamfer => "Chamfer",
        SketchToolKind::Dimension => "Dimension",
        SketchToolKind::Move => "Move",
    };

    let plane_name = state.doc.Plane().PresetName();
    let zoom_pct = (state.zoom * 100.0).round() as i32;
    let ent_count = state.doc.EntityCount();
    let dirty_indicator = if state.IsDirty() {
        "● Unsaved"
    } else if state.path.is_none() {
        "New sketch"
    } else {
        "Saved"
    };

    let status_row = row![
        text(format!("Tool: {}", tool_name)).size(11).style(move |_| text::Style {
            color: Some(palette.accent),
        }),
        Space::new().width(Length::Fixed(14.0)),
        text(format!("Plane: {}", plane_name)).size(11).style(move |_| text::Style {
            color: Some(palette.text_secondary),
        }),
        Space::new().width(Length::Fixed(14.0)),
        text(format!("Entities: {}", ent_count)).size(11).style(move |_| text::Style {
            color: Some(palette.text_muted),
        }),
        Space::new().width(Length::Fixed(14.0)),
        text(format!("Zoom: {}%", zoom_pct)).size(11).style(move |_| text::Style {
            color: Some(palette.text_secondary),
        }),
        Space::new().width(Length::Fill),
        text("Middle-drag: Pan  ·  Scroll: Zoom  ·  Right-click: Context Menu").size(10).style(move |_| text::Style {
            color: Some(palette.text_muted),
        }),
        Space::new().width(Length::Fixed(14.0)),
        text(dirty_indicator).size(11).style(move |_| text::Style {
            color: Some(if state.IsDirty() { palette.accent } else { palette.text_muted }),
        }),
    ]
    .padding([3, 12])
    .align_y(Alignment::Center);

    container(status_row).width(Length::Fill)
                         .style(move |_| FasciaStyle::status_bar_container(palette))
                         .into()
}

/// Constructs the complete interactive Sketch Editor tab UI.
pub fn view_sketch_tab<'a, Message: 'static + Clone>(_tab_id: TabId, state: &'a SketchViewerState,
                                                     palette: ThemePalette,
                                                     map_action: impl Fn(SketchViewAction) -> Message
                                                     + Copy
                                                     + 'static)
                                                     -> Element<'a, Message>
{
    let ribbon = render_sketch_ribbon(state, palette, map_action);
    let contextual = render_contextual_strip(state, palette, map_action);

    let canvas = iced::widget::canvas(SketchCanvasProgram {
        doc: &state.doc,
        ctrl: &state.tool_ctrl,
        canvas_state: &state.canvas_state,
        zoom: state.zoom,
        pan: state.pan,
        palette,
        map_action: move |ca| map_action(SketchViewAction::CanvasAction(ca)),
        _phantom: std::marker::PhantomData,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let mut canvas_stack = iced::widget::stack![canvas];
    if let Some( layer) = road::Overlay( state, palette) {
        canvas_stack = canvas_stack.push( layer);
    }
    if state.doc.EntityCount() == 0 && state.tool_ctrl.DraftGeometry().is_none() {
        canvas_stack = canvas_stack.push(
            container(column![
                text("Start your sketch").size(20).color(palette.text_secondary),
                text("Choose a drawing tool above, or right-click canvas for quick tools.").size(12).color(palette.text_secondary),
                text("L Line  ·  P Polyline  ·  C Circle  ·  A Arc  ·  Esc Cancel").size(11).color(palette.text_muted),
            ].spacing(6)).padding(28),
        );
    }
    if let Some(pos) = state.context_menu {
        canvas_stack = canvas_stack.push(render_sketch_context_menu(state, pos[0], pos[1],
                                                                    palette, map_action));
    }
    let canvas_area: Element<'a, Message> = canvas_stack.into();

    let main_area: Element<'a, Message> = if state.inspector.ShowPanel() {
        row![canvas_area,
             view_sketch_inspector(&state.doc,
                                   &state.tool_ctrl,
                                   &state.inspector,
                                   palette,
                                   move |act| {
                                       map_action(SketchViewAction::InspectorAction(act))
                                   })].height(Length::Fill)
                                      .into()
    } else {
        canvas_area
    };

    let statusbar = render_sketch_statusbar(state, palette);

    let mut editor = column![ribbon, contextual];
    if state._ConfirmRestore {
        let confirm_box = container(column![
            text("Restore saved version?").size(14),
            text("Unsaved changes will be discarded. This cannot be undone.").size(12),
            row![
                button(text("Restore saved version").size(12))
                    .padding([6, 12])
                    .on_press(map_action(SketchViewAction::ConfirmRestore)),
                button(text("Keep editing").size(12))
                    .padding([6, 12])
                    .on_press(map_action(SketchViewAction::CancelRestore)),
            ].spacing(8),
        ].spacing(8)).padding([12, 16])
                          .width(Length::Fill)
                          .style(move |_| FasciaStyle::sidebar_container(palette));
        editor = editor.push(confirm_box);
    }
    if let Some(path) = &state._OverwritePath {
        let overwrite_box = container(column![
            text("Replace existing file?").size(14),
            text(path.to_string_lossy().into_owned()).size(12),
            row![
                button(text("Replace file").size(12))
                    .padding([6, 12])
                    .on_press(map_action(SketchViewAction::ConfirmOverwrite)),
                button(text("Cancel").size(12))
                    .padding([6, 12])
                    .on_press(map_action(SketchViewAction::CancelOverwrite)),
            ].spacing(8),
        ].spacing(8)).padding([12, 16])
                            .width(Length::Fill)
                            .style(move |_| FasciaStyle::sidebar_container(palette));
        editor = editor.push(overwrite_box);
    }

    editor = editor.push(main_area);
    if let Some( panel) = &state._Road {
        editor = editor.push( panel.View( state, palette, move |action| map_action( SketchViewAction::Road( action))));
    }
    if let Some(message) = &state.status_message {
        editor = editor.push(
            container(text(message).size(12).color(palette.text_primary))
                .padding([6, 16])
                .width(Length::Fill)
                .style(move |_| FasciaStyle::menubar_container(palette))
        );
    }
    editor = editor.push(statusbar);

    container(editor.width(Length::Fill).height(Length::Fill))
        .style(move |_| FasciaStyle::content_container(palette))
        .into()
}

//-------------------------------------------------------------------------------------------------
