// examples_workspace/view.rs ---------------------------------------------------------------------
//! Iced view builders for the Examples gallery, detail workspace, and split circuit+timing pane.

use super::*;
use crate::fascia::cask_view::ViewRunSchematic;
use crate::fascia::geometry_view::ViewGeometry;
use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::math_view::ViewMathTab;
use crate::fascia::plot2d::ViewPlot2d;
use crate::fascia::theme::{FasciaStyle, ThemePalette, default_code_font};
use crate::fascia::waveform::view_waveform;
use crate::fenst::example::ExampleOperationReview;
use crate::fenst::waveform::CursorMarker;
use crate::swarm::ops::StandardOpCompletion;
use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Background, Element, Length};

pub fn ViewExamplesSidebar<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let header = row![
        text("EXAMPLES").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(Length::Fill),
        text(format!("{}", state.Catalog().len())).size(10).style(move |_| text::Style {
            color: Some(palette.text_muted),
        }),
    ]
    .align_y(Alignment::Center);

    let mut list = column![].spacing(2).width(Length::Fill);
    let mut suites: Vec<(&'static str, usize)> = Vec::new();
    for item in state.Catalog() {
        if let Some(e) = suites.iter_mut().find(|(s, _)| *s == item.suite) {
            e.1 += 1;
        } else {
            suites.push((item.suite, 1));
        }
    }

    let all_active = state.suite_filter.is_none();
    list = list.push(
        button(
            row![
                text("All").size(12).style(move |_| text::Style {
                    color: Some(if all_active { palette.accent } else { palette.text_primary }),
                }),
                Space::new().width(Length::Fill),
                text(format!("{}", state.Catalog().len())).size(11).style(move |_| text::Style {
                    color: Some(palette.text_muted),
                }),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([4, 8])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, all_active, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(None))),
    );

    for (suite, count) in suites {
        let is_active = state.suite_filter.as_deref() == Some(suite);
        let owned = suite.to_string();
        list = list.push(
            button(
                row![
                    text(suite).size(12).style(move |_| text::Style {
                        color: Some(if is_active { palette.accent } else { palette.text_secondary }),
                    }),
                    Space::new().width(Length::Fill),
                    text(format!("{}", count)).size(11).style(move |_| text::Style {
                        color: Some(palette.text_muted),
                    }),
                ]
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([4, 8])
            .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(Some(owned)))),
        );
    }

    if !state.run_order.is_empty() {
        list = list.push(Space::new().height(10));
        list = list.push(
            text("RECENT RUNS").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        );
        for &rid in state.run_order.iter().rev().take(10) {
            if let Some(rec) = state.runs.get(&rid) {
                let status_str = match rec.status {
                    ExampleRunStatus::Running => "…",
                    ExampleRunStatus::Passed => "OK",
                    ExampleRunStatus::Failed(_) => "ERR",
                };
                list = list.push(
                    button(
                        row![
                            text(rec.title.clone()).size(11).style(move |_| text::Style {
                                color: Some(palette.text_primary),
                            }),
                            Space::new().width(Length::Fill),
                            text(status_str).size(10).style(move |_| text::Style {
                                color: Some(palette.accent),
                            }),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(move |_, st| FasciaStyle::tree_row_button(palette, false, st))
                    .on_press(on_action(ExamplesWorkspaceAction::SelectRun(rid))),
                );
            }
        }
    }

    return container(
        column![
            header,
            Space::new().height(8),
            scrollable(list).width(Length::Fill).height(Length::Fill),
        ]
        .padding([10, 12])
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| FasciaStyle::sidebar_container(palette))
    .into();
}

/// Renders the Examples Workspace (Gallery or Detail screen).
pub fn ViewExamplesWorkspace<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let Some(index) = state.SelectedCatalogIndex() else {
        return view_gallery(state, palette, on_action);
    };
    return view_detail(state, index, state.VisibleRun(), palette, on_action);
}

