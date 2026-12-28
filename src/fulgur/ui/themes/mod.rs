mod content_transparency;
mod cursor_blink;
mod theme_files;

pub(crate) use cursor_blink::CURSOR_BLINK_IDLE_TIMEOUT;
pub use theme_files::{BundledThemes, themes_directory_path, validate_theme_json};

use crate::fulgur::settings::{Settings, Themes};
use crate::fulgur::shared_state::SharedAppState;
use content_transparency::{apply_content_transparency, observe_content_transparency_setting};
use cursor_blink::{apply_cursor_blink, observe_cursor_blink_setting};
use theme_files::extract_bundled_themes;

use gpui_kit::component::{Theme, ThemeConfig, ThemeRegistry};
use gpui_kit::{App, BorrowAppContext, SharedString};
use std::rc::Rc;

/// Apply a theme configuration and propagate it to every theming layer
///
/// ### Arguments
/// - `config`: The theme configuration to apply
/// - `cx`: The application context
pub fn apply_theme_config(config: &Rc<ThemeConfig>, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.apply_config(config);
    Theme::change(config.mode, None, cx);
    apply_content_transparency(cx);
}

/// Turn off the outer focus ring for every control, so focused boxed inputs keep only a
/// ring-colored border
///
/// ### Arguments
/// - `cx`: The application context
fn disable_focus_rings(cx: &mut App) {
    Theme::global_mut(cx).focus_ring = false;
}

/// Initialize theme extraction, directory watching, and action listeners once at startup
///
/// ### Arguments
/// - `settings`: The application settings containing theme preferences
/// - `cx`: The application context
/// - `on_themes_loaded`: The callback to call when the themes are loaded
pub fn init(settings: &Settings, cx: &mut App, on_themes_loaded: impl Fn(&mut App) + 'static) {
    disable_focus_rings(cx);
    apply_cursor_blink(settings.editor_settings.cursor_blink, cx);
    observe_cursor_blink_setting(cx);
    observe_content_transparency_setting(cx);
    let theme_name = settings.app_settings.theme.clone();
    let scrollbar_show = settings.app_settings.scrollbar_show;
    let themes_directory = match themes_directory_path() {
        Ok(path) => {
            if let Err(e) = extract_bundled_themes(&path) {
                log::error!("Failed to extract bundled themes: {e}");
            }
            path
        }
        Err(e) => {
            log::error!("Failed to get themes directory: {e}");
            return;
        }
    };
    if let Err(err) = ThemeRegistry::watch_dir(themes_directory, cx, move |cx| {
        apply_selected_theme(&theme_name, cx);
        on_themes_loaded(cx);
    }) {
        log::error!("Failed to watch themes directory: {err}");
    }
    cx.observe_global::<ThemeRegistry>(|cx| {
        if cx.has_global::<SharedAppState>() {
            reload_theme_catalog(cx);
        }
    })
    .detach();
    if let Some(scrollbar_show) = scrollbar_show {
        Theme::set_scrollbar_mode(scrollbar_show, cx);
    }
    cx.refresh_windows();
}

/// Apply the selected theme if the theme registry knows it, otherwise keep the current theme
///
/// ### Arguments
/// - `theme_name`: The name of the theme selected in the settings
/// - `cx`: The application context
fn apply_selected_theme(theme_name: &SharedString, cx: &mut App) {
    if let Some(theme) = ThemeRegistry::global(cx).themes().get(theme_name).cloned() {
        apply_theme_config(&theme, cx);
    }
}

