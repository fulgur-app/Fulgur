use super::state::StatusBarEvent;
use crate::fulgur::{Fulgur, files::line_ending::LineEnding, settings::MarkdownPreviewMode};
use gpui_kit::{Context, Window};

impl Fulgur {
    /// Dispatch a status bar event to the matching window-level handler
    ///
    /// ### Arguments
    /// - `event`: The status bar event to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn on_status_bar_event(
        &mut self,
        event: StatusBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            StatusBarEvent::JumpToLine => self.show_jump_to_line_dialog(window, cx),
            StatusBarEvent::SelectLanguage => self.render_select_language_sheet(window, cx),
            StatusBarEvent::ToggleMarkdownPreview => {
                if self.settings.editor_settings.markdown_settings.preview_mode
                    == MarkdownPreviewMode::DedicatedTab
                {
                    self.open_markdown_preview_tab(window, cx);
                } else {
                    self.update_active_editor_tab(cx, |active_editor_tab, cx| {
                        active_editor_tab.show_markdown_preview =
                            !active_editor_tab.show_markdown_preview;
                        cx.notify();
                    });
                    cx.notify();
                }
            }
            StatusBarEvent::ToggleMarkdownToolbar => {
                let shown = self
                    .get_active_editor_tab(cx)
                    .is_some_and(|editor_tab| editor_tab.show_markdown_toolbar);
                self.set_markdown_toolbar_shown(!shown, cx);
            }
            StatusBarEvent::ToggleCsvView => self.toggle_csv_view_mode(window, cx),
            StatusBarEvent::ToggleLogView => self.toggle_log_view(window, cx),
            StatusBarEvent::ToggleLogFollow => self.toggle_log_follow(window, cx),
            StatusBarEvent::OpenShareSheet => self.open_share_file_sheet(window, cx),
            StatusBarEvent::ToggleColorPicker => self.toggle_color_picker(window, cx),
            StatusBarEvent::ToggleLineEnding => {
                if let Some(current) = self.get_active_editor_tab(cx).map(|tab| tab.line_ending) {
                    self.convert_active_line_endings(current.toggled(), window, cx);
                }
            }
            StatusBarEvent::ToggleWordCount => self.toggle_word_count(cx),
            StatusBarEvent::ToggleSoftWrap => self.toggle_soft_wrap(window, cx),
        }
    }

    /// Switch word counting on or off for the active editor tab alone.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub(crate) fn toggle_word_count(&mut self, cx: &mut Context<Self>) {
        self.update_active_editor_tab(cx, |editor_tab, cx| {
            if editor_tab.word_count_available() {
                editor_tab.toggle_word_count(cx);
            }
        });
    }

    /// Switch soft wrap on or off for the active editor tab alone.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn toggle_soft_wrap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default_enabled = self.settings.editor_settings.soft_wrap;
        let toggled = self.update_active_editor_tab(cx, |editor_tab, cx| {
            let toggled = editor_tab.toggle_soft_wrap(default_enabled, window, cx);
            cx.notify();
            toggled
        });
        if toggled == Some(true) {
            // The choice is persisted, but emits no `InputEvent::Change`.
            crate::fulgur::state::schedule_session_autosave(cx);
        }
    }

    /// Convert the active editor tab's line endings, as a user edit.
    ///
    /// ### Arguments
    /// - `target`: The style to convert to
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn convert_active_line_endings(
        &mut self,
        target: LineEnding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let converted = self.update_active_editor_tab(cx, |editor_tab, cx| {
            let converted = editor_tab.convert_line_endings(target, window, cx);
            cx.notify();
            converted
        });
        if converted == Some(true) {
            // A style switch alone emits no `InputEvent::Change`.
            crate::fulgur::state::schedule_session_autosave(cx);
            cx.notify();
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::StatusBarEvent;
    use crate::test_support::setup_fulgur;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn test_status_bar_events_are_routed_to_the_window(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        let (status_bar, initial) = visual_cx.update(|_window, cx| {
            let this = fulgur.read(cx);
            (
                this.status_bar.clone(),
                this.active_color_picker_bar_visible(cx),
            )
        });
        visual_cx.update(|_window, cx| {
            status_bar.update(cx, |_, cx| cx.emit(StatusBarEvent::ToggleColorPicker));
        });
        visual_cx.run_until_parked();

        let after =
            visual_cx.update(|_window, cx| fulgur.read(cx).active_color_picker_bar_visible(cx));
        assert_eq!(after, !initial);
    }
}
