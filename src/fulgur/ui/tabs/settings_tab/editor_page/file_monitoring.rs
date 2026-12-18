use crate::fulgur::{Fulgur, i18n::ts, settings::EditorSettings};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui_kit::{App, Entity};

/// Create the File Monitoring group of the Editor settings page
///
/// ### Arguments
/// - `entity`: The Fulgur entity
/// - `default_editor_settings`: The default editor settings, used for reset values
///
/// ### Returns
/// - `SettingGroup`: The File Monitoring settings group
pub(super) fn file_monitoring_group(
    entity: &Entity<Fulgur>,
    default_editor_settings: &EditorSettings,
) -> SettingGroup {
    SettingGroup::new()
        .title(ts!("settings.editor.file_monitoring.title"))
        .items(vec![
            SettingItem::new(
                ts!("settings.editor.file_monitoring.watch_files.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.watch_files
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.watch_files = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.watch_files),
            )
            .description(ts!(
                "settings.editor.file_monitoring.watch_files.description"
            )),
        ])
}
