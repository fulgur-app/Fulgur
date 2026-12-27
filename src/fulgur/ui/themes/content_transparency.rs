use super::apply_theme_config;
use crate::fulgur::{shared_state::SharedAppState, ui::window_blur::content_opacity};
use gpui_kit::component::{Theme, ThemeToken};
use gpui_kit::{App, transparent_black};
use std::sync::Arc;

/// Opacity of a surface set apart from the content it lies on, relative to that content. Kept
/// low because a layer also hides some of the desktop, which shows more than its own color.
const LAYER_OPACITY: f32 = 0.15;

/// Make the surfaces gpui-component paints by itself as translucent as the content
///
/// ### Arguments
/// - `cx`: The application context
pub(super) fn apply_content_transparency(cx: &mut App) {
    let opacity = content_opacity(cx);
    if opacity >= 1.0 {
        return;
    }
    Theme::update(cx, |theme| {
        let tokens = &mut theme.tokens;
        let (background, table) = (tokens.background, tokens.table);
        fade_layer(&mut tokens.sidebar, &background, opacity);
        fade_layer(&mut tokens.table_head, &table, opacity);
        fade_layer(&mut tokens.table_even, &table, opacity);
        fade(&mut tokens.background, opacity);
        fade(&mut tokens.table, opacity);
        // The gutter lies on the editor fill, and the editor keeps its text out of it.
        Arc::make_mut(&mut theme.highlight_theme)
            .style
            .editor_gutter_background = Some(transparent_black());
    });
}

/// Lower the opacity a token is painted with
///
/// ### Arguments
/// - `token`: The token to change
/// - `opacity`: The factor applied to its opacity
fn fade(token: &mut ThemeToken, opacity: f32) {
    token.background = token.background.opacity(opacity);
}

/// Lower the opacity of a token painted on a surface that is translucent as well
///
/// ### Arguments
/// - `layer`: The token to change
/// - `base`: The token of the surface below, before any change
/// - `opacity`: The opacity of the content
fn fade_layer(layer: &mut ThemeToken, base: &ThemeToken, opacity: f32) {
    let relative_opacity = if layer.background == base.background {
        0.0
    } else if layer.color.a < 1.0 {
        1.0
    } else {
        LAYER_OPACITY
    };
    fade(layer, relative_opacity * opacity);
}

/// Reapply the active theme whenever the opacity of the content changes
///
/// ### Arguments
/// - `cx`: The application context
pub(super) fn observe_content_transparency_setting(cx: &mut App) {
    let mut applied = content_opacity(cx);
    cx.observe_global::<SharedAppState>(move |cx| {
        let opacity = content_opacity(cx);
        if (opacity - applied).abs() < f32::EPSILON {
            return;
        }
        applied = opacity;
        let theme = Theme::global(cx);
        let config = if theme.mode.is_dark() {
            theme.dark_theme.clone()
        } else {
            theme.light_theme.clone()
        };
        apply_theme_config(&config, cx);
    })
    .detach();
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod gpui_tests {
    use super::observe_content_transparency_setting;
    use crate::fulgur::shared_state::SharedAppState;
    use crate::fulgur::ui::themes::apply_theme_config;
    use crate::test_support::setup_test_globals;
    use gpui_kit::component::{ActiveTheme, Theme, ThemeToken};
    use gpui_kit::{App, BorrowAppContext, TestAppContext};

    /// Store the frosted window settings, as the settings page does.
    ///
    /// ### Arguments
    /// - `window_blur`: Whether windows are frosted
    /// - `transparency`: The transparency of their content, a percentage
    /// - `cx`: The application context holding `SharedAppState`
    fn set_content_transparency(window_blur: bool, transparency: u8, cx: &mut App) {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.settings.app_settings.window_blur = window_blur;
            shared.settings.app_settings.content_transparency = transparency;
        });
    }

    /// Read the opacity a token is painted with.
    ///
    /// ### Arguments
    /// - `token`: The theme token to read
    ///
    /// ### Returns
    /// - `f32`: The alpha of its solid fill
    fn painted_opacity(token: &ThemeToken) -> f32 {
        token
            .background
            .as_solid()
            .expect("the default theme only has solid fills")
            .a
    }

    /// Verify dialogs, sheets and tables follow the setting without the changes adding up,
    /// and that the theme background other colors are computed from stays opaque.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test context
    #[gpui_kit::test]
    fn test_component_surfaces_follow_the_content_transparency(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        cx.update(observe_content_transparency_setting);
        let tokens_before = cx.update(|cx| cx.theme().tokens);

        for transparency in [40, 10] {
            cx.update(|cx| set_content_transparency(true, transparency, cx));
            cx.update(|cx| {
                let theme = cx.theme();
                let expected = 1.0 - f32::from(transparency) / 100.0;
                assert!((painted_opacity(&theme.tokens.background) - expected).abs() < 1e-6);
                assert!((painted_opacity(&theme.tokens.table) - expected).abs() < 1e-6);
                assert!((theme.background.a - 1.0).abs() < f32::EPSILON);
                assert!((painted_opacity(&theme.tokens.popover) - 1.0).abs() < f32::EPSILON);
            });
        }

        cx.update(|cx| {
            let config = Theme::global(cx).light_theme.clone();
            apply_theme_config(&config, cx);
            assert!(
                (painted_opacity(&cx.theme().tokens.background) - 0.9).abs() < 1e-6,
                "selecting a theme must keep the content translucent"
            );
        });

        cx.update(|cx| set_content_transparency(false, 10, cx));
        cx.update(|cx| {
            assert_eq!(
                cx.theme().tokens,
                tokens_before,
                "turning the frosted window off must restore opaque surfaces"
            );
        });
    }
}
