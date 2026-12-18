// The minimize, maximize and close buttons of the unified layout on Windows and Linux

use super::CustomTitleBar;
use crate::fulgur::{Fulgur, i18n::ts, ui::icons::CustomIcon};
use gpui_kit::component::{ActiveTheme, Sizable, TITLE_BAR_HEIGHT, h_flex};
use gpui_kit::{
    AnyElement, App, Context, Hsla, InteractiveElement, IntoElement, ParentElement, Role,
    SharedString, StatefulInteractiveElement, Styled, WeakEntity, Window, div,
};

/// Render the window control cluster sitting at the end of the unified row
///
/// ### Arguments
/// - `fulgur`: Weak handle to the window's guarded close lifecycle
/// - `window`: The window being rendered, queried for the controls it supports
/// - `cx`: The title bar context
///
/// ### Returns
/// - `AnyElement`: The rendered cluster, empty when the window manager supports nothing
pub(super) fn render_window_controls(
    fulgur: &WeakEntity<Fulgur>,
    window: &mut Window,
    cx: &mut Context<CustomTitleBar>,
) -> AnyElement {
    // A tiling compositor may honor neither minimize nor maximize; close is always ours.
    let supported = window.window_controls();
    let mut controls = h_flex()
        .id("unified-window-controls")
        .flex_shrink_0()
        .h_full()
        .items_center()
        .border_b_1()
        .border_color(cx.theme().border);
    if supported.minimize {
        controls = controls.child(render_control(Control::Minimize, fulgur, cx));
    }
    if supported.maximize {
        let control = if window.is_maximized() {
            Control::Restore
        } else {
            Control::Maximize
        };
        controls = controls.child(render_control(control, fulgur, cx));
    }
    controls
        .child(render_control(Control::Close, fulgur, cx))
        .into_any_element()
}

/// One of the window control buttons
#[derive(Clone, Copy)]
enum Control {
    Minimize,
    Maximize,
    Restore,
    Close,
}

impl Control {
    /// The stable element identifier of this button
    ///
    /// ### Returns
    /// - `&'static str`: The element id
    fn id(self) -> &'static str {
        match self {
            Self::Minimize => "window-minimize",
            Self::Maximize => "window-maximize",
            Self::Restore => "window-restore",
            Self::Close => "window-close",
        }
    }

    /// The name a screen reader announces for this button
    ///
    /// ### Returns
    /// - `SharedString`: The accessible name of the button, in the active language
    fn label(self) -> SharedString {
        match self {
            Self::Minimize => ts!("title_bar.minimize"),
            Self::Maximize => ts!("title_bar.maximize"),
            Self::Restore => ts!("title_bar.restore"),
            Self::Close => ts!("title_bar.close_window"),
        }
    }

    /// The icon drawn inside this button
    ///
    /// ### Returns
    /// - `CustomIcon`: The icon of the button
    fn icon(self) -> CustomIcon {
        match self {
            Self::Minimize => CustomIcon::WindowMinimize,
            Self::Maximize => CustomIcon::WindowMaximize,
            Self::Restore => CustomIcon::WindowRestore,
            Self::Close => CustomIcon::WindowClose,
        }
    }

    /// The area the platform window has to associate with this button
    ///
    /// ### Returns
    /// - `WindowControlArea`: The matching control area
    fn area(self) -> gpui_kit::WindowControlArea {
        match self {
            Self::Minimize => gpui_kit::WindowControlArea::Min,
            Self::Maximize | Self::Restore => gpui_kit::WindowControlArea::Max,
            Self::Close => gpui_kit::WindowControlArea::Close,
        }
    }

    /// The hover and pressed colors of this button
    ///
    /// ### Arguments
    /// - `cx`: The application context, read for the active theme
    ///
    /// ### Returns
    /// - `(Hsla, Hsla, Hsla)`: The hovered background, the pressed background and the text color
    fn colors(self, cx: &App) -> (Hsla, Hsla, Hsla) {
        if matches!(self, Self::Close) {
            (
                cx.theme().danger,
                cx.theme().danger_active,
                cx.theme().danger_foreground,
            )
        } else {
            (
                cx.theme().secondary_hover,
                cx.theme().secondary_active,
                cx.theme().secondary_foreground,
            )
        }
    }
}

/// Render a single window control button
///
/// ### Arguments
/// - `control`: The button to render
/// - `fulgur`: Weak handle to the window's guarded close lifecycle
/// - `cx`: The title bar context
///
/// ### Returns
/// - `AnyElement`: The rendered button
fn render_control(
    control: Control,
    fulgur: &WeakEntity<Fulgur>,
    cx: &mut Context<CustomTitleBar>,
) -> AnyElement {
    let (hovered_bg, pressed_bg, emphasis) = control.colors(cx);
    let button = div()
        .id(control.id())
        .role(Role::Button)
        .aria_label(control.label())
        .flex()
        .w(TITLE_BAR_HEIGHT)
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .items_center()
        .text_color(cx.theme().foreground)
        .hover(|style| style.bg(hovered_bg).text_color(emphasis))
        .active(|style| style.bg(pressed_bg).text_color(emphasis))
        .child(control.icon().icon().small());
    #[cfg(target_os = "windows")]
    {
        let _ = fulgur;
        button
            .window_control_area(control.area())
            .into_any_element()
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = control.area();
        let fulgur = fulgur.clone();
        button
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                match control {
                    Control::Minimize => window.minimize_window(),
                    Control::Maximize | Control::Restore => window.zoom_window(),
                    Control::Close => {
                        if let Some(fulgur) = fulgur.upgrade() {
                            fulgur.update(cx, |this, cx| {
                                this.request_window_close(window, cx);
                            });
                        }
                    }
                }
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::Control;
    use gpui_kit::SharedString;

    #[test]
    fn every_control_has_a_distinct_accessible_name() {
        let controls = [
            Control::Minimize,
            Control::Maximize,
            Control::Restore,
            Control::Close,
        ];
        let labels: Vec<SharedString> = controls.iter().map(|control| control.label()).collect();
        assert!(labels.iter().all(|label| !label.is_empty()));
        for (index, label) in labels.iter().enumerate() {
            assert!(
                !labels[index + 1..].contains(label),
                "duplicate window control label: {label}"
            );
        }
    }
}
