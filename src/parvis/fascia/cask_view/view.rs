// cask_view/view.rs -----------------------------------------------------------------------------
//! Iced toolbar, breadcrumbs, hierarchy rail, and tab wrapper for `Cask2dViewerState`.

use super::*;
use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::tabs::TabId;
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use iced::widget::{
    Space, button, column, container, row, text, text_input,
};
use iced::{Alignment, Element, Length};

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
pub(crate) fn  ViewRunSchematic<'a, Message: 'static + Clone>(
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
