mod context_menu;
mod markdown_links;
#[cfg(all(test, feature = "gpui-test-support"))]
mod markdown_panel_interaction_tests;
mod markdown_preview;
/// Rendering regressions for the Markdown preview.
#[cfg(all(test, feature = "gpui-test-support"))]
mod markdown_preview_tests;

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::tabs::markdown_preview_source::MarkdownPreviewSource;
use crate::fulgur::ui::tabs::settings_tab::SettingsTab;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::ui::window_blur;
use crate::fulgur::{
    Fulgur, editor_tab, languages::supported_languages::SupportedLanguage, tab::Tab,
};
use gpui_kit::component::{
    ActiveTheme, WindowExt,
    input::{Editor, EditorState},
    notification::NotificationType,
    resizable::{h_resizable, resizable_panel},
    scroll::ScrollableElement,
    table::{DataTable, TableState},
    v_flex,
};
use gpui_kit::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, MouseDownEvent, ParentElement,
    Styled, TestSupportExt, Window, div, px,
};

impl Fulgur {
    /// Render the content area (editor or settings)
    ///
    /// ### Arguments
    /// - `active_tab_index`: The index of the active tab (if any)
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `AnyElement`: The rendered content area element (wrapped in `AnyElement`)
    pub(super) fn render_content_area(
        &mut self,
        active_tab_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        enum ActiveTabRenderData {
            Editor {
                tab: Entity<Tab>,
                tab_id: TabId,
                language: SupportedLanguage,
                show_markdown_preview: bool,
                large_file: bool,
                content: Entity<EditorState>,
                csv_view_mode: editor_tab::CsvViewMode,
                csv_table: Option<Entity<TableState<editor_tab::CsvTableDelegate>>>,
                blocks_user_edits: bool,
            },
            Settings(SettingsTab),
            MarkdownPreview {
                preview: Entity<MarkdownPreviewSource>,
            },
        }

        // A CSV tab in table mode needs its grid built before we snapshot the
        // tab read-only below. This only parses when the table is missing (first
        // show, or dropped by an external edit). When the parse is lossy,
        // `ensure_csv_table` falls back to text mode and returns a warning to
        // surface to the user.
        let csv_table_warning = if let Some(active_index) = active_tab_index
            && let Some(tab_entity) = self.tabs.get(active_index).cloned()
        {
            tab_entity.update(cx, |tab, cx| match tab {
                Tab::Editor(editor_tab)
                    if editor_tab.language == SupportedLanguage::Csv
                        && editor_tab.csv_view_mode == editor_tab::CsvViewMode::Table =>
                {
                    editor_tab.ensure_csv_table(window, cx)
                }
                _ => None,
            })
        } else {
            None
        };
        if let Some(message) = csv_table_warning {
            window.push_notification((NotificationType::Warning, message), cx);
        }

        let tabs_ref = &self.tabs;
        let active_tab = active_tab_index.and_then(|active_index| {
            tabs_ref.get(active_index).map(|tab| match tab.read(cx) {
                Tab::Editor(editor_tab) => ActiveTabRenderData::Editor {
                    tab: tab.clone(),
                    tab_id: editor_tab.id,
                    language: editor_tab.language,
                    show_markdown_preview: editor_tab.show_markdown_preview,
                    large_file: editor_tab.large_file,
                    content: editor_tab.content.clone(),
                    csv_view_mode: editor_tab.csv_view_mode,
                    csv_table: editor_tab.csv_table.clone(),
                    blocks_user_edits: editor_tab.blocks_user_edits(),
                },
                Tab::Settings(settings_tab) => ActiveTabRenderData::Settings(settings_tab.clone()),
                Tab::MarkdownPreview(preview_tab) => ActiveTabRenderData::MarkdownPreview {
                    preview: preview_tab.preview.clone(),
                },
            })
        });

        if let Some(tab) = active_tab {
            match tab {
                ActiveTabRenderData::Editor {
                    tab,
                    tab_id,
                    language,
                    show_markdown_preview,
                    large_file,
                    content,
                    csv_view_mode,
                    csv_table,
                    blocks_user_edits,
                } => {
                    if language == SupportedLanguage::Csv
                        && csv_view_mode == editor_tab::CsvViewMode::Table
                        && let Some(table) = csv_table
                    {
                        return v_flex()
                            .w_full()
                            .flex_1()
                            .child(DataTable::new(&table).bordered(true).stripe(true))
                            .into_any_element();
                    }

                    let editor_input = Editor::new(&content)
                        .aria_label(ts!("content_area.editor"))
                        .readonly(blocks_user_edits)
                        .bordered(false)
                        .bg(window_blur::editor_fill(cx))
                        .rounded_none()
                        .p_0()
                        .h_full()
                        .font_family(self.settings.editor_settings.font_family.clone())
                        .text_size(px(self.settings.editor_settings.font_size));
                    let capture_right_click =
                        cx.listener(|this, event: &MouseDownEvent, window, cx| {
                            this.on_editor_right_click(event, window, cx);
                        });
                    let shows_markdown_panel = language == SupportedLanguage::Markdown
                        && show_markdown_preview
                        && !large_file
                        && self.settings.editor_settings.markdown_settings.preview_mode
                            == crate::fulgur::settings::MarkdownPreviewMode::Panel;
                    if !shows_markdown_panel {
                        self.release_markdown_panel_preview_of(tab_id, cx);
                    }
                    if shows_markdown_panel
                        && let Some(markdown_preview) = self.ensure_markdown_panel_preview(&tab, cx)
                    {
                        let text_view = self
                            .markdown_preview_text_view(&markdown_preview, cx)
                            .flex_none()
                            .py_0()
                            .px_2();
                        let preview = self
                            .layout_markdown_preview(text_view)
                            .bg(window_blur::content_fill(cx.theme().muted, cx))
                            .into_any_element();
                        return v_flex()
                            .w_full()
                            .flex_1()
                            .child(
                                h_resizable("markdown-preview-container")
                                    .child(
                                        resizable_panel().child(
                                            div()
                                                .id("markdown-editor")
                                                .test_support()
                                                .size_full()
                                                .capture_any_mouse_down(capture_right_click)
                                                .child(editor_input),
                                        ),
                                    )
                                    .child(
                                        resizable_panel()
                                            .child(self.wrap_markdown_preview(preview, cx)),
                                    ),
                            )
                            .into_any_element();
                    }
                    return v_flex()
                        .w_full()
                        .flex_1()
                        .capture_any_mouse_down(capture_right_click)
                        .child(editor_input)
                        .into_any_element();
                }
                ActiveTabRenderData::Settings(settings_tab) => {
                    return v_flex()
                        .id("settings-tab-scrollable")
                        .w_full()
                        .flex_1()
                        .bg(window_blur::content_fill(cx.theme().background, cx))
                        .overflow_y_scrollbar()
                        .child(self.render_settings(&settings_tab, window, cx))
                        .into_any_element();
                }
                ActiveTabRenderData::MarkdownPreview { preview } => {
                    let text_view = self.markdown_preview_text_view(&preview, cx).py_2().px_4();
                    let preview = self.layout_markdown_preview(text_view).into_any_element();
                    return v_flex()
                        .w_full()
                        .flex_1()
                        .bg(window_blur::content_fill(cx.theme().background, cx))
                        .child(self.wrap_markdown_preview(preview, cx))
                        .into_any_element();
                }
            }
        }
        v_flex()
            .w_full()
            .flex_1()
            .bg(window_blur::content_fill(cx.theme().background, cx))
            .into_any_element()
    }
}
