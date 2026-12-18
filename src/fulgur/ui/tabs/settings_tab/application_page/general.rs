use crate::fulgur::{
    Fulgur,
    i18n::{
        DEFAULT_LOCALE, apply_locale, locale_for_preference, locale_native_name,
        selectable_locales, system_locale, ts,
    },
    settings::{TabColorStyle, TitleBarStyle},
};
use gpui_kit::component::{
    Sizable,
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
};
use gpui_kit::{Anchor, App, Entity, IntoElement, SharedString};

/// Render the tab color style chooser as a compact dropdown.
///
/// ### Arguments
/// - `entity`: The Fulgur entity, read for the current style and updated on change
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The small dropdown button reflecting the current style
pub(super) fn render_tab_color_style_select(
    entity: &Entity<Fulgur>,
    cx: &App,
) -> impl IntoElement + use<> {
    let current = entity.read(cx).settings.app_settings.tab_color_style;
    let label = match current {
        TabColorStyle::TextColor => ts!("settings.app.general.tab_color_style.text_color"),
        TabColorStyle::Dot => ts!("settings.app.general.tab_color_style.dot"),
    };
    let entity = entity.clone();
    Button::new("tab-color-style")
        .label(label)
        .dropdown_caret(true)
        .outline()
        .small()
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
            let entity_text = entity.clone();
            let entity_dot = entity.clone();
            menu.item(
                PopupMenuItem::new(ts!("settings.app.general.tab_color_style.text_color"))
                    .checked(current == TabColorStyle::TextColor)
                    .on_click(move |_, _, cx| {
                        set_tab_color_style(&entity_text, TabColorStyle::TextColor, cx);
                    }),
            )
            .item(
                PopupMenuItem::new(ts!("settings.app.general.tab_color_style.dot"))
                    .checked(current == TabColorStyle::Dot)
                    .on_click(move |_, _, cx| {
                        set_tab_color_style(&entity_dot, TabColorStyle::Dot, cx);
                    }),
            )
        })
}

/// Persist a new tab color style selection and propagate it to open windows.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update
/// - `style`: The newly selected tab color style
/// - `cx`: The application context
fn set_tab_color_style(entity: &Entity<Fulgur>, style: TabColorStyle, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.settings.app_settings.tab_color_style = style;
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    });
}

/// Render the title bar style chooser as a compact dropdown.
///
/// ### Arguments
/// - `entity`: The Fulgur entity, read for the current style and updated on change
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The small dropdown button reflecting the current style
pub(super) fn render_title_bar_style_select(
    entity: &Entity<Fulgur>,
    cx: &App,
) -> impl IntoElement + use<> {
    let current = entity.read(cx).settings.app_settings.title_bar_style;
    let label = match current {
        TitleBarStyle::Classic => ts!("settings.app.general.title_bar_style.classic"),
        TitleBarStyle::Unified => ts!("settings.app.general.title_bar_style.unified"),
    };
    let entity = entity.clone();
    Button::new("title-bar-style")
        .label(label)
        .dropdown_caret(true)
        .outline()
        .small()
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
            let entity_classic = entity.clone();
            let entity_unified = entity.clone();
            menu.item(
                PopupMenuItem::new(ts!("settings.app.general.title_bar_style.classic"))
                    .checked(current == TitleBarStyle::Classic)
                    .on_click(move |_, _, cx| {
                        set_title_bar_style(&entity_classic, TitleBarStyle::Classic, cx);
                    }),
            )
            .item(
                PopupMenuItem::new(ts!("settings.app.general.title_bar_style.unified"))
                    .checked(current == TitleBarStyle::Unified)
                    .on_click(move |_, _, cx| {
                        set_title_bar_style(&entity_unified, TitleBarStyle::Unified, cx);
                    }),
            )
        })
}

/// Persist a new title bar style selection and propagate it to open windows.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update
/// - `style`: The newly selected title bar style
/// - `cx`: The application context
fn set_title_bar_style(entity: &Entity<Fulgur>, style: TitleBarStyle, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.settings.app_settings.title_bar_style = style;
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    });
}

/// Render the user interface language chooser as a compact dropdown.
///
/// ### Arguments
/// - `entity`: The Fulgur entity, read for the current language and updated on change
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The small dropdown button reflecting the current language
pub(super) fn render_ui_language_select(
    entity: &Entity<Fulgur>,
    cx: &App,
) -> impl IntoElement + use<> {
    let current = entity.read(cx).settings.app_settings.ui_language.clone();
    let system_name = locale_native_name(system_locale())
        .or_else(|| locale_native_name(DEFAULT_LOCALE))
        .unwrap_or(DEFAULT_LOCALE);
    let system_label = ts!("settings.app.general.language.system", name = system_name);
    let label = match current.as_deref() {
        None => system_label.clone(),
        Some(code) => locale_native_name(code)
            .map_or_else(|| SharedString::from(code.to_owned()), SharedString::from),
    };
    let entity = entity.clone();
    Button::new("ui-language")
        .label(label)
        .dropdown_caret(true)
        .outline()
        .small()
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
            let entity_system = entity.clone();
            let mut menu = menu.item(
                PopupMenuItem::new(system_label.clone())
                    .checked(current.is_none())
                    .on_click(move |_, _, cx| set_ui_language(&entity_system, None, cx)),
            );
            for info in selectable_locales() {
                let entity_locale = entity.clone();
                let is_current = current
                    .as_deref()
                    .is_some_and(|code| code.eq_ignore_ascii_case(info.code));
                menu = menu.item(
                    PopupMenuItem::new(info.native_name)
                        .checked(is_current)
                        .on_click(move |_, _, cx| {
                            set_ui_language(&entity_locale, Some(info.code), cx);
                        }),
                );
            }
            menu
        })
}

/// Persist a new user interface language and switch every window to it.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update
/// - `code`: The selected locale code, `None` to follow the operating system
/// - `cx`: The application context
fn set_ui_language(entity: &Entity<Fulgur>, code: Option<&'static str>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.settings.app_settings.ui_language = code.map(str::to_owned);
        apply_locale(locale_for_preference(code));
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    });
}
