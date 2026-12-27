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

/// Get the fill painted once behind the whole window content
///
/// ### Arguments
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: The theme background, or a translucent tint of the tab bar color when windows
///   are frosted
pub(crate) fn window_fill(cx: &App) -> Hsla {
    let theme = cx.theme();
    if is_enabled(cx) {
        let transparency = cx
            .global::<SharedAppState>()
            .settings
            .app_settings
            .clamped_window_transparency();
        theme
            .background
            .blend(theme.tab_bar)
            .opacity(1.0 - f32::from(transparency) / 100.0)
    } else {
        theme.background
    }
}

/// Get the fill of a surface belonging to the title bar, the tab bar or the status bar
///
/// ### Description
/// Frosted bars paint nothing and show the tint of `window_fill`. Painting a translucent
/// color here instead would stack it on that tint, and twice where the tab bar sits in the
/// title bar.
///
/// ### Arguments
/// - `opaque_fill`: The color the surface has when windows are not frosted
/// - `cx`: The application context
///
/// ### Returns
/// - `Hsla`: `opaque_fill`, or a fully transparent color when windows are frosted
pub(crate) fn bar_fill(opaque_fill: Hsla, cx: &App) -> Hsla {
    if is_enabled(cx) {
        transparent_black()
    } else {
        opaque_fill
    }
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
    use super::{bar_fill, window_fill};
    use crate::fulgur::shared_state::SharedAppState;
    use crate::test_support::setup_test_globals;
    use gpui_kit::component::ActiveTheme;
    use gpui_kit::{BorrowAppContext, TestAppContext};

    /// Verify only the frosted fills are translucent, and that the theme background dialogs
    /// and sheets are painted with stays opaque.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test context
    #[gpui_kit::test]
    fn test_only_window_and_bar_fills_follow_the_blur_setting(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        cx.update(|cx| {
            let tab_bar = cx.theme().tab_bar;
            assert_eq!(window_fill(cx), cx.theme().background);
            assert_eq!(bar_fill(tab_bar, cx), tab_bar);

            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.app_settings.window_blur = true;
            });

            assert!((window_fill(cx).a - 0.8).abs() < 1e-6);
            assert!(bar_fill(tab_bar, cx).is_transparent());
            assert!(
                (cx.theme().background.a - 1.0).abs() < f32::EPSILON,
                "surfaces above the content must stay opaque"
            );

            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.app_settings.window_transparency = 200;
            });
            assert!(
                window_fill(cx).a.abs() < 1e-6,
                "a hand-edited value must stop at full transparency"
            );
        });
    }
}
