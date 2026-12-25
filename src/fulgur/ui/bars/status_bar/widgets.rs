use super::state::{StatusBar, StatusBarEvent};
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::icons::CustomIcon;
use gpui_kit::base::ObservedElement;
use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::{
    AccessibleAction, Animation, AnimationExt, Context, Div, Hsla, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Role, SharedString, Stateful,
    StatefulInteractiveElement, Styled, TestSupportExt, accesskit::Toggled, div,
};
use std::f32::consts::PI;
use std::time::Duration;

/// Create a status bar item
///
/// ### Arguments
/// - `content`: The content of the status bar item
/// - `border_color`: The color of the border
///
/// ### Returns
/// - `Div`: A status bar item
pub fn status_bar_item_factory(content: impl IntoElement, border_color: Hsla) -> Div {
    div()
        .text_xs()
        .px_2()
        .py_1()
        .border_color(border_color)
        .child(content)
}

/// Emit a status bar event when an element is pressed, by mouse or by assistive technology
///
/// ### Arguments
/// - `element`: The element to make pressable
/// - `event`: The event emitted on each press
/// - `cx`: The status bar context
///
/// ### Returns
/// - `E`: The element, reacting to both kinds of press
fn emit_on_press<E: StatefulInteractiveElement>(
    element: E,
    event: StatusBarEvent,
    cx: &Context<StatusBar>,
) -> E {
    let status_bar = cx.weak_entity();
    element
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _event: &MouseDownEvent, _window, cx| cx.emit(event)),
        )
        .on_a11y_action(AccessibleAction::Click, move |_, _window, cx| {
            if let Err(error) = status_bar.update(cx, |_, cx| cx.emit(event)) {
                log::debug!("Status bar released before accessibility press: {error}");
            }
        })
}

/// Create a status bar button
///
/// ### Arguments
/// - `id`: The element ID, also the accessibility identifier of the button
/// - `content`: The content of the status bar button
/// - `event`: The event emitted when the button is pressed
/// - `cx`: The status bar context
///
/// ### Returns
/// - `ObservedElement<Stateful<Div>>`: A status bar button, addressable by `id` in UI tests
pub fn status_bar_button_factory(
    id: &'static str,
    content: impl IntoElement,
    event: StatusBarEvent,
    cx: &Context<StatusBar>,
) -> ObservedElement<Stateful<Div>> {
    let accent_color = cx.theme().muted;
    let button = status_bar_item_factory(content, cx.theme().border)
        .id(id)
        .role(Role::Button)
        .test_support()
        .hover(|this| this.bg(accent_color))
        .cursor_pointer();
    emit_on_press(button, event, cx)
}

/// Create a status bar item, right hand side
///
/// ### Arguments
/// - `content`: The content of the status bar right item
/// - `border_color`: The color of the border
///
/// ### Returns
/// - `impl IntoElement`: A status bar right item
pub fn status_bar_right_item_factory(
    content: impl IntoElement,
    border_color: Hsla,
) -> impl IntoElement {
    status_bar_item_factory(content, border_color) //.border_l_1()
}

/// Create a status bar toggle button
///
/// ### Arguments
/// - `id`: The element ID, also the accessibility identifier of the button
/// - `content`: The content of the status bar toggle button
/// - `checked`: Whether the toggle is checked
/// - `event`: The event emitted when the button is pressed
/// - `cx`: The status bar context
///
/// ### Returns
/// - `ObservedElement<Stateful<Div>>`: A status bar toggle button, addressable by `id` in UI tests
pub fn status_bar_toggle_button_factory(
    id: &'static str,
    content: impl IntoElement,
    checked: bool,
    event: StatusBarEvent,
    cx: &Context<StatusBar>,
) -> ObservedElement<Stateful<Div>> {
    let mut button =
        status_bar_button_factory(id, content, event, cx).aria_toggled(Toggled::from(checked));
    if checked {
        button = button.bg(cx.theme().muted);
    }
    button
}

