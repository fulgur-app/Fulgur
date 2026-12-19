use crate::fulgur::{Fulgur, i18n::ts};
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    h_flex,
    setting::{SettingField, SettingItem},
    tooltip::Tooltip,
};
use gpui_kit::{
    App, Entity, InteractiveElement, IntoElement, ParentElement, PathPromptOptions, SharedString,
    StatefulInteractiveElement, Styled, Window, div, rems,
};
use std::path::PathBuf;

/// Widest the chosen folder path may render before it is truncated, in rems.
const FOLDER_PATH_MAX_WIDTH_REMS: f32 = 18.0;

/// Build the setting row choosing the folder the Save As dialog starts in.
///
/// ### Arguments
/// - `entity`: The Fulgur entity holding the settings
///
/// ### Returns
/// - `SettingItem`: The row showing the folder with its browse and clear buttons
pub(super) fn default_folder_item(entity: &Entity<Fulgur>) -> SettingItem {
    let entity = entity.clone();
    SettingItem::new(
        ts!("settings.app.files.default_folder.title"),
        SettingField::render(move |_options, _window, cx: &mut App| {
            render_default_folder_field(&entity, cx)
        }),
    )
    .description(ts!("settings.app.files.default_folder.description"))
}

/// Render the chosen default folder followed by its browse and clear buttons.
///
/// ### Arguments
/// - `entity`: The Fulgur entity, read for the current folder and updated on change
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The folder path (or a placeholder) and the two buttons
fn render_default_folder_field(entity: &Entity<Fulgur>, cx: &App) -> impl IntoElement + use<> {
    let default_folder = entity.read(cx).settings.app_settings.default_folder.clone();
    let folder_label = default_folder.as_ref().map_or_else(
        || ts!("settings.app.files.default_folder.not_set"),
        |folder| SharedString::from(folder.display().to_string()),
    );
    let browse_entity = entity.clone();
    let clear_entity = entity.clone();
    h_flex()
        .gap_2()
        .items_center()
        .child(
            div()
                .id("default-folder-path")
                .max_w(rems(FOLDER_PATH_MAX_WIDTH_REMS))
                .truncate()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(folder_label.clone())
                .tooltip(move |window, cx| Tooltip::new(folder_label.clone()).build(window, cx)),
        )
        .child(
            Button::new("browse-default-folder")
                .label(ts!("settings.app.files.default_folder.browse"))
                .outline()
                .small()
                .on_click(move |_, window, cx| {
                    browse_for_default_folder(&browse_entity, window, cx);
                }),
        )
        .child(
            Button::new("clear-default-folder")
                .label(ts!("settings.app.files.default_folder.clear"))
                .ghost()
                .small()
                .disabled(default_folder.is_none())
                .on_click(move |_, _window, cx| set_default_folder(&clear_entity, None, cx)),
        )
}

/// Open the system folder picker and store the chosen folder as the default one.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update once a folder is chosen
/// - `window`: The window showing the settings tab
/// - `cx`: The application context
fn browse_for_default_folder(entity: &Entity<Fulgur>, window: &mut Window, cx: &mut App) {
    let selected_paths = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    let entity = entity.clone();
    window
        .spawn(cx, async move |cx| {
            let folder = selected_paths.await.ok()?.ok()??.into_iter().next()?;
            cx.update(|_window, cx| set_default_folder(&entity, Some(folder), cx))
                .ok()
        })
        .detach();
}

/// Persist a new default folder and propagate it to open windows.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update
/// - `folder`: The chosen folder, `None` to start Save As in the working directory
/// - `cx`: The application context
fn set_default_folder(entity: &Entity<Fulgur>, folder: Option<PathBuf>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        this.settings.app_settings.default_folder = folder;
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    });
}