// Build the gallery view
fn view_gallery<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let header = row![
        ViewIcon(IconId::ExampleBolt, 16.0, palette.accent),
        Space::new().width(8),
        text("Examples").size(18).style(move |_| text::Style { color: Some(palette.text_primary) }),
        Space::new().width(Length::Fill),
        text_input("Search examples...", &state.search_query)
            .id(EXAMPLE_SEARCH_ID)
            .on_input(move |s| on_action(ExamplesWorkspaceAction::SearchChanged(s)))
            .width(Length::Fixed(240.0))
            .padding([6, 10])
            .size(12),
    ]
    .align_y(Alignment::Center);

    let catalog = state.Catalog();
    let mut suite_counts: Vec<(&'static str, usize)> = Vec::new();
    for item in catalog {
        if let Some(entry) = suite_counts.iter_mut().find(|(s, _)| *s == item.suite) {
            entry.1 += 1;
        } else {
            suite_counts.push((item.suite, 1));
        }
    }

    let all_active = state.suite_filter.is_none();
    let mut pills = row![
        button(text(format!("All {}", catalog.len())).size(12).style(move |_| text::Style {
            color: Some(if all_active { palette.accent } else { palette.text_secondary }),
        }))
        .padding([4, 10])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, all_active, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(None))),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    for (suite, count) in suite_counts {
        let is_active = state.suite_filter.as_deref() == Some(suite);
        let suite_owned = suite.to_string();
        pills = pills.push(
            button(text(format!("{} {}", suite, count)).size(12).style(move |_| text::Style {
                color: Some(if is_active { palette.accent } else { palette.text_secondary }),
            }))
            .padding([4, 10])
            .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectSuite(Some(suite_owned)))),
        );
    }

    let q = state.search_query.trim().to_lowercase();
    let mut filtered: Vec<&CatalogItem> = catalog
        .iter()
        .filter(|item| {
            let suite_ok = state
                .suite_filter
                .as_deref()
                .is_none_or(|s| s == item.suite);
            let query_ok = q.is_empty()
                || item.title.to_lowercase().contains(&q)
                || item.name.to_lowercase().contains(&q)
                || item.suite.to_lowercase().contains(&q)
                || item.summary.to_lowercase().contains(&q);
            suite_ok && query_ok
        })
        .collect();

    let is_default_all = q.is_empty() && state.suite_filter.is_none();
    if is_default_all {
        filtered.sort_by_key(|item| (item.featured_rank.unwrap_or(u8::MAX), item.catalog_index));
    } else {
        filtered.sort_by(|a, b| a.title.cmp(&b.title));
    }

    let mut body = column![].spacing(12).width(Length::Fill);
    if catalog.is_empty() {
        body = body.push(
            container(
                text("This build contains no registered XplrExamples.")
                    .size(13)
                    .style(move |_| text::Style { color: Some(palette.text_muted) }),
            )
            .padding(24),
        );
    } else if filtered.is_empty() {
        body = body.push(
            container(
                column![
                    text("No examples match the current filter.").size(13).style(move |_| text::Style {
                        color: Some(palette.text_secondary),
                    }),
                    button(text("Clear filters").size(12))
                        .padding([5, 12])
                        .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                        .on_press(on_action(ExamplesWorkspaceAction::ClearFilters)),
                ]
                .spacing(10),
            )
            .padding(20),
        );
    } else {
        if is_default_all {
            let featured: Vec<&CatalogItem> = filtered
                .iter()
                .copied()
                .filter(|item| item.featured_rank.is_some())
                .collect();
            for pair in featured.chunks(2) {
                let mut r = row![].spacing(12).width(Length::Fill);
                for item in pair {
                    r = r.push(view_featured_card(item, state.LatestRunFor(item.catalog_index), palette, on_action));
                }
                if pair.len() == 1 {
                    r = r.push(Space::new().width(Length::Fill));
                }
                body = body.push(r);
            }
            for item in filtered.into_iter().filter(|item| item.featured_rank.is_none()) {
                body = body.push(view_catalog_row(item, state.LatestRunFor(item.catalog_index), palette, on_action));
            }
        } else {
            for item in filtered {
                body = body.push(view_catalog_row(item, state.LatestRunFor(item.catalog_index), palette, on_action));
            }
        }
    }

    return container(
        column![
            header,
            Space::new().height(12),
            scrollable(pills).direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::default().width(4.0),
            )),
            Space::new().height(12),
            scrollable(body).width(Length::Fill).height(Length::Fill),
        ]
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
}

