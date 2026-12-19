// activity_bar.rs -----------------------------------------------------------------------------
// src/fascia/activity_bar.rs
use crate::fascia::icons::{IconId, ViewIcon};
use crate::fascia::theme::{FasciaStyle, ThemePalette};
use iced::widget::{Space, button, column, container, row};
use iced::{Alignment, Background, Element, Length};

// Workbench activity selection controls and sidebar navigation actions.

/// Side panel tabs in the activity bar.
#[derive( Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityTab {
    Explorer,
    Examples,
    Search,
    Settings,
}
impl ActivityTab
{
    pub fn icon_id(&self) -> IconId
    {
        match self {
            Self::Explorer => IconId::Files,
            Self::Examples => IconId::ExampleBolt,
            Self::Search => IconId::Search,
            Self::Settings => IconId::Sliders,
        }
    }
    pub fn  icon( &self) -> &'static str {
        match self {
            Self::Explorer => "📁",
            Self::Examples => "⚡",
            Self::Search => "🔍",
            Self::Settings => "⚙",
        }
    }
    pub fn  tooltip( &self) -> &'static str {
        match self {
            Self::Explorer => "Explorer (Ctrl+Shift+E)",
            Self::Examples => "Examples (Ctrl+Shift+X)",
            Self::Search => "Search (Ctrl+Shift+F)",
            Self::Settings => "Settings (Ctrl+,)",
        }
    }
}

// Tab button
fn  tab_button< 'a, Message: 'static + Clone>(
    tab: ActivityTab, is_active: bool, action: Message, palette: ThemePalette,
) -> button::Button< 'a, Message> {
    let icon_color = if is_active { palette.accent } else { palette.text_muted };
    let indicator_color = if is_active {
        Some(Background::Color(palette.accent))
    } else {
        None
    };
    let indicator = container(Space::new().width(Length::Fixed(3.0)).height(Length::Fixed(22.0)))
        .style(move |_| container::Style {
            background: indicator_color,
            border:     iced::Border { radius: 2.0.into(), ..Default::default() },
            ..Default::default()
        });
    button(
        row![
            indicator,
            container(ViewIcon(tab.icon_id(), 18.0, icon_color))
                .width(Length::Fill)
                .height(Length::Fixed(42.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        ]
        .align_y(Alignment::Center),
    )
    .width(Length::Fixed(44.0))
    .height(Length::Fixed(42.0))
    .padding(0)
    .style(move |_, status| FasciaStyle::activity_bar_button(palette, is_active, status))
    .on_press(action)
}
/// Constructs the vertical Activity Bar widget.
pub fn  view_activity_bar< 'a, Message: 'static + Clone>(
    active_tab: Option< ActivityTab>, palette: ThemePalette,
    on_select_tab: impl Fn( ActivityTab) -> Message + Copy + 'static,
) -> Element< 'a, Message> {
    let     top_tabs = column![
        tab_button(
            ActivityTab::Explorer,
            active_tab == Some( ActivityTab::Explorer),
            on_select_tab( ActivityTab::Explorer),
            palette,
        ),
        tab_button(
            ActivityTab::Examples,
            active_tab == Some( ActivityTab::Examples),
            on_select_tab( ActivityTab::Examples),
            palette,
        ),
        tab_button(
            ActivityTab::Search,
            active_tab == Some( ActivityTab::Search),
            on_select_tab( ActivityTab::Search),
            palette,
        ),
    ]
    .spacing( 2);
    let     bottom_tabs = column![tab_button(
        ActivityTab::Settings,
        active_tab == Some( ActivityTab::Settings),
        on_select_tab( ActivityTab::Settings),
        palette,
    )];
    let     bar = column![top_tabs, Space::new().height( Length::Fill), bottom_tabs]
        .width( Length::Fixed( 44.0))
        .height( Length::Fill)
        .align_x( Alignment::Center);
    container( bar)
        .width( Length::Fixed( 44.0))
        .height( Length::Fill)
        .style( move |_| FasciaStyle::activity_bar_container( palette))
        .into()
}

//-------------------------------------------------------------------------------------------------
