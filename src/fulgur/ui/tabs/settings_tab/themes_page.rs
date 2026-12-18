use crate::fulgur::{
    Fulgur,
    i18n::ts,
    settings::Themes,
    ui::{dialogs::delete_theme::show_delete_theme_dialog, icons::CustomIcon},
};
use gpui_kit::component::{
    ActiveTheme, Sizable, StyledExt,
    button::Button,
    h_flex,
    setting::{SettingGroup, SettingItem, SettingPage},
    v_flex,
};
use gpui_kit::{IntoElement, ParentElement, SharedString, Styled, div};

impl Fulgur {
    /// Create the Themes settings page
    ///
    /// ### Arguments
    /// - `themes`: The themes to display
    ///
    /// ### Returns
    /// - `SettingPage`: The Themes settings page
    #[must_use]
    pub fn create_themes_page(themes: &Themes) -> SettingPage {
        let mut user_theme_items = Vec::new();
        let mut default_theme_items = Vec::new();
        for theme in &themes.user_themes {
            let theme_name = SharedString::from(theme.name.clone());
            let theme_author = theme.author.clone();
            let theme_path = theme.path.clone();
            let themes_info = theme
                .themes
                .iter()
                .map(|t| format!("{} ({})", t.name, t.mode))
                .collect::<Vec<String>>()
                .join(", ");
            let button_id = SharedString::from(format!("delete-theme-{theme_name}"));
            let delete_label = ts!("settings.themes.delete", name = theme_name);
            user_theme_items.push(SettingItem::render({
                move |_options, _window, cx| {
                    let theme_path = theme_path.clone();
                    let theme_name_to_delete = theme_name.clone();
                    h_flex()
                        .w_full()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(div().font_semibold().child(ts!(
                                    "settings.themes.user_theme",
                                    name = theme_name,
                                    author = theme_author
                                )))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(themes_info.clone()),
                                ),
                        )
                        .child(
                            Button::new(button_id.clone())
                                .icon(CustomIcon::Close)
                                .tooltip(delete_label.clone())
                                .accessibility_label(delete_label.clone())
                                .small()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    show_delete_theme_dialog(
                                        theme_name_to_delete.clone(),
                                        theme_path.clone(),
                                        window,
                                        cx,
                                    );
                                }),
                        )
                        .into_any_element()
                }
            }));
        }
        for theme in &themes.default_themes {
            let theme_name = theme.name.clone();
            let theme_author = theme.author.clone();
            let themes_info = theme
                .themes
                .iter()
                .map(|t| format!("{} ({})", t.name, t.mode))
                .collect::<Vec<String>>()
                .join(", ");
            default_theme_items.push(SettingItem::render(move |_options, _window, cx| {
                v_flex()
                    .w_full()
                    .gap_1()
                    .child(div().font_semibold().child(ts!(
                        "settings.themes.default_theme",
                        name = theme_name,
                        author = theme_author
                    )))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(themes_info.clone()),
                    )
                    .into_any_element()
            }));
        }
        let mut groups = Vec::new();
        if !user_theme_items.is_empty() {
            groups.push(
                SettingGroup::new()
                    .title(ts!("settings.themes.user"))
                    .items(user_theme_items),
            );
        }
        if !default_theme_items.is_empty() {
            groups.push(
                SettingGroup::new()
                    .title(ts!("settings.themes.default"))
                    .items(default_theme_items),
            );
        }
        SettingPage::new(ts!("settings.themes.title")).groups(groups)
    }
}
