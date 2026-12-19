// bottom_tray.rs ----------------------------------------------------------------------------------
//! Collapsible bottom tray housing Output (diagnostics log & job status) and the Python Console.

use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Element, Length};

// Workbench bottom-panel selection, resizing, and output/console presentation.

//-------------------------------------------------------------------------------------------------

/// Active tab in the workbench bottom tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab
{
    Output,
    PythonConsole,
}

impl BottomTab
{
    pub fn Title(&self) -> &'static str
    {
        match self {
            Self::Output => "📋 Output",
            Self::PythonConsole => "🐍 Python Console",
        }
    }
}

//-------------------------------------------------------------------------------------------------

/// Actions emitted by the bottom tray controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BottomTrayAction
{
    SelectTab(BottomTab),
    Clear,
    Close,
}

//-------------------------------------------------------------------------------------------------

/// Renders the bottom tray containing Output and Python Console tabs.
pub fn view_bottom_tray<'a, Message: 'static + Clone>(
    active_tab: BottomTab,
    output_element: Element<'a, Message>,
    console_element: Option<Element<'a, Message>>,
    error_count: u32,
    warning_count: u32,
    palette: ThemePalette,
    on_action: impl Fn(BottomTrayAction) -> Message + Copy + 'static,
) -> Element<'a, Message>
{
    let output_is_active = active_tab == BottomTab::Output;
    let console_is_active = active_tab == BottomTab::PythonConsole;

    let mut output_label = "Output".to_string();
    if error_count > 0 || warning_count > 0 {
        output_label = format!("Output ({}E, {}W)", error_count, warning_count);
    }

    let output_underline = container(Space::new().width(Length::Fixed(42.0)).height(Length::Fixed(2.0)))
        .style(move |_| container::Style {
            background: output_is_active.then_some(iced::Background::Color(palette.accent)),
            ..Default::default()
        });
    let output_btn = button(
        column![
            row![
                ViewIcon(IconId::OutputLog, 12.0, if output_is_active { palette.accent } else { palette.text_muted }),
                Space::new().width(5),
                text(output_label)
                    .size(11)
                    .style(move |_| text::Style {
                        color: Some(if output_is_active {
                            palette.text_primary
                        } else if error_count > 0 {
                            palette.status_error()
                        } else {
                            palette.text_secondary
                        }),
                    }),
            ]
            .align_y(Alignment::Center)
            .padding([3, 8]),
            output_underline,
        ]
        .align_x(Alignment::Center),
    )
    .padding(0)
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(on_action(BottomTrayAction::SelectTab(BottomTab::Output)));

    let console_underline = container(Space::new().width(Length::Fixed(86.0)).height(Length::Fixed(2.0)))
        .style(move |_| container::Style {
            background: console_is_active.then_some(iced::Background::Color(palette.accent)),
            ..Default::default()
        });
    let console_btn = button(
        column![
            row![
                ViewIcon(IconId::Terminal, 12.0, if console_is_active { palette.accent } else { palette.text_muted }),
                Space::new().width(5),
                text("Python Console")
                    .size(11)
                    .style(move |_| text::Style {
                        color: Some(if console_is_active {
                            palette.text_primary
                        } else {
                            palette.text_secondary
                        }),
                    }),
            ]
            .align_y(Alignment::Center)
            .padding([3, 8]),
            console_underline,
        ]
        .align_x(Alignment::Center),
    )
    .padding(0)
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(on_action(BottomTrayAction::SelectTab(BottomTab::PythonConsole)));

    let clear_btn = button(
        row![
            ViewIcon(IconId::Trash, 11.0, palette.text_muted),
            Space::new().width(4),
            text("Clear")
                .size(11)
                .style(move |_| text::Style { color: Some(palette.text_muted) }),
        ]
        .align_y(Alignment::Center),
    )
    .padding([2, 6])
    .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
    .on_press(on_action(BottomTrayAction::Clear));

    let close_btn = button(ViewIcon(IconId::Close, 11.0, palette.text_muted))
        .padding([3, 6])
        .style(move |_, status| FasciaStyle::toolbar_button(palette, status))
        .on_press(on_action(BottomTrayAction::Close));

    let header = row![
        output_btn,
        console_btn,
        Space::new().width(Length::Fill),
        clear_btn,
        close_btn,
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .padding([2, 6]);

    let content_area: Element<'a, Message> = match active_tab {
        BottomTab::Output => output_element,
        BottomTab::PythonConsole => {
            if let Some(c) = console_element {
                c
            } else {
                container(text("Python console not available").size(12))
                    .padding(8)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        }
    };

    let tray = column![
        container(header)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(palette.menubar_bg)),
                border: iced::Border {
                    color: palette.border_subtle,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            }),
        container(content_area)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| FasciaStyle::content_container(palette)),
    ]
    .width(Length::Fill)
    .height(Length::Fill);

    return container(tray)
        .width(Length::Fill)
        .height(Length::Fill)
        .into();
}

//-------------------------------------------------------------------------------------------------