// Build the featured card view
fn view_featured_card<'a, Message: 'static + Clone>(
    item: &CatalogItem,
    latest_run: Option<&ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let status_badge = match latest_run.map(|r| &r.status) {
        Some(ExampleRunStatus::Running) => "Running…",
        Some(ExampleRunStatus::Passed) => "Passed",
        Some(ExampleRunStatus::Failed(_)) => "Failed",
        None => item.suite,
    };
    let card = container(
        column![
            row![
                text(item.title.clone()).size(14).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
                Space::new().width(Length::Fill),
                text(status_badge.to_string()).size(11).style(move |_| text::Style {
                    color: Some(palette.accent),
                }),
            ]
            .align_y(Alignment::Center),
            text(item.summary.clone()).size(12).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }),
            text(format!("{} · {}", item.suite, item.name))
                .size(11)
                .font(default_code_font(crate::fascia::FasciaTheme::default()))
                .style(move |_| text::Style { color: Some(palette.text_muted) }),
        ]
        .spacing(6),
    )
    .padding(14)
    .width(Length::Fill)
    .style(move |_| FasciaStyle::card_container(palette));

    return mouse_area(card)
        .on_press(on_action(ExamplesWorkspaceAction::RunExample(item.catalog_index)))
        .into();
}

// Build the catalog row view
fn view_catalog_row<'a, Message: 'static + Clone>(
    item: &CatalogItem,
    latest_run: Option<&ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let status_txt = match latest_run.map(|r| &r.status) {
        Some(ExampleRunStatus::Running) => "Running",
        Some(ExampleRunStatus::Passed) => "Passed",
        Some(ExampleRunStatus::Failed(_)) => "Failed",
        None => "",
    };
    let row_content = row![
        column![
            text(item.title.clone()).size(13).style(move |_| text::Style {
                color: Some(palette.text_primary),
            }),
            text(item.summary.clone()).size(11).style(move |_| text::Style {
                color: Some(palette.text_secondary),
            }),
        ]
        .spacing(2)
        .width(Length::Fill),
        text(item.suite).size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(12),
        text(status_txt.to_string()).size(11).style(move |_| text::Style {
            color: Some(palette.accent),
        }),
    ]
    .align_y(Alignment::Center);

    return button(row_content)
        .width(Length::Fill)
        .padding([8, 12])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, false, st))
        .on_press(on_action(ExamplesWorkspaceAction::RunExample(item.catalog_index)))
        .into();
}