/// Parameters for the sync button styling
pub struct SyncButtonStyle {
    pub connected_icon: Icon,
    pub disconnected_icon: Icon,
    pub border_color: Hsla,
    pub connected_color: Hsla,
    pub connected_foreground_color: Hsla,
    pub connected_hover_color: Hsla,
    pub disconnected_color: Hsla,
    pub disconnected_foreground_color: Hsla,
    pub disconnected_hover_color: Hsla,
    pub connecting_color: Hsla,
    pub connecting_foreground_color: Hsla,
}

/// The visual state of the sync button
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncButtonState {
    Connected,
    Connecting,
    Disconnected,
}

impl SyncButtonState {
    /// The name a screen reader announces for the sync button in this state
    ///
    /// ### Returns
    /// - `SharedString`: The accessible name of the sync button, in the active language
    pub fn accessibility_label(self) -> SharedString {
        match self {
            Self::Connected => ts!("status_bar.sync.connected"),
            Self::Connecting => ts!("status_bar.sync.connecting"),
            Self::Disconnected => ts!("status_bar.sync.disconnected"),
        }
    }
}

/// Create the status bar sync button, which opens the share sheet when pressed
///
/// ### Arguments
/// - `style`: The styling parameters for the sync button
/// - `state`: The current sync button state
/// - `show_spinner`: Whether to show the spinning animation (only after delay)
/// - `cx`: The status bar context
///
/// ### Returns
/// - `Stateful<Div>`: A status bar sync button
pub fn status_bar_sync_button(
    style: SyncButtonStyle,
    state: SyncButtonState,
    show_spinner: bool,
    cx: &Context<StatusBar>,
) -> Stateful<Div> {
    let mut button = div()
        .id("sync-status-button")
        .role(Role::Button)
        .aria_label(state.accessibility_label())
        .text_sm()
        .flex()
        .items_center()
        .justify_center()
        .px_4()
        .py_1()
        .border_color(style.border_color);
    match state {
        SyncButtonState::Connected => {
            button = button
                .child(style.connected_icon)
                .bg(style.connected_color)
                .text_color(style.connected_foreground_color)
                .hover(|this| this.bg(style.connected_hover_color))
                .cursor_pointer();
        }
        SyncButtonState::Connecting => {
            if show_spinner {
                let spinning_icon = Icon::new(CustomIcon::Zap).with_animation(
                    "sync-spinner",
                    Animation::new(Duration::from_secs(1)).repeat(),
                    |icon, delta| icon.rotate(gpui_kit::radians(delta * 2.0 * PI)),
                );
                button = button
                    .child(spinning_icon)
                    .bg(style.connecting_color)
                    .text_color(style.connecting_foreground_color);
            } else {
                button = button
                    .child(style.connected_icon)
                    .bg(style.connecting_color)
                    .text_color(style.connecting_foreground_color);
            }
        }
        SyncButtonState::Disconnected => {
            button = button
                .child(style.disconnected_icon)
                .bg(style.disconnected_color)
                .text_color(style.disconnected_foreground_color)
                .hover(|this| this.bg(style.disconnected_hover_color))
                .cursor_pointer();
        }
    }
    emit_on_press(button, StatusBarEvent::OpenShareSheet, cx)
}

#[cfg(test)]
mod tests {
    use super::SyncButtonState;

    #[test]
    fn every_sync_state_has_a_distinct_accessible_name() {
        let labels = [
            SyncButtonState::Connected.accessibility_label(),
            SyncButtonState::Connecting.accessibility_label(),
            SyncButtonState::Disconnected.accessibility_label(),
        ];
        assert!(labels.iter().all(|label| !label.is_empty()));
        assert_ne!(labels[0], labels[1]);
        assert_ne!(labels[1], labels[2]);
        assert_ne!(labels[0], labels[2]);
    }
}
