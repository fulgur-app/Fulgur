mod actions;
mod rendering;
mod state;

#[cfg(all(test, feature = "gpui-test-support"))]
mod interaction_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

pub(crate) use state::{TabBar, TabBarEvent};

use gpui_kit::component::button::Button;
use gpui_kit::{Action, Hsla, SharedString, Styled};

use crate::fulgur::ui::{
    components_utils::{TAB_BAR_BUTTON_SIZE, button_factory},
    icons::CustomIcon,
    tabs::{color_tag::ColorTag, editor_tab::FoldCommand, tab::TabId},
};

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CloseTabAction(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CloseTabsToLeft(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CloseTabsToRight(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CloseAllOtherTabs(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct ShowInFileManager(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct CopyPath(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct DuplicateTab(pub TabId);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct SetTabColor(pub TabId, pub Option<ColorTag>);

#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct RenameTab(pub TabId);

/// Apply a folding command to the editor of a tab
#[derive(Action, Clone, PartialEq)]
#[action(namespace = fulgur, no_json)]
pub struct FoldTab(pub TabId, pub FoldCommand);

gpui_kit::actions!(fulgur, [CloseAllTabsAction, SendTabToWindowNoOp]);

/// Create a tab bar button
///
/// ### Arguments
/// - `id`: The ID of the button
/// - `tooltip`: The tooltip of the button
/// - `icon`: The icon of the button
/// - `border_color`: The color of the border
///
/// ### Returns
/// - `Button`: A tab bar button
pub fn tab_bar_button_factory(
    id: &'static str,
    tooltip: impl Into<SharedString>,
    icon: CustomIcon,
    border_color: Hsla,
) -> Button {
    button_factory(id, tooltip, icon, border_color)
        .border_b_1()
        .h(TAB_BAR_BUTTON_SIZE)
        .w(TAB_BAR_BUTTON_SIZE)
}

/// Opens the theme repository in the default browser
///
/// This is a standalone helper function for the `GetTheme` action.
pub fn open_theme_repository() {
    if let Err(e) = open::that("https://github.com/longbridge/gpui-kit/tree/main/themes") {
        log::error!("Failed to open browser: {e}");
    }
}
