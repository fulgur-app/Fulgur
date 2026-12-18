use crate::fulgur::{
    Fulgur,
    i18n::ts,
    settings::{EditorSettings, MarkdownPreviewMode},
};
use gpui_kit::component::setting::{SettingField, SettingGroup, SettingItem};
use gpui_kit::{App, Entity, SharedString};

/// Create the Markdown group of the Editor settings page
///
/// ### Arguments
/// - `entity`: The Fulgur entity
/// - `default_editor_settings`: The default editor settings, used for reset values
///
/// ### Returns
/// - `SettingGroup`: The Markdown settings group
pub(super) fn markdown_group(
    entity: &Entity<Fulgur>,
    default_editor_settings: &EditorSettings,
) -> SettingGroup {
    SettingGroup::new()
        .title(ts!("settings.editor.markdown.title"))
        .items(vec![
            SettingItem::new(
                ts!("settings.editor.markdown.preview_mode.title"),
                SettingField::dropdown(
                    vec![
                        (
                            "dedicated_tab".into(),
                            ts!("settings.editor.markdown.preview_mode.dedicated_tab"),
                        ),
                        (
                            "panel".into(),
                            ts!("settings.editor.markdown.preview_mode.panel"),
                        ),
                    ],
                    {
                        let entity = entity.clone();
                        move |cx: &App| match entity
                            .read(cx)
                            .settings
                            .editor_settings
                            .markdown_settings
                            .preview_mode
                        {
                            MarkdownPreviewMode::DedicatedTab => "dedicated_tab".into(),
                            MarkdownPreviewMode::Panel => "panel".into(),
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: SharedString, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings.editor_settings.markdown_settings.preview_mode =
                                    match val.as_ref() {
                                        "panel" => MarkdownPreviewMode::Panel,
                                        _ => MarkdownPreviewMode::DedicatedTab,
                                    };
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(SharedString::from("dedicated_tab")),
            )
            .description(ts!("settings.editor.markdown.preview_mode.description")),
            SettingItem::new(
                ts!("settings.editor.markdown.show_preview.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| {
                            entity
                                .read(cx)
                                .settings
                                .editor_settings
                                .markdown_settings
                                .show_markdown_preview
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings
                                    .editor_settings
                                    .markdown_settings
                                    .show_markdown_preview = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(
                    default_editor_settings
                        .markdown_settings
                        .show_markdown_preview,
                ),
            )
            .description(ts!("settings.editor.markdown.show_preview.description")),
            SettingItem::new(
                ts!("settings.editor.markdown.remote_images.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| {
                            entity
                                .read(cx)
                                .settings
                                .editor_settings
                                .markdown_settings
                                .load_remote_images
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings
                                    .editor_settings
                                    .markdown_settings
                                    .load_remote_images = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.markdown_settings.load_remote_images),
            )
            .description(ts!("settings.editor.markdown.remote_images.description")),
            SettingItem::new(
                ts!("settings.editor.markdown.show_toolbar.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| {
                            entity
                                .read(cx)
                                .settings
                                .editor_settings
                                .markdown_settings
                                .show_markdown_toolbar
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings
                                    .editor_settings
                                    .markdown_settings
                                    .show_markdown_toolbar = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(
                    default_editor_settings
                        .markdown_settings
                        .show_markdown_toolbar,
                ),
            )
            .description(ts!("settings.editor.markdown.show_toolbar.description")),
            SettingItem::new(
                ts!("settings.editor.markdown.limit_width.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| {
                            entity
                                .read(cx)
                                .settings
                                .editor_settings
                                .markdown_settings
                                .limit_preview_width
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings
                                    .editor_settings
                                    .markdown_settings
                                    .limit_preview_width = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(
                    default_editor_settings
                        .markdown_settings
                        .limit_preview_width,
                ),
            )
            .description(ts!("settings.editor.markdown.limit_width.description")),
            SettingItem::new(
                ts!("settings.editor.markdown.frontmatter.title"),
                SettingField::switch(
                    {
                        let entity = entity.clone();
                        move |cx: &App| {
                            entity
                                .read(cx)
                                .settings
                                .editor_settings
                                .markdown_settings
                                .render_frontmatter
                        }
                    },
                    {
                        let entity = entity.clone();
                        move |val: bool, cx: &mut App| {
                            entity.update(cx, |this, cx| {
                                this.settings
                                    .editor_settings
                                    .markdown_settings
                                    .render_frontmatter = val;
                                let _ = this.update_and_propagate_settings(cx);
                            });
                        }
                    },
                )
                .default_value(default_editor_settings.markdown_settings.render_frontmatter),
            )
            .description(ts!("settings.editor.markdown.frontmatter.description")),
        ])
}