// Build the detail view
fn view_detail<'a, Message: 'static + Clone>(
    state: &'a ExamplesWorkspaceState,
    catalog_idx: usize,
    run: Option<&'a ExampleRunRecord>,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let Some(item) = state.Catalog().get(catalog_idx) else {
        return view_gallery(state, palette, on_action);
    };
    let header = row![
        button(text("< Examples").size(12))
            .padding([4, 10])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::BackToGallery)),
        Space::new().width(10),
        text(format!("{} / {}", item.suite, item.title)).size(15).style(move |_| text::Style {
            color: Some(palette.text_primary),
        }),
    ]
    .align_y(Alignment::Center);

    let Some(rec) = run else {
        return container(
            column![
                header,
                Space::new().height(24),
                container(
                    column![
                        text(item.title.clone()).size(18).style(move |_| text::Style {
                            color: Some(palette.text_primary),
                        }),
                        text(item.summary.clone()).size(13).style(move |_| text::Style {
                            color: Some(palette.text_secondary),
                        }),
                        text(item.uri.clone()).size(11).style(move |_| text::Style {
                            color: Some(palette.text_muted),
                        }),
                    ]
                    .spacing(8),
                )
                .padding(20)
                .width(Length::Fill)
                .style(move |_| FasciaStyle::card_container(palette)),
            ]
            .padding(20)
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
    };

    let rid = rec.run_id;
    let mut tabs_row = row![].spacing(6).align_y(Alignment::Center);
    if rec.schematic.is_some() {
        tabs_row = tabs_row.push(mode_tab("Circuit + timing", DetailViewMode::Schematic, rec.view_mode, rid, palette, on_action));
    }
    if rec.fresco.is_some() {
        tabs_row = tabs_row.push(mode_tab("MathView", DetailViewMode::MathView, rec.view_mode, rid, palette, on_action));
        tabs_row = tabs_row.push(mode_tab("2D Plot", DetailViewMode::Plot2d, rec.view_mode, rid, palette, on_action));
        tabs_row = tabs_row.push(mode_tab("3D Surface", DetailViewMode::Plot3d, rec.view_mode, rid, palette, on_action));
    } else if rec.plot_3d.is_some() {
        tabs_row = tabs_row.push(mode_tab("3D View", DetailViewMode::Plot3d, rec.view_mode, rid, palette, on_action));
    }
    if rec.waveform.is_some() && rec.schematic.is_none() {
        tabs_row = tabs_row.push(mode_tab("Timing focus", DetailViewMode::Waveform, rec.view_mode, rid, palette, on_action));
    }
    if rec.OperationReview().is_some() {
        tabs_row = tabs_row.push(mode_tab("Compute review", DetailViewMode::OperationReview, rec.view_mode, rid, palette, on_action));
    }
    let has_primary_view = rec.schematic.is_some() || rec.waveform.is_some() || rec.fresco.is_some()
        || rec.plot_2d.is_some() || rec.plot_3d.is_some() || rec.OperationReview().is_some();
    if !has_primary_view {
        tabs_row = tabs_row.push(mode_tab("Result tree", DetailViewMode::ResultTree, rec.view_mode, rid, palette, on_action));
    }
    tabs_row = tabs_row.push(Space::new().width(Length::Fill));

    if IsRubeExampleUri(&item.uri) && matches!(rec.status, ExampleRunStatus::Passed) {
        if rec.PendingRecording().is_some() {
            tabs_row = tabs_row.push(
                button(text("Simulating…").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st)),
            );
        } else if rec.waveform.is_some() {
            tabs_row = tabs_row.push(
                button(text("Restart sim").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::RestartSimulation(rid)))),
            );
            tabs_row = tabs_row.push(
                button(text("Extend sim").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::ExtendSimulation(rid)))),
            );
        } else {
            tabs_row = tabs_row.push(
                button(text("Simulate").size(11))
                    .padding([4, 10])
                    .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
                    .on_press_maybe(rec.CanRecordDadda().then(|| on_action(ExamplesWorkspaceAction::RestartSimulation(rid)))),
            );
        }
    }

    let main_pane: Element<'a, Message> = match rec.status {
        ExampleRunStatus::Running => container(
            text("Executing example on Heist worker...")
                .size(13)
                .style(move |_| text::Style { color: Some(palette.text_secondary) }),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        ExampleRunStatus::Failed(ref err) => container(
            column![
                text("Execution Failed").size(15).style(move |_| text::Style {
                    color: Some(palette.status_error()),
                }),
                text(err.clone()).size(12).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
            ]
            .spacing(8),
        )
        .padding(20)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        ExampleRunStatus::Passed => match rec.view_mode {
            DetailViewMode::Schematic => {
                if let Some(ref schematic) = rec.schematic {
                    if let Some(waveform) = &rec.waveform {
                        view_circuit_and_timing(rid, rec, schematic, waveform, palette, on_action)
                    } else {
                        let circuit = ViewRunSchematic(schematic, palette, move |action| {
                            return on_action(ExamplesWorkspaceAction::Schematic(rid, action));
                        });
                        column![circuit, container(row![
                            ViewIcon(IconId::Pin, 18.0, palette.accent),
                            text(format!("{} · Click pin/wire to inspect · Double-click module to drill in",
                                schematic.Viewer().uri)).size(12)
                        ].spacing(10)).padding(10)].height(Length::Fill).into()
                    }
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::MathView => {
                if let Some(ref mv) = rec.fresco {
                    ViewMathTab(mv, move |a| on_action(ExamplesWorkspaceAction::MathView(rid, a)), palette)
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Plot2d => {
                if let Some(ref p2) = rec.plot_2d {
                    ViewPlot2d(p2, palette, move |a| on_action(ExamplesWorkspaceAction::Plot2d(rid, a)))
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Plot3d => {
                if let Some(ref p3) = rec.plot_3d {
                    ViewGeometry(rid, p3, palette, move |a| on_action(ExamplesWorkspaceAction::Plot3d(rid, a)))
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::Waveform => {
                if let (Some(schematic), Some(waveform)) = (&rec.schematic, &rec.waveform) {
                    view_circuit_and_timing(rid, rec, schematic, waveform, palette, on_action)
                } else if let Some(ref wf) = rec.waveform {
                    let waveform = view_waveform(wf, palette, move |a| on_action(ExamplesWorkspaceAction::Waveform(rid, a)));
                    if let Some(samples) = view_recording_samples(rid, rec, wf, palette, on_action) {
                        column![samples, waveform].spacing(4).width(Length::Fill).height(Length::Fill).into()
                    } else {
                        waveform
                    }
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
            DetailViewMode::ResultTree => view_result_tree(rec, palette, on_action),
            DetailViewMode::OperationReview => {
                if let Some(result) = rec.OperationReview() {
                    ViewOperationReview(result)
                } else {
                    view_result_tree(rec, palette, on_action)
                }
            }
        },
    };

    let mut content_row = row![
        container(main_pane)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| FasciaStyle::card_container(palette)),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill);

    if rec.view_mode == DetailViewMode::ResultTree && rec.inspector_open
        && rec.selected_node != u32::MAX && let Some(node) = rec.nodes.get(rec.selected_node as usize)
    {
        let mut insp = column![
            row![
                text("Inspector").size(12).style(move |_| text::Style { color: Some(palette.text_primary) }),
                Space::new().width(Length::Fill),
                button(ViewIcon(IconId::Close, 10.0, palette.text_muted))
                    .padding(3)
                    .style(move |_, st| FasciaStyle::tab_close_button(palette, st))
                    .on_press(on_action(ExamplesWorkspaceAction::CloseInspector(rid))),
            ]
            .align_y(Alignment::Center),
            text(node.xplr.Name().to_string()).size(13).style(move |_| text::Style {
                color: Some(palette.accent),
            }),
            text(node.xplr.Path().to_string()).size(11).style(move |_| text::Style {
                color: Some(palette.text_muted),
            }),
        ]
        .spacing(6);

        if let Some(ref prev) = node.preview {
            insp = insp.push(
                scrollable(
                    text(prev.clone())
                        .size(11)
                        .font(default_code_font(crate::fascia::FasciaTheme::default()))
                        .style(move |_| text::Style { color: Some(palette.text_secondary) }),
                )
                .height(Length::Fill),
            );
        }
        content_row = content_row.push(
            container(insp)
                .width(Length::Fixed(300.0))
                .height(Length::Fill)
                .padding(12)
                .style(move |_| FasciaStyle::card_container(palette)),
        );
    }

    let status_text = match &rec.status {
        ExampleRunStatus::Running => format!("Run {} · Running", rec.run_id),
        ExampleRunStatus::Passed => format!("Run {} · Passed", rec.run_id),
        ExampleRunStatus::Failed(_) => format!("Run {} · Failed", rec.run_id),
    };
    let mut footer = row![
        text(status_text).size(11).style(move |_| text::Style { color: Some(palette.text_secondary) }),
        Space::new().width(Length::Fill),
        button(text("View run details").size(11).style(move |_| text::Style { color: Some(palette.accent) }))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::ViewRunDetails(rec.job_id))),
    ]
    .align_y(Alignment::Center);

    if let Some(latest) = state.LatestRunFor(catalog_idx)
        && latest.run_id != rid
    {
        footer = footer.push(button(text("Latest run").size(11))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectRun(latest.run_id))));
    }
    if matches!(rec.status, ExampleRunStatus::Failed(_))
        && let Some(passed) = state.run_order.iter().rev().filter_map(|id| state.runs.get(id))
            .find(|run| run.catalog_index == catalog_idx && matches!(run.status, ExampleRunStatus::Passed))
    {
        footer = footer.push(button(text("Last successful run").size(11))
            .padding([2, 8])
            .style(move |_, st| FasciaStyle::toolbar_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::SelectRun(passed.run_id))));
    }

    let     mut detail = column![header, Space::new().height(10), tabs_row];
    if let Some(error) = &rec._RecordingError {
        detail = detail.push(text(error.as_str()).size(12).style(move |_| text::Style { color: Some(palette.status_error()) }));
    }
    return container(
        detail.push(Space::new().height(8)).push(content_row).push(Space::new().height(8)).push(footer)
        .padding(16)
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .into();
}

// Build the recording samples view
fn  view_recording_samples<'a, Message: 'static + Clone>(
    rid: u64,
    rec: &'a ExampleRunRecord,
    wf: &'a WaveformState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Option<Element<'a, Message>>
{
    let     (_, recording) = rec._Recording.as_ref()?;
    if recording.Vectors().is_empty() { return None; }
    let     mut chips: Vec<Element<'a, Message>> = vec![
        text("Vectors:").size(11).color(palette.text_secondary).into(),
    ];
    crate::silo::Arr::from(recording.Vectors()).Traverse(|(label, cycle)| {
        let     action = match wf.ActiveMarker() {
            CursorMarker::MarkerA => WaveformAction::SetCursorA(*cycle),
            CursorMarker::MarkerB => WaveformAction::SetCursorB(*cycle),
        };
        let     active = *cycle == wf.CursorTime();
        chips.push(button(text(label.clone()).size(11))
            .padding([3, 7])
            .style(move |_, state| {
                let     mut style = FasciaStyle::toolbar_button(palette, state);
                if active { style.border = iced::Border { color: palette.accent, width: 1.5, radius: 5.0.into() }; }
                style
            })
            .on_press(on_action(ExamplesWorkspaceAction::Waveform(rid, action)))
            .into());
    });
    return Some(scrollable(iced::widget::Row::with_children(chips).spacing(5).align_y(Alignment::Center))
        .direction(scrollable::Direction::Horizontal(Default::default()))
        .into());
}

/// Canvas program drawing and handling the examples-workspace splitter.
struct SplitHandle
{
    _Palette: ThemePalette,
}

impl iced::widget::canvas::Program<f32> for SplitHandle
{
    type State = Option<f32>;

    // Apply an input event to the canvas state
    fn update(
        &self,
        dragY: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<f32>>
    {
        use iced::mouse;
        use iced::widget::canvas;
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if cursor.is_over(bounds) => {
                *dragY = cursor.position().map(|p| p.y);
                return Some(canvas::Action::capture());
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(iced::window::Event::Unfocused) => {
                *dragY = None;
                return None;
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if dragY.is_some() => {
                let pos = cursor.position()?;
                let prev = (*dragY)?;
                *dragY = Some(pos.y);
                let dy = pos.y - prev;
                if dy.abs() > 0.5 {
                    return Some(canvas::Action::publish(dy / 600.0).and_capture());
                }
                return None;
            }
            _ => return None,
        }
    }

    // Show a vertical resize cursor while dragging or hovering over the splitter
    fn mouse_interaction(&self, dragY: &Self::State, bounds: iced::Rectangle, cursor: iced::mouse::Cursor)
        -> iced::mouse::Interaction
    {
        if dragY.is_some() || cursor.is_over(bounds) {
            return iced::mouse::Interaction::ResizingVertically;
        }
        return iced::mouse::Interaction::default();
    }

    // Draw the current canvas contents
    fn draw(
        &self,
        dragY: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry>
    {
        let     mut frame = iced::widget::canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(iced::Point::ORIGIN, bounds.size(), self._Palette.border_subtle);
        let     gripColor = if dragY.is_some() || cursor.is_over(bounds) {
            self._Palette.accent
        } else {
            self._Palette.text_muted
        };
        let     gripW = 48.0_f32.min(bounds.width);
        let     gripX = (bounds.width - gripW) * 0.5;
        frame.fill_rectangle(iced::Point::new(gripX, 2.0), iced::Size::new(gripW, 2.0), gripColor);
        return vec![frame.into_geometry()];
    }
}

// Build the circuit and timing view
fn  view_circuit_and_timing<'a, Message: 'static + Clone>(
    rid: u64,
    rec: &'a ExampleRunRecord,
    schematic: &'a RunSchematic,
    waveform: &'a WaveformState,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let     circuitPortion = (rec._SplitRatio * 100.0).round().clamp(20.0, 80.0) as u16;
    let     timingPortion = 100 - circuitPortion;
    let     circuit = ViewRunSchematic(schematic, palette, move |a| on_action(ExamplesWorkspaceAction::Schematic(rid, a)));
    let     splitter: Element<'a, Message> = Element::from(
        iced::widget::canvas(SplitHandle { _Palette: palette })
            .width(Length::Fill)
            .height(Length::Fixed(6.0)),
    ).map(move |delta| on_action(ExamplesWorkspaceAction::AdjustSplit(rid, delta)));
    let     dock = crate::fascia::waveform::ViewProbeDock(waveform, palette,
        move |a| on_action(ExamplesWorkspaceAction::Waveform(rid, a)));
    let     mut col = column![
        container(circuit).height(Length::FillPortion(circuitPortion)),
        splitter,
    ];
    if let Some(samples) = view_recording_samples(rid, rec, waveform, palette, on_action)
    {
        col = col.push(container(samples).padding([2, 8]));
    }
    return col.push(container(dock).height(Length::FillPortion(timingPortion)))
        .height(Length::Fill).into();
}

// Mode tab
fn mode_tab<'a, Message: 'static + Clone>(
    label: &'static str,
    mode: DetailViewMode,
    active: DetailViewMode,
    run_id: u64,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let is_active = mode == active;
    let underline = container(Space::new().width(Length::Fill).height(Length::Fixed(2.0)))
        .style(move |_| container::Style {
            background: is_active.then_some(Background::Color(palette.accent)),
            ..Default::default()
        });
    return button(
        column![
            text(label).size(12).style(move |_| text::Style {
                color: Some(if is_active { palette.text_primary } else { palette.text_secondary }),
            }),
            underline,
        ]
        .spacing(2),
    )
    .padding([4, 10])
    .style(move |_, st| FasciaStyle::tree_row_button(palette, is_active, st))
    .on_press(on_action(ExamplesWorkspaceAction::SwitchView(run_id, mode)))
    .into();
}

// Build the operation review view
fn ViewOperationReview<Message: 'static>(result: &ExampleOperationReview) -> Element<'_, Message>
{
    let     review = result.Review();
    let     completion = match review.Completion() {
        StandardOpCompletion::BackendSynchronization => "Writes available after backend synchronization",
    };
    let     ranges = review.Bindings();
    let     mut rows = vec![text("Buffer access and byte ranges").size(14).into()];
    ranges.Traverse(|range| {
        let     end = range.byte_offset + range.byte_len;
        rows.push(text(format!("{}  ·  {:?}  ·  {} × {:?}  ·  bytes {}..{}",
            range.name, range.access, range.element_count, range.element, range.byte_offset, end)).size(13).into());
    });
    return scrollable(column![
        text(review.label).size(18),
        text(format!("{} · {} active elements in {} invocation slots", review.backend.Str(),
            review.ActiveItems(), review.Invocations())).size(13),
        column(rows).spacing(6),
        text(completion).size(13),
        text(result.Summary()).size(13),
    ].spacing(14).padding(16)).width(Length::Fill).height(Length::Fill).into();
}

// Build the result tree view
fn view_result_tree<'a, Message: 'static + Clone>(
    rec: &'a ExampleRunRecord,
    palette: ThemePalette,
    on_action: impl Fn(ExamplesWorkspaceAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    if rec.nodes.is_empty() {
        return container(text("No result nodes.").size(12)).padding(16).into();
    }
    let mut rows_col = column![].spacing(2).width(Length::Fill);
    let mut stack: Vec<(u32, u32)> = vec![(0, 0)];
    while let Some((nid, depth)) = stack.pop() {
        let Some(node) = rec.nodes.get(nid as usize) else { continue; };
        let is_selected = rec.selected_node == nid;
        let is_branch = node.xplr.Branch().is_some();
        let disclosure: Element<'a, Message> = if is_branch {
            button(ViewIcon(
                if node.expanded { IconId::ChevronDown } else { IconId::ChevronRight },
                11.0,
                palette.text_secondary,
            ))
            .padding(2)
            .style(move |_, st| FasciaStyle::tab_close_button(palette, st))
            .on_press(on_action(ExamplesWorkspaceAction::ToggleNode(rec.run_id, nid)))
            .into()
        } else {
            Space::new().width(Length::Fixed(15.0)).into()
        };
        let label_btn = button(
            text(node.xplr.Name().to_string()).size(12).style(move |_| text::Style {
                color: Some(if is_selected { palette.text_primary } else { palette.text_secondary }),
            }),
        )
        .width(Length::Fill)
        .padding([3, 6])
        .style(move |_, st| FasciaStyle::tree_row_button(palette, is_selected, st))
        .on_press(on_action(ExamplesWorkspaceAction::SelectNode(rec.run_id, nid)));

        rows_col = rows_col.push(
            container(row![disclosure, label_btn].spacing(4).align_y(Alignment::Center))
                .padding(iced::Padding::default().left((depth.min(16) as f32) * 14.0)),
        );

        if node.expanded {
            if let Some(Ok(ref children)) = node.children {
                for &cid in children.iter().rev() {
                    stack.push((cid, depth + 1));
                }
            } else if let Some(Err(ref err)) = node.children {
                rows_col = rows_col.push(
                    container(text(format!("Error: {}", err)).size(11).style(move |_| text::Style {
                        color: Some(palette.status_error()),
                    }))
                    .padding(iced::Padding::default().left(((depth + 1).min(16) as f32) * 14.0)),
                );
            }
        }
    }
    return scrollable(container(rows_col).padding(10).width(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
}

//-------------------------------------------------------------------------------------------------
