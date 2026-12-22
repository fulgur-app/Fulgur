use crate::fulgur::Fulgur;
use crate::fulgur::files::file_operations::SaveContinuation;
use crate::fulgur::i18n::ts;
use gpui_kit::component::{
    WindowExt, button::Button, button::ButtonVariant, button::ButtonVariants, h_flex, v_flex,
};
use gpui_kit::{Context, InteractiveElement, ParentElement, SharedString, Styled, Window, div, px};

use std::rc::Rc;

use super::{ClosePlan, LargeFileCloseTarget};

/// The user's decision for one large-file close warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LargeFileCloseChoice {
    /// Save the tab (to disk, through Save As, or to its remote host) before continuing.
    Save,
    /// Continue without saving, dropping the unsaved changes.
    Discard,
    /// Abort the whole close.
    Cancel,
}

impl Fulgur {
    /// Show one large-file close warning in the window that owns the tab.
    ///
    /// ### Arguments
    /// - `target`: Stable window/tab identity and current content revision
    /// - `plan`: Remaining close work
    /// - `window`: The owning window
    /// - `cx`: The application context
    pub(super) fn show_large_file_close_dialog(
        &mut self,
        target: LargeFileCloseTarget,
        plan: ClosePlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entity = cx.entity().clone();
        let filename = self.tab_filename(target.tab_id, cx);
        window.open_alert_dialog(cx, move |modal, _, _| {
            let filename = filename.clone();
            let footer = {
                let entity = entity.clone();
                let plan = plan.clone();
                let make_button =
                    move |id: &'static str,
                          label: SharedString,
                          variant: ButtonVariant,
                          choice: LargeFileCloseChoice| {
                        let entity = entity.clone();
                        let plan = plan.clone();
                        Button::new(id)
                            .label(label)
                            .with_variant(variant)
                            .debug_selector(move || id.to_string())
                            .on_click(move |_, window, cx| {
                                let plan = plan.clone();
                                window.close_dialog(cx);
                                entity.update(cx, move |this, cx| {
                                    this.resolve_large_file_close_warning(
                                        choice, target, plan, window, cx,
                                    );
                                });
                            })
                    };
                h_flex()
                    .gap_2()
                    .justify_center()
                    .child(make_button(
                        "large-file-close-cancel",
                        ts!("common.cancel"),
                        ButtonVariant::Ghost,
                        LargeFileCloseChoice::Cancel,
                    ))
                    .child(make_button(
                        "large-file-close-discard",
                        ts!("dialog.large_file_close.discard"),
                        ButtonVariant::Danger,
                        LargeFileCloseChoice::Discard,
                    ))
                    .child(make_button(
                        "large-file-close-save",
                        ts!("common.save"),
                        ButtonVariant::Primary,
                        LargeFileCloseChoice::Save,
                    ))
            };
            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.large_file_close.title")),
                )
                .keyboard(true)
                .close_button(false)
                .child(
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(14.))
                                .child(ts!("dialog.large_file_close.too_large", file = filename)),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .child(ts!("dialog.large_file_close.warning")),
                        ),
                )
                .footer(footer)
        });
    }

    /// Apply one large-file close warning choice and resume the plan.
    ///
    /// ### Arguments
    /// - `choice`: The button the user clicked
    /// - `target`: The tab and revision shown by the dialog
    /// - `plan`: Remaining close work
    /// - `window`: The owning window
    /// - `cx`: The application context
    fn resolve_large_file_close_warning(
        &mut self,
        choice: LargeFileCloseChoice,
        target: LargeFileCloseTarget,
        mut plan: ClosePlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            LargeFileCloseChoice::Cancel => return,
            LargeFileCloseChoice::Discard => {
                if let Some(current) = self.large_file_close_target(target.tab_id, cx) {
                    plan.discarded.retain(|discarded| {
                        discarded.window_id != current.window_id
                            || discarded.tab_id != current.tab_id
                    });
                    plan.discarded.push(current);
                }
            }
            LargeFileCloseChoice::Save => {
                let resume: SaveContinuation = Rc::new(move |_, _, cx| {
                    let plan = plan.clone();
                    cx.defer(move |cx| Self::drive_close_plan(plan, cx));
                });
                self.save_tab_for_close(target.tab_id, resume, window, cx);
                return;
            }
        }
        cx.defer(move |cx| Self::drive_close_plan(plan, cx));
    }
}
