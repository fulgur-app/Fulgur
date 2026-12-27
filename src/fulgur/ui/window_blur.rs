use crate::fulgur::{Fulgur, shared_state::SharedAppState};
use gpui_kit::component::ActiveTheme;
use gpui_kit::{App, Context, Hsla, Window, WindowBackgroundAppearance, transparent_black};

/// Whether the shared settings ask for frosted windows
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `bool`: `true` when windows let the blurred desktop show through their bars
fn is_enabled(cx: &App) -> bool {
    cx.global::<SharedAppState>()
        .settings
        .app_settings
        .window_blur
}

/// Pick the platform background matching the window blur setting
///
/// ### Description
/// Windows uses the Mica Alt material, made for title bars holding tabs: gpui's `Blurred`
/// relies on a legacy API whose blur Windows 11 drops after the first frame.
///
/// ### Arguments
/// - `enabled`: Whether windows should be frosted
///
/// ### Returns
/// - `WindowBackgroundAppearance`: The background to request from the platform window
fn background_appearance(enabled: bool) -> WindowBackgroundAppearance {
    if !enabled {
        WindowBackgroundAppearance::Opaque
    } else if cfg!(target_os = "windows") {
        WindowBackgroundAppearance::MicaAltBackdrop
    } else {
        WindowBackgroundAppearance::Blurred
    }
}

/// Apply the window blur setting to a new window, and again whenever the setting changes
///
/// ### Arguments
/// - `window`: The window to keep in step with the setting
/// - `cx`: The context of the `Fulgur` entity owned by the window
pub(crate) fn follow_setting(window: &Window, cx: &mut Context<Fulgur>) {
    let mut applied = is_enabled(cx);
    if applied {
        window.set_background_appearance(background_appearance(applied));
    }
    cx.observe_global_in::<SharedAppState>(window, move |_, window, cx| {
        let enabled = is_enabled(cx);
        if enabled != applied {
            applied = enabled;
            window.set_background_appearance(background_appearance(enabled));
        }
    })
    .detach();
}

/// Get the fill painted behind the whole window
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: The theme background, or a fully transparent color when windows are frosted
pub(crate) fn window_fill(cx: &App) -> Hsla {
    nested_fill(cx.theme().background, cx)
}

/// Get the fill of a bar painted straight on the window
///
/// ### Arguments
/// - `opaque_fill`: The color the bar has when windows are not frosted
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: `opaque_fill`, or its translucent tint when windows are frosted
pub(crate) fn bar_fill(opaque_fill: Hsla, cx: &App) -> Hsla {
    if !is_enabled(cx) {
        return opaque_fill;
    }
    let transparency = cx
        .global::<SharedAppState>()
        .settings
        .app_settings
        .clamped_window_transparency();
    translucent(opaque_fill, opacity_of(transparency), cx)
}

/// Get the fill of a surface lying on another one that already shows the desktop
///
/// ### Arguments
/// - `opaque_fill`: The color the surface has when windows are not frosted
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: `opaque_fill`, or a fully transparent color when windows are frosted
pub(crate) fn nested_fill(opaque_fill: Hsla, cx: &App) -> Hsla {
    if is_enabled(cx) {
        transparent_black()
    } else {
        opaque_fill
    }
}

/// Get the opacity of the content, dialogs and sheets
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `f32`: 1 unless windows are frosted, which is also the case before the shared state exists
pub(crate) fn content_opacity(cx: &App) -> f32 {
    cx.try_global::<SharedAppState>()
        .map(|shared| &shared.settings.app_settings)
        .filter(|settings| settings.window_blur)
        .map_or(1.0, |settings| {
            opacity_of(settings.clamped_content_transparency())
        })
}

/// Get the fill of a content surface painted straight on the window
///
/// ### Arguments
/// - `opaque_fill`: The color the surface has when windows are not frosted
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: `opaque_fill`, or its translucent tint when windows are frosted
pub(crate) fn content_fill(opaque_fill: Hsla, cx: &App) -> Hsla {
    if is_enabled(cx) {
        translucent(opaque_fill, content_opacity(cx), cx)
    } else {
        opaque_fill
    }
}

/// Get the fill of the text editor
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: The editor background of the theme, translucent when windows are frosted
pub(crate) fn editor_fill(cx: &App) -> Hsla {
    let theme = cx.theme();
    let background = theme
        .highlight_theme
        .style
        .editor_background
        .unwrap_or_else(|| theme.input_background());
    content_fill(background, cx)
}

/// Convert a transparency to the opacity of a fill
///
/// ### Arguments
/// - `transparency`: A percentage from 0 to 100
///
/// ### Returns
/// - `f32`: The matching opacity, from 1 to 0
fn opacity_of(transparency: u8) -> f32 {
    1.0 - f32::from(transparency) / 100.0
}

/// Give a fill an exact opacity, even when the theme already made it translucent
///
/// ### Arguments
/// - `fill`: The color to paint, seen over the theme background
/// - `opacity`: The opacity of the result
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: The color `fill` has over the theme background, at the requested opacity
fn translucent(fill: Hsla, opacity: f32, cx: &App) -> Hsla {
    cx.theme().background.blend(fill).opacity(opacity)
}

#[cfg(test)]
mod tests {
    use super::background_appearance;
    use gpui_kit::WindowBackgroundAppearance;

    #[test]
    fn windows_stay_opaque_unless_the_blur_is_enabled() {
        assert_eq!(
            background_appearance(false),
            WindowBackgroundAppearance::Opaque
        );
        assert_ne!(
            background_appearance(true),
            WindowBackgroundAppearance::Opaque
        );
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod gpui_tests {
    use super::{bar_fill, content_fill, nested_fill, window_fill};
    use crate::fulgur::shared_state::SharedAppState;
    use crate::test_support::setup_test_globals;
    use gpui_kit::component::ActiveTheme;
    use gpui_kit::{BorrowAppContext, TestAppContext};

    /// Verify bars and content each follow their own transparency, over a window that paints
    /// nothing which could add up with them.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test context
    #[gpui_kit::test]
    fn test_fills_follow_the_frosted_window_settings(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        cx.update(|cx| {
            let tab_bar = cx.theme().tab_bar;
            let background = cx.theme().background;
            assert_eq!(window_fill(cx), background);
            assert_eq!(bar_fill(tab_bar, cx), tab_bar);
            assert_eq!(nested_fill(tab_bar, cx), tab_bar);
            assert_eq!(content_fill(background, cx), background);

            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.app_settings.window_blur = true;
            });
            assert!(window_fill(cx).is_transparent());
            assert!(nested_fill(tab_bar, cx).is_transparent());
            assert!((bar_fill(tab_bar, cx).a - 0.6).abs() < 1e-6);
            assert!((content_fill(background, cx).a - 0.8).abs() < 1e-6);

            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.app_settings.window_transparency = 200;
                shared.settings.app_settings.content_transparency = 200;
            });
            assert!(
                bar_fill(tab_bar, cx).a.abs() < 1e-6 && content_fill(background, cx).a.abs() < 1e-6,
                "a hand-edited value must stop at full transparency"
            );
        });
    }
}
