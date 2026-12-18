mod actions;
mod decorations;
mod field;
mod matching;
mod rendering;
mod replace;
mod scratch;
mod state;
mod window_ops;

#[cfg(all(test, feature = "gpui-test-support"))]
mod interaction_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod per_tab_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

pub use state::SearchBarSnapshot;
pub(crate) use state::{SearchBar, SearchBarEvent, TabSearchBar};

use crate::fulgur::ui::{
    components_utils::{SEARCH_BAR_BUTTON_SIZE, button_factory},
    icons::CustomIcon,
};
use gpui_kit::component::button::Button;
use gpui_kit::{Hsla, SharedString, Styled};

#[derive(Debug, Clone)]
pub struct SearchMatch {
    pub start: usize,
    pub end: usize,
}

/// Create a search bar button
///
/// ### Arguments
/// - `id`: The ID of the button
/// - `tooltip`: The tooltip of the button
/// - `icon`: The icon of the button
/// - `border_color`: The color of the border
///
/// ### Returns
/// - `Button`: A search bar button
pub fn search_bar_button_factory(
    id: &'static str,
    tooltip: impl Into<SharedString>,
    icon: CustomIcon,
    border_color: Hsla,
) -> Button {
    button_factory(id, tooltip, icon, border_color)
        .h(SEARCH_BAR_BUTTON_SIZE)
        .w(SEARCH_BAR_BUTTON_SIZE)
}

/// Create a search bar toggle button
///
/// ### Arguments
/// - `id`: The ID of the button
/// - `tooltip`: The tooltip of the button
/// - `icon`: The icon of the button
/// - `border_color`: The color of the border
/// - `background_color`: The background color when inactive
/// - `accent_color`: The background color when active
/// - `checked`: Whether the toggle is checked
///
/// ### Returns
/// - `Button`: A search bar toggle button
pub fn search_bar_toggle_button_factory(
    id: &'static str,
    tooltip: impl Into<SharedString>,
    icon: CustomIcon,
    border_color: Hsla,
    background_color: Hsla,
    accent_color: Hsla,
    checked: bool,
) -> Button {
    let mut button = search_bar_button_factory(id, tooltip, icon, border_color).toggled(checked);
    if checked {
        button = button.bg(accent_color);
    } else {
        button = button.bg(background_color);
    }
    button
}
