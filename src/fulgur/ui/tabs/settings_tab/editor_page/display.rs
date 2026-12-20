use crate::fulgur::{
    Fulgur, i18n::ts, settings::EditorSettings, ui::themes::CURSOR_BLINK_IDLE_TIMEOUT,
};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui_kit::{App, Entity};

/// Create the Display group of the Editor settings page
///
/// ### Arguments
/// - `entity`: The Fulgur entity
/// - `default_editor_settings`: The default editor settings, used for reset values
///
/// ### Returns
/// - `SettingGroup`: The Display settings group
pub(super) fn display_group(
    entity: &Entity<Fulgur>,
    default_editor_settings: &EditorSettings,
) -> SettingGroup {
    SettingGroup::new()
        .title(ts!("settings.editor.display.title"))
        .items(vec![
            SettingItem::new(
                ts!("settings.editor.display.line_numbers.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.show_line_numbers
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.show_line_numbers = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.show_line_numbers),
            )
            .description(ts!("settings.editor.display.line_numbers.description")),
            SettingItem::new(
                ts!("settings.editor.display.soft_wrap.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.soft_wrap
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.soft_wrap = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.soft_wrap),
            )
            .description(ts!("settings.editor.display.soft_wrap.description")),
            SettingItem::new(
                ts!("settings.editor.display.whitespaces.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.show_whitespaces
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.show_whitespaces = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.show_whitespaces),
            )
            .description(ts!("settings.editor.display.whitespaces.description")),
            SettingItem::new(
                ts!("settings.editor.display.highlight_colors.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.highlight_colors
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.highlight_colors = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.highlight_colors),
            )
            .description(ts!("settings.editor.display.highlight_colors.description")),
            SettingItem::new(
                ts!("settings.editor.display.cursor_blink.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.cursor_blink
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.cursor_blink = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.cursor_blink),
            )
            .description(ts!(
                "settings.editor.display.cursor_blink.description",
                seconds = CURSOR_BLINK_IDLE_TIMEOUT.as_secs()
            )),
            SettingItem::new(
                ts!("settings.editor.display.word_count.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| entity.read(cx).settings.editor_settings.show_word_count
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.show_word_count = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.show_word_count),
            )
            .description(ts!("settings.editor.display.word_count.description")),
        ])
}
