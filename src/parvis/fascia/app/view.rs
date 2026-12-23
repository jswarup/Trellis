// app/view.rs -----------------------------------------------------------------------------------
//! Top-level `AppState::view` workbench layout and pane/welcome/editor view builders.

use super::*;
pub use crate::fascia::document::TabDocument;
use crate::fascia::examples_workspace::ViewExamplesWorkspace;
use crate::fascia::explorer::is_text_file;
use crate::fascia::geometry_view::ViewGeometry;
use crate::fascia::menubar::ViewMenubarWithContext;
use crate::fascia::popups::ViewPopupEntries;
use crate::fascia::theme::default_code_font;
use crate::fascia::{
    ActiveToolContext, ActivityTab, CommandId, FasciaStyle, FasciaTheme, TabKind, ThemePalette, ViewPlot2d, view_activity_bar, view_cask2d_tab, view_contextual_toolbar,
    view_python_console, view_shell_with_layout, view_status_bar, view_tab_bar, view_top_bar,
    view_waveform,
};
use iced::widget::{
    Space, button, column, container, row, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Element, Length};

impl AppState
{
    pub fn view(&self) -> Element<'_, AppMessage>
    {
        let palette = self.palette();
        // 1. Top Bar (Menubar + Quick Open + Pane Toggles)
        let menubar = ViewMenubarWithContext(palette,
                                   Some(&self.CommandContext()),
                                   AppMessage::Menu);
        let top_bar = view_top_bar(
            menubar,
            palette,
            self.show_sidebar,
            self.show_bottom_tray,
            self.show_properties,
            AppMessage::Command,
        );
        // 3. Activity Bar (Leftmost vertical strip)
        let activity_bar = view_activity_bar(self.active_activity_tab,
                                             palette,
                                             AppMessage::SelectActivityTab);
        // 4. Sidebar (Collapsible)
        let sidebar = if self.show_sidebar {
            match self.active_activity_tab {
                Some(ActivityTab::Explorer) => {
                    if self.explorer.has_visible_roots() {
                        Some(crate::fascia::explorer::view_explorer_tab(
                            &self.explorer,
                            crate::fascia::ExplorerTab::Filesystem,
                            palette,
                            AppMessage::Explorer,
                        ))
                    } else {
                        None
                    }
                }
                Some(ActivityTab::Examples) => Some(crate::fascia::explorer::view_explorer_tab(
                    &self.explorer,
                    crate::fascia::ExplorerTab::Examples,
                    palette,
                    AppMessage::Explorer,
                )),
                Some(ActivityTab::Search) => Some(view_search_sidebar(
                    &self.search_query,
                    &self.search_hits,
                    self.search_running,
                    palette,
                )),
                Some(ActivityTab::Settings) => Some(crate::fascia::explorer::view_explorer_tab(
                    &self.explorer,
                    crate::fascia::ExplorerTab::Settings,
                    palette,
                    AppMessage::Explorer,
                )),
                None => None,
            }
        } else {
            None
        };
        // 5. Content Area (VS Code-style Multi-Tabs)
        let tab_bar = view_tab_bar(self.tab_manager.tabs(),
                                   self.tab_manager.active_index(),
                                   palette,
                                   AppMessage::TabBar);
        let active_tab_content: Element<'_, AppMessage> =
            if let Some(active_tab) = self.tab_manager.active_tab() {
                match active_tab.kind {
                    TabKind::Welcome => view_welcome(palette),
                    TabKind::Settings => {
                        view_settings(
                            self.theme,
                            palette,
                            self.show_sidebar,
                            self.show_status_bar,
                            self.show_bottom_tray,
                            self.show_properties,
                            self.examples_ws.CircuitSplit(),
                        )
                    }
                    TabKind::FileEditor => {
                        if let Some(editor) = self._Documents.Editor(active_tab.id) {
                            view_editor(editor, self.theme, palette)
                        } else {
                            container(text("Opening buffer...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::VcdViewer => {
                        if let Some(waveform) = self._Documents.Waveform(active_tab.id) {
                            view_waveform(waveform, palette, AppMessage::Waveform)
                        } else {
                            container(text("Opening waveform...").size(14)).padding(20)
                                                                           .into()
                        }
                    }
                    TabKind::PtsViewer | TabKind::ObjViewer | TabKind::CaskViewer => {
                        if let Some(view) = self._Documents.Geometry(active_tab.id) {
                            let id = active_tab.id;
                            ViewGeometry(id.0, view, palette, move |action| {
                                AppMessage::Geometry(id, action)
                            })
                        } else {
                            container(text("Opening geometry...").size(14)).padding(20)
                                                                           .into()
                        }
                    }
                    TabKind::Cask2dViewer => {
                        if let Some(viewer) = self._Documents.Cask2d(active_tab.id) {
                            let id = active_tab.id;
                            view_cask2d_tab(id, viewer, palette, move |action| {
                                AppMessage::Cask2d(id, action)
                            })
                        } else {
                            container(text("Opening Cask 2D...").size(14)).padding(20)
                                                                          .into()
                        }
                    }
                    TabKind::SketchViewer => {
                        if let Some(viewer) = self._Documents.Sketch(active_tab.id) {
                            let id = active_tab.id;
                            crate::fascia::sketch_view::view_sketch_tab(id, viewer, palette, move |action| {
                                AppMessage::Sketch(id, action)
                            })
                        } else {
                            container(text("Opening sketch...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::FrescoViewer => {
                        if let Some(viewer) = self.Fresco(active_tab.id) {
                            let id = active_tab.id;
                            crate::fascia::math_view::ViewMathTab(viewer, move |action| {
                                AppMessage::Fresco(id, action)
                            }, palette)
                        } else {
                            container(text("Opening Math View...").size(14)).padding(20)
                                                                         .into()
                        }
                    }
                    TabKind::Plot2d => {
                        if let Some(plot) = self._Documents.Plot2d(active_tab.id) {
                            let id = active_tab.id;
                            ViewPlot2d(plot, palette, move |action| {
                                AppMessage::Plot2d(id, action)
                            })
                        } else {
                            container(text("Opening 2D Plot...").size(14)).padding(20)
                                                                       .into()
                        }
                    }
                    TabKind::ExamplesWorkspace => {
                        ViewExamplesWorkspace(&self.examples_ws, palette, AppMessage::ExamplesWorkspace)
                    }
                    TabKind::PythonConsole => {
                        if let Some(console) = self._Documents.Console(active_tab.id) {
                            let id = active_tab.id;
                            view_python_console(console, self.theme, palette, move |action| {
                                AppMessage::PythonConsole(id, action)
                            })
                        } else {
                            container(text("Opening Python console...").size(14)).padding(20)
                                                                                 .into()
                        }
                    }
                    TabKind::Output => {
                        crate::fascia::output::view_output_with_cancel(
                            &self.output,
                            palette,
                            AppMessage::OpenOutputLink,
                            Some(AppMessage::CancelJob),
                        )
                    }
                }
            } else {
                container(
                          column![
                    text("No Open Editors").size(18).style(move |_| {
                        text::Style { color: Some(palette.text_muted), }
                    }),
                    text("Select a file from the explorer or press New File (Ctrl+N)").size(13)
                                                                                      .style(
                        move |_| text::Style { color: Some(palette.text_secondary), }
                    ),
                ].spacing(8)
                          .align_x(Alignment::Center),
                ).width(Length::Fill)
                 .height(Length::Fill)
                 .align_x(Alignment::Center)
                 .align_y(Alignment::Center)
                 .into()
            };
        let content_column =
            column![tab_bar,
                    container(active_tab_content).width(Length::Fill)
                                                 .height(Length::Fill),].width(Length::Fill)
                                                                        .height(Length::Fill);
        // 6. Bottom Tray
        let bottom_tray = if self.show_bottom_tray {
            let output_widget = crate::fascia::output::view_output_with_cancel(
                &self.output,
                palette,
                AppMessage::OpenOutputLink,
                Some(AppMessage::CancelJob),
            );
            let console_widget = view_python_console(
                &self.console,
                self.theme,
                palette,
                AppMessage::TrayPythonConsole,
            );
            Some(crate::fascia::bottom_tray::view_bottom_tray(
                self.active_bottom_tab,
                output_widget,
                Some(console_widget),
                self.output.ErrorCount(),
                self.output.WarningCount(),
                palette,
                AppMessage::BottomTray,
            ))
        } else {
            None
        };

        // 7. Properties Panel
        let properties = if self.show_properties {
            Some(crate::fascia::properties::view_properties(
                &self.properties,
                palette,
                AppMessage::Properties,
            ))
        } else {
            None
        };

        // 8. Status Bar
        let status_bar = if self.show_status_bar {
            Some(view_status_bar(&self.status_info, self.theme, palette))
        } else {
            None
        };
        let ctx = self.CommandContext();
        let tool_ctx = match self.tab_manager.active_tab() {
            None => ActiveToolContext::None,
            Some(tab) => match tab.kind {
                TabKind::FileEditor => ActiveToolContext::Editor { can_save: ctx.can_save },
                TabKind::SketchViewer => ActiveToolContext::Sketch {
                    can_undo: ctx.can_undo,
                    can_redo: ctx.can_redo,
                    can_save: ctx.can_save,
                },
                TabKind::FrescoViewer => ActiveToolContext::Fresco,
                _ => ActiveToolContext::Other,
            },
        };
        let active_jobs = self.output.ActiveJobCount();
        let workspace_open = self.tab_manager.active_tab().is_some_and(|tab| tab.kind == TabKind::ExamplesWorkspace);
        let show_run = ctx.has_runnable_example && !workspace_open;
        let has_tools = !matches!(tool_ctx, ActiveToolContext::None | ActiveToolContext::Other);
        let contextual_toolbar = (has_tools || active_jobs > 0 || show_run).then(|| {
            view_contextual_toolbar(tool_ctx, active_jobs, show_run, palette, AppMessage::Command)
        });

        // Complete Shell Assembly
        let shell = view_shell_with_layout(
            top_bar,
            contextual_toolbar,
            activity_bar,
            sidebar,
            content_column.into(),
            bottom_tray,
            properties,
            status_bar,
            &self.layout,
            palette,
            AppMessage::Shell,
        );
        let with_popups = ViewPopupEntries(
            shell,
            &self.popups,
            self.WorkbenchPaletteEntries(&ctx),
            palette,
            AppMessage::Popup,
        );
        if self._ClosePrompt.is_some() {
            let prompt = container(column![
                text("Save this sketch before closing?").size(18).style(move |_| text::Style {
                    color: Some(palette.text_primary),
                }),
                text("Unsaved changes will be lost if you discard them.").size(13).style(move |_| text::Style {
                    color: Some(palette.text_secondary),
                }),
                row![
                    button("Save and close").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Save)),
                    button("Discard").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Discard)),
                    button("Cancel").padding([6, 12]).on_press(AppMessage::ResolveSketchClose(SketchCloseDecision::Cancel)),
                ].spacing(10),
            ].spacing(14).padding(22)).style(move |_| FasciaStyle::overlay_container(palette));
            return iced::widget::stack![with_popups, iced::widget::opaque(container(prompt).width(Length::Fill).height(Length::Fill).center_x(Length::Fill).center_y(Length::Fill))].into();
        }
        return with_popups;
    }
    pub fn theme(&self) -> iced::Theme
    {
        match self.theme {
            FasciaTheme::WindowsDark | FasciaTheme::LinuxDark | FasciaTheme::VsCodeDark => {
                iced::Theme::Dark
            }
            FasciaTheme::WindowsLight | FasciaTheme::LinuxLight => iced::Theme::Light,
        }
    }

    // Cancel closing
}

//-------------------------------------------------------------------------------------------------

// Build the welcome view
fn view_welcome<'a>(palette: ThemePalette) -> Element<'a, AppMessage>
{
    let header = row![
        crate::fascia::icons::ViewIcon(crate::fascia::icons::IconId::Welcome, 32.0, palette.accent),
        text("Trellis Workbench").size(28).style(move |_| text::Style { color: Some(palette.accent) }),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let subtitle = text("Open a CAD sketch, formula view, circuit simulation, or repository file.")
        .size(13)
        .style(move |_| text::Style { color: Some(palette.text_secondary) });

    let card = |icon_id, label: &'static str, detail: &'static str, command| {
        button(
            row![
                crate::fascia::icons::ViewIcon(icon_id, 18.0, palette.accent),
                column![
                    text(label).size(13).style(move |_| text::Style { color: Some(palette.text_primary) }),
                    text(detail).size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fixed(240.0))
        .padding([10, 14])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(AppMessage::Command(command))
    };

    let row1 = row![
        card(crate::fascia::icons::IconId::Sketch, "New Sketch", "2D parametric CAD & 3D solid", CommandId::FILE_NEW_SKETCH),
        card(crate::fascia::icons::IconId::MathFx, "New Math View", "Symbolic formulas, 2D & 3D plots", CommandId::FILE_NEW_MATH),
    ]
    .spacing(12);
    let row2 = row![
        card(crate::fascia::icons::IconId::ExampleBolt, "Browse Examples", "Run Rube, Karst, Labyrinth & Fleck", CommandId::VIEW_OPEN_EXAMPLES),
        card(crate::fascia::icons::IconId::Files, "Open Explorer", "Browse workspace files & settings", CommandId::VIEW_OPEN_EXPLORER),
    ]
    .spacing(12);

    let content = column![header, subtitle, row1, row2]
        .spacing(14)
        .padding(32)
        .align_x(Alignment::Center);
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
}

//-----------------------------------------------------------------------------------------------------------------------------

// Build the editor view
fn view_editor<'a>(content: &'a text_editor::Content, theme: FasciaTheme, palette: ThemePalette)
                   -> Element<'a, AppMessage>
{
    let font = default_code_font(theme);
    let editor = text_editor(content).font(font)
                                     .padding(12)
                                     .on_action(AppMessage::EditorAction);
    container(editor).width(Length::Fill)
                     .height(Length::Fill)
                     .style(move |_| FasciaStyle::content_container(palette))
                     .into()
}

// Run workspace search
pub(super) fn run_workspace_search(
    root: &std::path::Path,
    query: &str,
    token: &crate::heist::token::CancellationToken,
) -> Vec<crate::fascia::WorkspaceSearchHit>
{
    let mut hits = Vec::new();
    let needle = query.to_lowercase();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if token.IsCancelled() || hits.len() >= 100 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue; };
        for entry in entries.flatten() {
            if token.IsCancelled() || hits.len() >= 100 {
                break;
            }
            let path = entry.path();
            if path.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !name.starts_with('.') && name != "target" {
                    stack.push(path);
                }
            } else if is_text_file(&path)
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                for (idx, line) in text.lines().enumerate() {
                    if line.to_lowercase().contains(&needle) {
                        hits.push(crate::fascia::WorkspaceSearchHit {
                            path:    path.clone(),
                            line:    idx + 1,
                            preview: line.trim().chars().take(80).collect(),
                        });
                        if hits.len() >= 100 {
                            break;
                        }
                    }
                }
            }
        }
    }
    return hits;
}

