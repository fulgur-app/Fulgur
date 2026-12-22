use super::{
    labels::word_count_item,
    state::{StatusBar, StatusBarEvent},
    widgets::{
        SyncButtonStyle, status_bar_button_factory, status_bar_right_item_factory,
        status_bar_sync_button, status_bar_toggle_button_factory,
    },
};
use crate::fulgur::{
    i18n::ts,
    languages::supported_languages::SupportedLanguage,
    settings::MarkdownPreviewMode,
    tab::Tab,
    ui::{
        icons::CustomIcon,
        log_view::log_toggle_available,
        tabs::editor_tab::{CsvViewMode, EditorTab},
    },
};
use gpui_kit::component::{ActiveTheme, Icon, StyledExt, h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Render,
    Role, StatefulInteractiveElement, Styled, TestSupportExt, Window, accesskit::Toggled, div,
    prelude::FluentBuilder,
};

impl Render for StatusBar {
    /// Render the status bar from the owning window's current state
    ///
    /// ### Arguments
    /// - `_window`: The window to render the status bar in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered status bar element
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(fulgur_entity) = self.fulgur.upgrade() else {
            return div().into_any_element();
        };
        let fulgur = fulgur_entity.read(cx);
        let active_tab = fulgur.active_tab(cx);
        let active_editor_tab = active_tab.and_then(Tab::as_editor);
        let labels = StatusBar::compute_labels(active_tab, cx);

