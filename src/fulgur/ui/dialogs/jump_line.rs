use crate::fulgur::ui::dialogs::initial_focus::OpenAlertDialogWithFocus;
use gpui_kit::component::{button::ButtonVariant, dialog::DialogButtonProps, input::Input};
use gpui_kit::{Context, Focusable, ParentElement, Styled, Window, div, px};

use crate::fulgur::{Fulgur, editor_tab, i18n::ts};

impl Fulgur {
    /// Show the jump to line dialog
    ///
    /// ### Arguments
    /// - `window`: The window to show the dialog in
    /// - `cx`: The application context
    pub fn show_jump_to_line_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.jump_to_line_input.update(cx, |input_state, cx| {
            input_state.set_placeholder(ts!("dialog.jump_to_line.placeholder"), window, cx);
            input_state.set_value("", window, cx);
            cx.notify();
        });
        let jump_to_line_input = self.jump_to_line_input.clone();
        let entity = cx.entity().clone();
        let initial_focus = jump_to_line_input.read(cx).focus_handle(cx);
        window.open_alert_dialog_with_focus(initial_focus, cx, move |modal, _window, _cx| {
            let jump_to_line_input_clone = jump_to_line_input.clone();
            let entity_for_ok = entity.clone();
            let entity_for_cancel = entity.clone();
            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.jump_to_line.title")),
                )
                .keyboard(true)
                .button_props(
                    DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(ts!("common.cancel"))
                        .cancel_variant(ButtonVariant::Secondary)
                        .ok_text(ts!("dialog.jump_to_line.confirm"))
                        .ok_variant(ButtonVariant::Primary),
                )
                .close_button(false)
                .child(Input::new(&jump_to_line_input))
                .on_ok(move |_, _window, cx| {
                    let text = jump_to_line_input_clone.read(cx).value();
                    let jump_result = editor_tab::extract_line_number(&text);
                    let is_ok = jump_result.is_ok();
                    entity_for_ok.update(cx, |this, cx| {
                        if let Ok(jump) = jump_result {
                            this.pending_jump = Some(jump);
                            cx.notify();
                        } else {
                            this.pending_jump = None;
                        }
                    });

                    is_ok
                })
                .on_cancel(move |_, _, cx| {
                    entity_for_cancel.update(cx, |_this, cx| {
                        cx.notify();
                    });
                    true
                })
        });
    }

    /// Handle pending jump-to-line action
    ///
    /// ### Arguments
    /// - `window`: The window containing the editor
    /// - `cx`: The application context
    pub fn handle_pending_jump_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(jump) = self.pending_jump.take() {
            self.update_active_editor_tab(cx, |editor_tab, cx| {
                editor_tab.jump_to_line(window, cx, jump);
            });
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {

    use crate::fulgur::ui::tabs::editor_tab::Jump;
    use gpui_kit::TestAppContext;

    use crate::test_support::setup_fulgur_with_root as setup_fulgur;

    // ========== handle_pending_jump_to_line tests ==========

    #[gpui_kit::test]
    fn test_handle_pending_jump_consumes_pending_jump(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.pending_jump = Some(Jump {
                    line: 0,
                    character: None,
                });
                this.handle_pending_jump_to_line(window, cx);
            });
        });
        let pending = fulgur.read_with(&visual_cx, |this, _| this.pending_jump.is_some());
        assert!(!pending, "pending_jump should be consumed after handling");
    }

    #[gpui_kit::test]
    fn test_handle_pending_jump_applies_cursor_line(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        // Set multi-line content in the active editor tab
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.tabs
                    .first()
                    .expect("expected at least one tab")
                    .clone()
                    .update(cx, |tab, cx| {
                        if let Some(editor_tab) = tab.as_editor_mut() {
                            editor_tab.content.update(cx, |input, cx| {
                                input.set_value("line one\nline two\nline three", window, cx);
                            });
                        }
                    });
            });
        });
        // Jump to line 2 (0-indexed: line = 1)
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.pending_jump = Some(Jump {
                    line: 1,
                    character: None,
                });
                this.handle_pending_jump_to_line(window, cx);
            });
        });
        let cursor_line = fulgur.read_with(&visual_cx, |this, cx| {
            this.tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map(|e| e.content.read(cx).cursor_position().line)
        });
        assert_eq!(cursor_line, Some(1), "cursor should be on line index 1");
    }

    #[gpui_kit::test]
    fn test_handle_pending_jump_is_noop_without_pending_jump(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        // No pending_jump set, handler should do nothing
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.handle_pending_jump_to_line(window, cx);
            });
        });
        let cursor_line = fulgur.read_with(&visual_cx, |this, cx| {
            this.tabs
                .first()
                .and_then(|t| t.read(cx).as_editor())
                .map(|e| e.content.read(cx).cursor_position().line)
        });
        assert_eq!(
            cursor_line,
            Some(0),
            "cursor should remain at line 0 when no jump pending"
        );
    }

    #[gpui_kit::test]
    fn test_handle_pending_jump_is_noop_without_active_tab(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.active_tab_id = None;
                this.pending_jump = Some(Jump {
                    line: 5,
                    character: None,
                });
                this.handle_pending_jump_to_line(window, cx);
            });
        });
        // pending_jump was set but there was no active tab, it should have been consumed (taken) but not applied
        let pending = fulgur.read_with(&visual_cx, |this, _| this.pending_jump.is_some());
        assert!(
            !pending,
            "pending_jump should be consumed even without an active tab"
        );
    }
}