/// Reload the catalog and reapply the current selection without repeating startup setup
///
/// ### Arguments
/// - `cx`: The application context containing the registry and shared settings
pub fn reload_theme_catalog(cx: &mut App) {
    match Themes::load() {
        Ok(themes) => {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.themes = Some(themes);
            });
            let theme_name = cx
                .global::<SharedAppState>()
                .settings
                .app_settings
                .theme
                .clone();
            apply_selected_theme(&theme_name, cx);
        }
        Err(e) => log::error!("Failed to load themes: {e}"),
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::{
        BundledThemes, apply_selected_theme, disable_focus_rings, extract_bundled_themes,
        reload_theme_catalog, themes_directory_path,
    };
    use crate::fulgur::shared_state::SharedAppState;
    use crate::test_support::setup_test_globals;
    use gpui_kit::component::{ActiveTheme, ThemeRegistry};
    use gpui_kit::{BorrowAppContext, SharedString, TestAppContext};

    const SELECTED_THEME: &str = "Catppuccin Latte";

    /// Register the bundled Catppuccin themes without starting the theme directory watcher,
    /// whose OS thread would wake GPUI tasks from outside the deterministic test scheduler.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test context holding the theme registry
    fn register_bundled_catppuccin_themes(cx: &mut TestAppContext) {
        let theme_file =
            BundledThemes::get("catppuccin.json").expect("catppuccin theme should be bundled");
        let content = std::str::from_utf8(theme_file.data.as_ref())
            .expect("bundled theme file should be valid UTF-8");
        cx.update(|cx| {
            ThemeRegistry::global_mut(cx)
                .load_themes_from_str(content)
                .expect("bundled catppuccin theme should parse");
        });
    }

    #[gpui_kit::test]
    fn test_apply_selected_theme_applies_registered_theme(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        register_bundled_catppuccin_themes(cx);
        let selected_theme = SharedString::from(SELECTED_THEME);
        cx.update(|cx| {
            apply_selected_theme(&selected_theme, cx);
            assert_eq!(
                cx.theme().theme_name(),
                &selected_theme,
                "the selected registered theme should become the active theme"
            );
        });
    }

    #[gpui_kit::test]
    fn test_apply_selected_theme_keeps_current_theme_when_name_is_unknown(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        register_bundled_catppuccin_themes(cx);
        cx.update(|cx| {
            let theme_before = cx.theme().theme_name().clone();
            apply_selected_theme(&SharedString::from("Missing Theme"), cx);
            assert_eq!(
                cx.theme().theme_name(),
                &theme_before,
                "an unknown theme name should leave the active theme untouched"
            );
        });
    }

    #[gpui_kit::test]
    fn test_focus_rings_stay_off_across_theme_changes(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        register_bundled_catppuccin_themes(cx);
        cx.update(|cx| {
            disable_focus_rings(cx);
            apply_selected_theme(&SharedString::from(SELECTED_THEME), cx);
            assert!(
                !cx.theme().focus_ring,
                "applying a registered theme should keep focus rings off"
            );
            apply_selected_theme(&SharedString::from("Missing Theme"), cx);
            assert!(
                !cx.theme().focus_ring,
                "a selected theme missing from the registry should keep focus rings off"
            );
        });
    }

    /// Verify repeated catalog reloads apply the selection currently stored in settings.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test context
    #[gpui_kit::test]
    fn test_reload_theme_catalog_refreshes_catalog_and_current_selection(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        register_bundled_catppuccin_themes(cx);
        let themes_dir = themes_directory_path().expect("themes directory should resolve");
        extract_bundled_themes(&themes_dir).expect("bundled themes should be extracted");
        cx.update(|cx| {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.themes = None;
                shared.settings.app_settings.theme = SELECTED_THEME.into();
            });
            reload_theme_catalog(cx);
            assert!(
                cx.global::<SharedAppState>().themes.is_some(),
                "reloading themes should repopulate the shared theme catalog"
            );
            assert_eq!(cx.theme().theme_name().as_ref(), SELECTED_THEME);

            // A later refresh must use the current settings rather than the startup selection.
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings.app_settings.theme = "Catppuccin Mocha".into();
            });
            reload_theme_catalog(cx);
            assert_eq!(cx.theme().theme_name().as_ref(), "Catppuccin Mocha");
        });
    }
}