// Build the search sidebar view
fn view_search_sidebar<'a>(
    query: &'a str,
    hits: &'a [crate::fascia::WorkspaceSearchHit],
    is_running: bool,
    palette: ThemePalette,
) -> Element<'a, AppMessage>
{
    let header = row![
        text("SEARCH").size(11).style(move |_| text::Style { color: Some(palette.text_muted) }),
        Space::new().width(Length::Fill),
        if is_running {
            text("Searching...").size(10).style(move |_| text::Style { color: Some(palette.accent) })
        } else {
            text(format!("{} hits", hits.len())).size(10).style(move |_| text::Style { color: Some(palette.text_muted) })
        },
    ]
    .align_y(Alignment::Center);

    let search_input = text_input("Search in files (Enter)...", query)
        .on_input(AppMessage::SearchQueryChanged)
        .on_submit(AppMessage::SearchSubmit)
        .padding([6, 10])
        .size(12);

    let mut results_col = column![].spacing(3).width(Length::Fill);
    if hits.is_empty() {
        let msg = if query.trim().is_empty() {
            "Type a query and press Enter to search via Heist."
        } else if is_running {
            "Scanning workspace..."
        } else {
            "No matches found."
        };
        results_col = results_col.push(
            text(msg).size(12).style(move |_| text::Style { color: Some(palette.text_muted) }),
        );
    } else {
        for hit in hits {
            let name = hit
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let path = hit.path.clone();
            let row_btn = button(
                column![
                    text(format!("{}:{}", name, hit.line)).size(11).style(move |_| text::Style {
                        color: Some(palette.accent),
                    }),
                    text(&hit.preview).size(11).style(move |_| text::Style {
                        color: Some(palette.text_secondary),
                    }),
                ]
                .spacing(1),
            )
            .width(Length::Fill)
            .padding([4, 6])
            .style(move |_, status| FasciaStyle::tree_row_button(palette, false, status))
            .on_press(AppMessage::OpenFile(path));
            results_col = results_col.push(row_btn);
        }
    }

    let layout = column![
        header,
        Space::new().height(Length::Fixed(8.0)),
        search_input,
        Space::new().height(Length::Fixed(10.0)),
        scrollable(results_col).width(Length::Fill).height(Length::Fill),
    ]
    .padding([10, 12])
    .width(Length::Fill)
    .height(Length::Fill);
    return container(layout)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| FasciaStyle::sidebar_container(palette))
        .into();
}

