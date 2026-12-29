use crate::fulgur::{Fulgur, i18n::ts, settings::AppSettings};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui_kit::{App, Entity};

mod files;
mod general;
mod portable;
mod profile_status;
mod profiles_table;
mod remote;
mod sync_controls;
mod window_transparency;

use files::default_folder_item;
use general::{
    render_tab_color_style_select, render_title_bar_style_select, render_ui_language_select,
};
use portable::portable_mode_item;
use profiles_table::render_profiles_table;
use remote::remote_history_item;
use sync_controls::{render_add_server_button, render_master_switch, render_sync_error_banner};
use window_transparency::{TransparencyTarget, transparency_item};

/// Create the Application settings page
///
/// ### Arguments
/// - `entity`: The Fulgur entity
/// - `window_blur`: Whether windows are frosted, which the transparency rows depend on
///
/// ### Returns
/// - `SettingPage`: The Application settings page
pub fn create_application_page(entity: &Entity<Fulgur>, window_blur: bool) -> SettingPage {
    let default_app_settings = AppSettings::new();

    let mut general_items = vec![
        SettingItem::new(
            ts!("settings.app.general.language.title"),
            SettingField::render({
                let entity = entity.clone();
                move |_options, _window, cx: &mut App| render_ui_language_select(&entity, cx)
            }),
        )
        .description(ts!("settings.app.general.language.description")),
        SettingItem::new(
            ts!("settings.app.general.confirm_exit.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.confirm_exit
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.confirm_exit = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.confirm_exit),
        )
        .description(ts!("settings.app.general.confirm_exit.description")),
        SettingItem::new(
            ts!("settings.app.general.persist_unsaved.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| {
                        entity
                            .read(cx)
                            .settings
                            .app_settings
                            .persist_unsaved_buffers
                    }
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.persist_unsaved_buffers = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.persist_unsaved_buffers),
        )
        .description(ts!("settings.app.general.persist_unsaved.description")),
        SettingItem::new(
            ts!("settings.app.general.new_tab_on_startup.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.new_tab_on_startup
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.new_tab_on_startup = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.new_tab_on_startup),
        )
        .description(ts!("settings.app.general.new_tab_on_startup.description")),
        SettingItem::new(
            ts!("settings.app.general.new_tab_on_close.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.new_tab_on_close
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.new_tab_on_close = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.new_tab_on_close),
        )
        .description(ts!("settings.app.general.new_tab_on_close.description")),
        SettingItem::new(
            ts!("settings.app.general.system_notifications.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.system_notifications
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.system_notifications = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.system_notifications),
        )
        .description(ts!("settings.app.general.system_notifications.description")),
        SettingItem::new(
            ts!("settings.app.general.debug_mode.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.debug_mode
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.debug_mode = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.debug_mode),
        )
        .description(ts!("settings.app.general.debug_mode.description")),
        SettingItem::new(
            ts!("settings.app.general.tab_color_style.title"),
            SettingField::render({
                let entity = entity.clone();
                move |_options, _window, cx: &mut App| render_tab_color_style_select(&entity, cx)
            }),
        )
        .description(ts!("settings.app.general.tab_color_style.description")),
        SettingItem::new(
            ts!("settings.app.general.title_bar_style.title"),
            SettingField::render({
                let entity = entity.clone();
                move |_options, _window, cx: &mut App| render_title_bar_style_select(&entity, cx)
            }),
        )
        .description(ts!("settings.app.general.title_bar_style.description")),
        SettingItem::new(
            ts!("settings.app.general.window_blur.title"),
            SettingField::switch(
                {
                    let entity = entity.clone();
                    move |cx: &App| entity.read(cx).settings.app_settings.window_blur
                },
                {
                    let entity = entity.clone();
                    move |val: bool, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            this.settings.app_settings.window_blur = val;
                            if let Err(e) = this.update_and_propagate_settings(cx) {
                                log::error!("Failed to save settings: {e}");
                            }
                        });
                    }
                },
            )
            .default_value(default_app_settings.window_blur),
        )
        .description(ts!("settings.app.general.window_blur.description")),
        transparency_item(TransparencyTarget::Window, entity, window_blur),
        transparency_item(TransparencyTarget::Content, entity, window_blur),
    ];
    general_items.extend(portable_mode_item());

    SettingPage::new(ts!("settings.app.title"))
        .default_open(true)
        .groups(vec![
            SettingGroup::new()
                .title(ts!("settings.app.general.title"))
                .items(general_items),
            SettingGroup::new()
                .title(ts!("settings.app.files.title"))
                .items(vec![default_folder_item(entity)]),
            SettingGroup::new()
                .title(ts!("settings.app.remote.title"))
                .items(vec![remote_history_item()]),
            SettingGroup::new()
                .title(ts!("settings.app.sync.title"))
                .items(vec![
                    render_sync_error_banner(),
                    render_master_switch(entity),
                    render_profiles_table(entity),
                    render_add_server_button(entity),
                ]),
        ])
}
