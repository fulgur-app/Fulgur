use crate::fulgur::ui::tabs::tab::TabId;
use std::{path::PathBuf, rc::Rc};

use gpui_kit::component::{
    WindowExt, button::ButtonVariant, dialog::AlertDialog, dialog::DialogButtonProps, v_flex,
};
use gpui_kit::{Context, ParentElement, SharedString, Styled, Window, div, px};

use crate::fulgur::files::file_operations::{DiskChangePolicy, EncodedSave, SnapshotFingerprint};
use crate::fulgur::{Fulgur, i18n::ts, ui::components_utils::UTF_8};

/// Why a save cannot write the buffer faithfully in the tab's encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LossySaveReason {
    /// The buffer holds characters the named encoding cannot represent
    Unrepresentable(String),
    /// The file held undecodable bytes, replaced with U+FFFD when it was read
    LossyDecode,
}

impl LossySaveReason {
    /// The dialog title for this reason.
    ///
    /// ### Returns
    /// - `SharedString`: The title text, in the active user interface language
    fn title(&self) -> SharedString {
        match self {
            Self::Unrepresentable(_) => ts!("dialog.lossy_save.title.unrepresentable"),
            Self::LossyDecode => ts!("dialog.lossy_save.title.lossy_decode"),
        }
    }

    /// The sentence explaining what would be lost.
    ///
    /// ### Returns
    /// - `SharedString`: The explanation shown first in the dialog body
    fn explanation(&self) -> SharedString {
        match self {
            Self::Unrepresentable(encoding) => ts!(
                "dialog.lossy_save.explanation.unrepresentable",
                encoding = encoding
            ),
            Self::LossyDecode => ts!("dialog.lossy_save.explanation.lossy_decode"),
        }
    }

    /// The question asking the user to confirm the UTF-8 write.
    ///
    /// ### Returns
    /// - `SharedString`: The confirmation question shown under the explanation
    fn question(&self) -> SharedString {
        match self {
            Self::Unrepresentable(_) => ts!("dialog.lossy_save.question.unrepresentable"),
            Self::LossyDecode => ts!("dialog.lossy_save.question.lossy_decode"),
        }
    }

    /// The variant of the confirm button, which also decides what Enter does on opening.
    ///
    /// ### Returns
    /// - `ButtonVariant`: `Danger` when saving destroys the original bytes, so the dialog
    ///   opens on Cancel, `Primary` when only the encoding changes
    fn confirm_variant(&self) -> ButtonVariant {
        match self {
            Self::Unrepresentable(_) => ButtonVariant::Primary,
            Self::LossyDecode => ButtonVariant::Danger,
        }
    }
}

/// Lay out a lossy-save confirmation: title, explanation and the UTF-8 buttons.
///
/// ### Arguments
/// - `modal`: The alert dialog to fill
/// - `reason`: Why the save cannot be written faithfully
///
/// ### Returns
/// - `AlertDialog`: The dialog with its content and buttons, without handlers
fn lossy_save_alert(modal: AlertDialog, reason: &LossySaveReason) -> AlertDialog {
    modal
        .title(div().text_size(px(16.)).child(reason.title()))
        .keyboard(true)
        .button_props(
            DialogButtonProps::default()
                .show_cancel(true)
                .cancel_text(ts!("common.cancel"))
                .cancel_variant(ButtonVariant::Secondary)
                .ok_text(ts!("dialog.lossy_save.confirm"))
                .ok_variant(reason.confirm_variant()),
        )
        .close_button(false)
        .child(
            v_flex()
                .gap_2()
                .child(reason.explanation())
                .child(reason.question()),
        )
        .on_cancel(|_, _, _| true)
}

impl Fulgur {
    /// Show a confirmation dialog when saving would lose data through encoding.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable id of the tab being saved
    /// - `reason`: Why the tab cannot be saved faithfully in its encoding
    /// - `window`: The window to show the dialog in
    /// - `cx`: The application context
    pub(crate) fn show_lossy_save_dialog(
        tab_id: TabId,
        reason: LossySaveReason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entity = cx.entity().clone();
        window.open_alert_dialog(cx, move |modal, _, _| {
            let entity_for_ok = entity.clone();
            lossy_save_alert(modal, &reason).on_ok(move |_, window, cx| {
                entity_for_ok.update(cx, |this, cx| {
                    this.update_editor_tab(tab_id, cx, |editor_tab, _| {
                        editor_tab.encoding = UTF_8.to_string();
                        editor_tab.lossy_decode = false;
                    });
                    this.save_editor_tab(tab_id, DiskChangePolicy::Prompt, None, window, cx);
                });
                true
            })
        });
    }

    /// Show a confirmation dialog when "Save as" would lose data through encoding.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable id of the tab being saved
    /// - `path`: The chosen destination path
    /// - `snapshot`: The editor text in file form, as UTF-8 bytes written on
    ///   confirm, with its identity
    /// - `reason`: Why the tab cannot be saved faithfully in its encoding
    /// - `window`: The window to show the dialog in
    /// - `cx`: The application context
    pub(crate) fn show_lossy_save_as_dialog(
        tab_id: TabId,
        path: PathBuf,
        snapshot: (Vec<u8>, SnapshotFingerprint),
        reason: LossySaveReason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entity = cx.entity().clone();
        // The builder runs on every render, so it must share the buffer rather than copy it.
        let (utf8_bytes, fingerprint) = snapshot;
        let utf8_bytes: Rc<[u8]> = utf8_bytes.into();
        window.open_alert_dialog(cx, move |modal, _, _| {
            let entity_for_ok = entity.clone();
            let path = path.clone();
            let utf8_bytes = Rc::clone(&utf8_bytes);
            lossy_save_alert(modal, &reason).on_ok(move |_, window, cx| {
                entity_for_ok.update(cx, |this, cx| {
                    let encoded = EncodedSave {
                        bytes: utf8_bytes.to_vec(),
                        encoding: UTF_8.to_string(),
                        fingerprint,
                    };
                    this.finalize_save_as(tab_id, &path, encoded, None, window, cx);
                });
                true
            })
        });
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
