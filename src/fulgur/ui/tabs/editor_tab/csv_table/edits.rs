//! Single header/cell editing and the modal edit dialog.

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::dialogs::initial_focus::OpenAlertDialogWithFocus;
use gpui_kit::component::{
    button::ButtonVariant,
    dialog::DialogButtonProps,
    input::{Textarea, TextareaState},
    table::TableState,
};
use gpui_kit::{
    App, AppContext, Context, Entity, Focusable, ParentElement, Styled, Window, div, px,
};

use super::{CsvTableDelegate, EditTarget};

/// Number of rows the edit dialog's input grows to before it scrolls.
const MAX_EDIT_INPUT_ROWS: usize = 8;

impl CsvTableDelegate {
    /// Create the input of the edit dialog.
    ///
    /// ### Description
    /// A single-line `InputState` drops tabs and line breaks, which are data in a quoted cell, so
    /// the input is a textarea: Enter confirms the dialog and Shift+Enter inserts a line break.
    ///
    /// ### Arguments
    /// - `window`: The window the table is created in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Entity<TextareaState>`: The reusable input of the edit dialog
    pub(in crate::fulgur::ui::tabs::editor_tab) fn new_edit_input(
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<TextareaState> {
        cx.new(|cx| {
            let mut state = TextareaState::new(window, cx).auto_grow(1, MAX_EDIT_INPUT_ROWS);
            state.set_submit_on_enter(true, cx);
            state
        })
    }

    /// Read the current value targeted by an edit dialog.
    ///
    /// ### Arguments
    /// - `target`: The header or cell to read (data indices)
    ///
    /// ### Returns
    /// - `String`: The current value, or an empty string if out of bounds
    fn value_at(&self, target: EditTarget) -> String {
        Self::value_at_in(&self.headers, &self.rows, target)
    }

    /// Read the value at a header or cell from a plain headers/rows model.
    ///
    /// ### Arguments
    /// - `headers`: The column headers
    /// - `rows`: The data rows
    /// - `target`: The header or cell to read (data indices)
    ///
    /// ### Returns
    /// - `String`: The current value, or an empty string if out of bounds
    pub(super) fn value_at_in(
        headers: &[String],
        rows: &[Vec<String>],
        target: EditTarget,
    ) -> String {
        match target {
            EditTarget::Header(col) => headers.get(col).cloned().unwrap_or_default(),
            EditTarget::Cell(row, col) => rows
                .get(row)
                .and_then(|cells| cells.get(col))
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// Open the modal edit dialog for a header or cell, unless the buffer is read-only.
    ///
    /// ### Description
    /// Confirming the dialog without changing the value leaves the cell and the buffer untouched.
    ///
    /// ### Arguments
    /// - `target`: The header or cell being edited (data indices)
    /// - `window`: The active window
    /// - `cx`: The table state context
    pub(super) fn open_edit_dialog(
        &self,
        target: EditTarget,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        if !self.content.read(cx).is_editable() {
            return;
        }
        let current = self.value_at(target);
        let input = self.dialog_input.clone();
        input.update(cx, |state, cx| {
            state.set_value(current, window, cx);
            let end = state.text().len();
            state.set_selected_range(end..end, cx);
            cx.notify();
        });
        let shown = input.read(cx).value();

        let table = cx.entity();
        let title = match target {
            EditTarget::Header(_) => ts!("dialog.csv_edit.header_title"),
            EditTarget::Cell(_, _) => ts!("dialog.csv_edit.cell_title"),
        };

        let initial_focus = input.read(cx).focus_handle(cx);
        window.open_alert_dialog_with_focus(initial_focus, cx, move |dialog, _window, _cx| {
            let input_for_ok = input.clone();
            let table_for_ok = table.clone();
            let shown_for_ok = shown.clone();
            dialog
                .title(div().text_size(px(16.)).child(title.clone()))
                .keyboard(true)
                .button_props(
                    DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(ts!("common.cancel"))
                        .cancel_variant(ButtonVariant::Secondary)
                        .ok_text(ts!("common.ok"))
                        .ok_variant(ButtonVariant::Primary),
                )
                .close_button(false)
                .child(Textarea::new(&input))
                .on_ok(move |_, window, cx| {
                    let value = input_for_ok.read(cx).value();
                    if value == shown_for_ok {
                        return true;
                    }
                    let value = value.to_string();
                    table_for_ok.update(cx, |state, cx| {
                        state.delegate_mut().apply_edit(target, value, window, cx);
                    });
                    true
                })
        });
    }

    /// Write an edited value back into the model and the canonical buffer.
    ///
    /// ### Arguments
    /// - `target`: The header or cell being edited (data indices)
    /// - `value`: The new value
    /// - `window`: The active window
    /// - `cx`: The table state context
    pub(super) fn apply_edit(
        &mut self,
        target: EditTarget,
        value: String,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.edit_and_commit(window, cx, |this| {
            Self::apply_edit_in(&mut this.headers, &mut this.rows, target, value);
            true
        });
    }

    /// Write an edited value into a plain headers/rows model, ignoring
    /// out-of-bounds targets.
    ///
    /// ### Arguments
    /// - `headers`: The column headers
    /// - `rows`: The data rows
    /// - `target`: The header or cell being edited (data indices)
    /// - `value`: The new value
    pub(super) fn apply_edit_in(
        headers: &mut [String],
        rows: &mut [Vec<String>],
        target: EditTarget,
        value: String,
    ) {
        match target {
            EditTarget::Header(col) => {
                if let Some(header) = headers.get_mut(col) {
                    *header = value;
                }
            }
            EditTarget::Cell(row, col) => {
                let Some(cells) = rows.get_mut(row) else {
                    return;
                };
                if col >= headers.len() || (col >= cells.len() && value.is_empty()) {
                    return;
                }
                if col >= cells.len() {
                    cells.resize(col + 1, String::new());
                }
                cells[col] = value;
            }
        }
    }
}