//-----------------------------------------------------------------------------------------------------------------------------

// Build the settings view
fn view_settings<'a>(current_theme: FasciaTheme, palette: ThemePalette, show_sidebar: bool,
                     show_status_bar: bool, show_bottom_tray: bool, show_properties: bool,
                     circuit_split: f32)
                     -> Element<'a, AppMessage>
{
    let header =
        text("Settings").size(28)
                        .style(move |_| text::Style { color: Some(palette.text_primary), });
    let theme_header =
        text("Appearance & Native Styling").size(16)
                                           .style(move |_| {
                                               text::Style { color: Some(palette.text_primary), }
                                           });
    let mut theme_buttons = column![].spacing(6);
    for &theme_choice in FasciaTheme::ALL {
        let is_selected = current_theme == theme_choice;
        let mark = if is_selected { "● " } else { "○ " };
        let btn = button(row![
            text(mark).size(14).style(move |_| {
                text::Style { color: if is_selected {
                                  Some(palette.accent)
                              } else {
                                  Some(palette.text_muted)
                              }, }
            }),
            Space::new().width(Length::Fixed(6.0)),
            text(theme_choice.display_name()).size(13).style(move |_| {
                text::Style { color: Some(palette.text_primary), }
            }),
        ].align_y(Alignment::Center)).padding([8, 14])
                                     .width(Length::Fixed(320.0))
                                     .style(move |_, status| {
                                         FasciaStyle::tree_row_button(palette, is_selected, status)
                                     })
                                     .on_press(AppMessage::SelectTheme(theme_choice));
        theme_buttons = theme_buttons.push(btn);
    }
    let layout_header =
        text("Layout Options").size(16)
                              .style(move |_| text::Style { color: Some(palette.text_primary), });
    let toggle_sidebar_btn = button(
        row![
            text(if show_sidebar {
                "✓ Sidebar Visible"
            } else {
                "✕ Sidebar Hidden"
            })
            .size(13),
        ]
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleSidebar);
    let toggle_statusbar_btn = button(
        row![
            text(if show_status_bar {
                "✓ Status Bar Visible"
            } else {
                "✕ Status Bar Hidden"
            })
            .size(13),
        ]
        .align_y(Alignment::Center),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleStatusBar);
    let toggle_bottom_btn = button(
        text(if show_bottom_tray { "✓ Bottom Tray Visible" } else { "✕ Bottom Tray Hidden" }).size(13),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleBottomTray);
    let toggle_props_btn = button(
        text(if show_properties { "✓ Properties Visible" } else { "✕ Properties Hidden" }).size(13),
    )
    .padding([8, 14])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(AppMessage::ToggleProperties);
    let split_label = text(format!("Default Circuit + Timing Split: {:.0}%", circuit_split * 100.0))
        .size(13)
        .style(move |_| text::Style { color: Some(palette.text_secondary) });
    let reset_btn = button(text("Reset Preferences to Defaults").size(13))
        .padding([8, 14])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(AppMessage::ResetSettings);
    let content =
        column![header,
                Space::new().height(Length::Fixed(20.0)),
                theme_header,
                Space::new().height(Length::Fixed(8.0)),
                theme_buttons,
                Space::new().height(Length::Fixed(24.0)),
                layout_header,
                Space::new().height(Length::Fixed(8.0)),
                row![toggle_sidebar_btn, toggle_statusbar_btn].spacing(10),
                Space::new().height(Length::Fixed(8.0)),
                row![toggle_bottom_btn, toggle_props_btn].spacing(10),
                Space::new().height(Length::Fixed(12.0)),
                split_label,
                Space::new().height(Length::Fixed(14.0)),
                reset_btn,].padding([32, 48])
                              .max_width(600.0);
    scrollable(container(content).width(Length::Fill)
                                 .align_x(Alignment::Center)).into()
}

//-----------------------------------------------------------------------------------------------------------------------------