        let jump_to_line_button = status_bar_button_factory(
            "status-jump-to-line",
            labels.line_col,
            cx.theme().border,
            cx.theme().muted,
        )
        .aria_label(ts!("menu.go.jump_to_line"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::JumpToLine);
            }),
        );
        let language_button = status_bar_button_factory(
            "status-language",
            labels.language_label,
            cx.theme().border,
            cx.theme().muted,
        )
        .aria_label(ts!("status_bar.select_language"))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::SelectLanguage);
            }),
        );
        let (preview_button, toolbar_button) = match active_editor_tab {
            None => (
                div().id("status-preview").test_support(),
                div().id("status-toolbar").test_support(),
            ),
            Some(active_editor_tab) => {
                let editor_id = active_editor_tab.id;
                let preview_active = match fulgur
                    .settings
                    .editor_settings
                    .markdown_settings
                    .preview_mode
                {
                    MarkdownPreviewMode::DedicatedTab => fulgur.tabs.iter().any(|t| {
                        matches!(t.read(cx), Tab::MarkdownPreview(p) if p.source_tab_id == editor_id)
                    }),
                    MarkdownPreviewMode::Panel => active_editor_tab.show_markdown_preview,
                };
                let preview_button = status_bar_toggle_button_factory(
                    "status-preview",
                    ts!("status_bar.preview"),
                    cx.theme().border,
                    cx.theme().muted,
                    preview_active,
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                        cx.emit(StatusBarEvent::ToggleMarkdownPreview);
                    }),
                );
                let toolbar_button = status_bar_toggle_button_factory(
                    "status-toolbar",
                    ts!("status_bar.toolbar"),
                    cx.theme().border,
                    cx.theme().muted,
                    active_editor_tab.show_markdown_toolbar,
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                        cx.emit(StatusBarEvent::ToggleMarkdownToolbar);
                    }),
                );
                (preview_button, toolbar_button)
            }
        };
        let is_large_file = active_editor_tab.is_some_and(|tab| tab.large_file);
        let current_language =
            active_editor_tab.map_or(SupportedLanguage::Plain, |tab| tab.language);
        let is_csv = current_language == SupportedLanguage::Csv;
        let csv_table_active =
            active_editor_tab.is_some_and(|tab| tab.csv_view_mode == CsvViewMode::Table);
        let csv_view_button = status_bar_toggle_button_factory(
            "status-csv-view",
            ts!("status_bar.table"),
            cx.theme().border,
            cx.theme().muted,
            csv_table_active,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::ToggleCsvView);
            }),
        );
        let log_path = active_editor_tab.and_then(|tab| tab.file_path().cloned());
        let log_toggle_visible = log_path.as_deref().is_some_and(log_toggle_available);
        let is_read_only = active_editor_tab.is_some_and(|tab| tab.read_only);
        let log_view_active = active_editor_tab.is_some_and(|tab| tab.log_view);
        let log_follow_active = active_editor_tab.is_some_and(|tab| tab.log_follow);
        let log_button = status_bar_toggle_button_factory(
            "status-log-view",
            ts!("status_bar.log"),
            cx.theme().border,
            cx.theme().muted,
            log_view_active,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::ToggleLogView);
            }),
        );
        let log_follow_button = status_bar_toggle_button_factory(
            "status-log-follow",
            ts!("status_bar.follow"),
            cx.theme().border,
            cx.theme().muted,
            log_follow_active,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::ToggleLogFollow);
            }),
        );
        let is_markdown = matches!(
            current_language,
            SupportedLanguage::Markdown | SupportedLanguage::MarkdownInline
        );
        let profiles = &fulgur
            .settings
            .app_settings
            .synchronization_settings
            .profiles;
        let (sync_button_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
        let profile_statuses = StatusBar::sync_profiles_tooltip_data(profiles, cx);
        let sync_button = status_bar_sync_button(
            SyncButtonStyle {
                connected_icon: Icon::new(CustomIcon::Zap),
                disconnected_icon: Icon::new(CustomIcon::ZapOff),
                border_color: cx.theme().border,
                connected_color: cx.theme().primary,
                connected_foreground_color: cx.theme().primary_foreground,
                connected_hover_color: cx.theme().primary_hover,
                disconnected_color: cx.theme().danger,
                disconnected_foreground_color: cx.theme().danger_foreground,
                disconnected_hover_color: cx.theme().danger_hover,
                connecting_color: cx.theme().warning,
                connecting_foreground_color: cx.theme().warning_foreground,
            },
            sync_button_state,
            show_spinner,
        )
        .id("sync-status-button")
        .role(Role::Button)
        .aria_label(sync_button_state.accessibility_label())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event, _window, cx| {
                cx.emit(StatusBarEvent::OpenShareSheet);
            }),
        )
        .when(!profile_statuses.is_empty(), move |this| {
            this.tooltip(move |window, cx| {
                let rows = profile_statuses.clone();
                Tooltip::element(move |_, cx| {
                    let mut container = v_flex().gap_1().py_1().px_1();
                    for (name, label) in &rows {
                        container = container.child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .child(ts!("status_bar.sync.profile_row", name = name)),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(label.clone()),
                                ),
                        );
                    }
                    container
                })
                .build(window, cx)
            })
        });
        let blocks_user_edits = active_editor_tab.is_some_and(EditorTab::blocks_user_edits);
        let line_ending_item = labels.line_ending.map(|line_ending| {
            if blocks_user_edits {
                return status_bar_right_item_factory(
                    line_ending.label().to_string(),
                    cx.theme().border,
                )
                .into_any_element();
            }
            let convert_label = ts!(
                "status_bar.convert_line_endings",
                style = line_ending.toggled().label()
            );
            status_bar_button_factory(
                "status-line-ending",
                line_ending.label(),
                cx.theme().border,
                cx.theme().muted,
            )
            .aria_label(convert_label.clone())
            .tooltip(move |window, cx| Tooltip::new(convert_label.clone()).build(window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                    cx.emit(StatusBarEvent::ToggleLineEnding);
                }),
            )
            .into_any_element()
        });
        let word_count_button = active_editor_tab
            .and_then(|tab| word_count_item(tab, fulgur.settings.editor_settings.show_word_count))
            .map(|item| {
                let toggle_label = ts!("status_bar.toggle_word_count");
                // The count itself shows that counting is on, so no checked background
                status_bar_button_factory(
                    "status-word-count",
                    item.label,
                    cx.theme().border,
                    cx.theme().muted,
                )
                .aria_toggled(Toggled::from(item.active))
                .tooltip(move |window, cx| Tooltip::new(toggle_label.clone()).build(window, cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                        cx.emit(StatusBarEvent::ToggleWordCount);
                    }),
                )
            });
        let color_picker_active = fulgur.color_picker_bar.read(cx).is_visible();
        let color_button = status_bar_toggle_button_factory(
            "status-color-picker",
            ts!("status_bar.color"),
            cx.theme().border,
            cx.theme().muted,
            color_picker_active,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _event: &MouseDownEvent, _window, cx| {
                cx.emit(StatusBarEvent::ToggleColorPicker);
            }),
        );
        h_flex()
            // Keep focus where it was: without this, the focusable window root claims every click
            .on_any_mouse_down(|_event, window, _cx| window.prevent_default())
            .justify_between()
            .bg(cx.theme().tab_bar)
            .py_0()
            .my_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .flex()
                    .justify_start()
                    .when(
                        fulgur
                            .settings
                            .app_settings
                            .synchronization_settings
                            .is_synchronization_activated,
                        |this| this.child(sync_button),
                    )
                    .when(!is_large_file, |this| this.child(language_button))
                    .when(is_markdown && !is_large_file, |this| {
                        this.child(preview_button)
                    })
                    .when(is_markdown && !is_read_only, |this| {
                        this.child(toolbar_button)
                    })
                    .when(is_csv && !is_large_file, |this| this.child(csv_view_button))
                    .when(log_toggle_visible, |this| this.child(log_button))
                    .when(log_view_active, |this| this.child(log_follow_button)),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .when_some(labels.not_loaded_label, |this, label| {
                        this.child(status_bar_right_item_factory(label, cx.theme().border))
                    })
                    .when(is_read_only, |this| {
                        this.child(status_bar_right_item_factory(
                            ts!("status_bar.read_only"),
                            cx.theme().border,
                        ))
                    })
                    .child(color_button)
                    .children(word_count_button)
                    .child(jump_to_line_button)
                    .child(status_bar_right_item_factory(
                        labels.encoding_label,
                        cx.theme().border,
                    ))
                    .children(line_ending_item),
            )
            .into_any_element()
    }
}
