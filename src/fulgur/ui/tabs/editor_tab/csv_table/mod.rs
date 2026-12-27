//! The table delegate backing the CSV grid view.

mod columns;
mod delegate;
mod edits;
mod fit;
mod rows;
#[cfg(test)]
mod tests;

use std::ops::Range;

use gpui_kit::component::{
    WindowExt,
    input::{EditorState, Rope, TextareaState},
    notification::NotificationType,
    table::{Column, TableEvent, TableState},
};
use gpui_kit::{App, Context, Entity, SharedString, Window, px};

use super::replace_editor_text_undoable;
use crate::fulgur::files::csv_support::{CsvData, CsvDialect, header_record, serialize_csv};
use crate::fulgur::i18n::ts;

/// Fixed width of the synthetic row-number column.
const ROW_NUMBER_COLUMN_WIDTH: f32 = 52.0;
/// Approximate rendered width of a single character, used to size columns.
const CELL_CHARACTER_WIDTH: f32 = 7.5;
/// Horizontal padding added to a column's content width.
const CELL_PADDING_WIDTH: f32 = 24.0;
/// Minimum width a data column is allowed to shrink to.
const MIN_COLUMN_WIDTH: f32 = 60.0;
/// Maximum width a data column is allowed to grow to.
const MAX_COLUMN_WIDTH: f32 = 500.0;

/// Identifies which value a CSV edit dialog is targeting (data indices).
#[derive(Debug, Clone, Copy)]
enum EditTarget {
    /// The header of the data column at the given index.
    Header(usize),
    /// The cell at the given `(row, data column)` index.
    Cell(usize, usize),
}

/// The most recent selection made in the table, in grid coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CsvSelection {
    /// A single cell at `(row, grid column)`.
    Cell(usize, usize),
    /// A whole column at the given grid column index.
    Column(usize),
    /// A whole row at the given row index.
    Row(usize),
}

/// A [`TableDelegate`] that renders and edits CSV data over a canonical buffer.
pub struct CsvTableDelegate {
    /// The column headers, padded to the widest row.
    headers: Vec<String>,
    /// The header record's field count in the document, kept in step with
    /// column edits so the padding in `headers` is never written back.
    header_len: usize,
    rows: Vec<Vec<String>>,
    columns: Vec<Column>,
    dialect: CsvDialect,
    content: Entity<EditorState>,
    /// The buffer text the model mirrors: the text it was parsed from, then the
    /// text of its last commit.
    synced_text: Rope,
    dialog_input: Entity<TextareaState>,
    /// The most recent selection event received via `attach_selection_tracking`.
    last_selection: Option<CsvSelection>,
    /// The row range the table last reported as visible.
    visible_rows: Range<usize>,
    /// Number of this delegate's buffer commits whose `InputEvent::Change` has
    /// not reached the tab's content subscription yet, so the subscription can
    /// tell the table's own commits from external edits.
    pending_own_commits: usize,
}

impl CsvTableDelegate {
    /// Build a delegate from parsed CSV data.
    ///
    /// ### Arguments
    /// - `data`: The parsed headers and rows
    /// - `dialect`: The source document's dialect, reused when serializing back to text
    /// - `content`: The canonical `EditorState` buffer to write edits back into
    /// - `source`: The buffer text `data` was parsed from
    /// - `dialog_input`: A reusable input entity for the edit dialog
    ///
    /// ### Returns
    /// - `CsvTableDelegate`: The constructed delegate
    pub fn new(
        data: CsvData,
        dialect: CsvDialect,
        content: Entity<EditorState>,
        source: Rope,
        dialog_input: Entity<TextareaState>,
    ) -> Self {
        let columns = Self::compute_columns(&data.headers, &data.rows);
        Self {
            headers: data.headers,
            header_len: data.header_len,
            rows: data.rows,
            columns,
            dialect,
            content,
            synced_text: source,
            dialog_input,
            last_selection: None,
            visible_rows: 0..0,
            pending_own_commits: 0,
        }
    }

    /// Record the table's selection events on the delegate.
    ///
    /// ### Arguments
    /// - `table`: The freshly built table state entity to observe
    /// - `cx`: The application context
    pub(super) fn attach_selection_tracking(table: &Entity<TableState<Self>>, cx: &mut App) {
        cx.subscribe(table, |table, event: &TableEvent, cx| {
            let selection = match event {
                TableEvent::SelectCell(row_ix, col_ix) => {
                    Some(CsvSelection::Cell(*row_ix, *col_ix))
                }
                TableEvent::SelectColumn(col_ix) => Some(CsvSelection::Column(*col_ix)),
                TableEvent::SelectRow(row_ix) => Some(CsvSelection::Row(*row_ix)),
                TableEvent::ClearSelection => None,
                _ => return,
            };
            table.update(cx, |state, _| {
                state.delegate_mut().last_selection = selection;
            });
        })
        .detach();
    }

    /// Build the grid columns: a synthetic row-number column plus one column
    /// per header sized to its widest value (clamped to `MAX_COLUMN_WIDTH`).
    ///
    /// ### Arguments
    /// - `headers`: The header strings
    /// - `rows`: The data rows, used to measure content widths
    ///
    /// ### Returns
    /// - `Vec<Column>`: The row-number column followed by one column per header
    fn compute_columns(headers: &[String], rows: &[Vec<String>]) -> Vec<Column> {
        let mut columns = Vec::with_capacity(headers.len() + 1);
        columns.push(
            Column::new(
                SharedString::from("csv-row-number"),
                SharedString::default(),
            )
            .width(px(ROW_NUMBER_COLUMN_WIDTH))
            .resizable(false)
            .movable(false)
            .selectable(false)
            .text_center(),
        );

        for (index, header) in headers.iter().enumerate() {
            let mut max_chars = header.chars().count();
            for row in rows {
                if let Some(cell) = row.get(index) {
                    max_chars = max_chars.max(cell.chars().count());
                }
            }
            #[allow(clippy::cast_precision_loss)]
            let width = ((max_chars as f32) * CELL_CHARACTER_WIDTH + CELL_PADDING_WIDTH)
                .clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH);
            columns.push(
                Column::new(
                    SharedString::from(format!("csv-col-{index}")),
                    SharedString::from(header.clone()),
                )
                .width(px(width)),
            );
        }
        columns
    }

    /// Recompute the columns from the current headers and rows.
    fn refresh_columns(&mut self) {
        self.columns = Self::compute_columns(&self.headers, &self.rows);
    }

    /// Resolve a selection to a row index.
    ///
    /// ### Arguments
    /// - `selection`: The most recent selection, if any
    ///
    /// ### Returns
    /// - `Some(usize)`: The row index when a cell or a row is selected
    /// - `None`: When nothing or a column is selected
    fn selected_row_of(selection: Option<CsvSelection>) -> Option<usize> {
        match selection {
            Some(CsvSelection::Cell(row, _) | CsvSelection::Row(row)) => Some(row),
            Some(CsvSelection::Column(_)) | None => None,
        }
    }

    /// Resolve a selection to a data column index, ignoring the synthetic
    /// row-number column.
    ///
    /// ### Arguments
    /// - `selection`: The most recent selection, if any
    ///
    /// ### Returns
    /// - `Some(usize)`: The data column index when a cell or a data column is selected
    /// - `None`: When nothing, a row, or only the row-number column is selected
    fn selected_data_column_of(selection: Option<CsvSelection>) -> Option<usize> {
        match selection {
            Some(CsvSelection::Cell(_, grid_col) | CsvSelection::Column(grid_col)) => {
                grid_col.checked_sub(1)
            }
            Some(CsvSelection::Row(_)) | None => None,
        }
    }

    /// Resolve the most recent selection to a row index.
    ///
    /// ### Returns
    /// - `Some(usize)`: The row index when a cell or a row is selected
    /// - `None`: When nothing or a column is selected
    fn selected_row_index(&self) -> Option<usize> {
        Self::selected_row_of(self.last_selection)
    }

    /// Resolve the most recent selection to a data column index.
    ///
    /// ### Returns
    /// - `Some(usize)`: The data column index when a cell or a data column is selected
    /// - `None`: When nothing, a row, or only the row-number column is selected
    fn selected_data_column_index(&self) -> Option<usize> {
        Self::selected_data_column_of(self.last_selection)
    }

    /// Consume one pending own-commit marker for a buffer change being handled.
    ///
    /// ### Returns
    /// - `true`: The change is one of this delegate's own commits
    /// - `false`: The change came from outside the table
    pub(super) fn take_own_commit(&mut self) -> bool {
        if self.pending_own_commits == 0 {
            return false;
        }
        self.pending_own_commits -= 1;
        true
    }

    /// Serialize the current model back into the canonical text buffer as one
    /// undoable edit, keeping the buffer's earlier undo history.
    ///
    /// ### Arguments
    /// - `window`: The active window
    /// - `cx`: The table state context
    fn commit_to_buffer(&mut self, window: &mut Window, cx: &mut Context<TableState<Self>>) {
        let headers = header_record(&self.headers, self.header_len);
        let text = match serialize_csv(headers, &self.rows, &self.dialect) {
            Ok(text) => text,
            Err(error) => {
                log::error!("Refusing to commit CSV edit, serialization failed: {error}");
                return;
            }
        };
        // Counted before the edit so the marker is in place whenever its Change lands.
        self.pending_own_commits += 1;
        let changed = self.content.update(cx, |state, cx| {
            replace_editor_text_undoable(state, &text, window, cx)
        });
        if !changed {
            self.pending_own_commits -= 1;
        }
        self.synced_text = self.content.read(cx).text().clone();
    }

    /// Apply a model edit, then write the model back to the buffer and
    /// schedule the owning table's cached layout refresh.
    ///
    /// ### Arguments
    /// - `window`: The active window
    /// - `cx`: The table state context
    /// - `edit`: Mutates the model and returns whether anything changed
    fn edit_and_commit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
        edit: impl FnOnce(&mut Self) -> bool,
    ) {
        let content = self.content.read(cx);
        if !content.is_editable() {
            return;
        }
        if *content.text() != self.synced_text {
            log::warn!("Refusing a CSV table edit: the buffer changed since the table was built");
            window.push_notification(
                (
                    NotificationType::Warning,
                    ts!("notification.csv.outdated_table"),
                ),
                cx,
            );
            return;
        }
        if !edit(self) {
            return;
        }
        self.refresh_columns();
        self.commit_to_buffer(window, cx);
        Self::schedule_table_refresh(cx);
    }

    /// Refresh the owning table's cached layout and repair an invalid selection.
    ///
    /// ### Arguments
    /// - `table`: The table state whose delegate model changed
    /// - `cx`: The table state context
    fn finish_table_edit(table: &mut TableState<Self>, cx: &mut Context<TableState<Self>>) {
        let (selection, rows_count, columns_count) = {
            let delegate = table.delegate();
            (
                delegate.last_selection,
                delegate.rows.len(),
                delegate.headers.len() + 1,
            )
        };

        table.refresh(cx);
        if rows_count == 0
            && matches!(
                selection,
                Some(CsvSelection::Cell(_, _) | CsvSelection::Row(_))
            )
        {
            table.clear_selection(cx);
            return;
        }

        match selection {
            Some(CsvSelection::Cell(_, _) | CsvSelection::Column(_)) if columns_count <= 1 => {
                table.clear_selection(cx);
            }
            Some(CsvSelection::Cell(row, column))
                if row >= rows_count || column >= columns_count =>
            {
                table.set_selected_cell(row.min(rows_count - 1), column.min(columns_count - 1), cx);
            }
            Some(CsvSelection::Column(column)) if column >= columns_count => {
                table.set_selected_col(columns_count - 1, cx);
            }
            Some(CsvSelection::Row(row)) if row >= rows_count => {
                table.set_selected_row(rows_count - 1, cx);
            }
            Some(_) | None => {}
        }
    }

    /// Defer a table refresh until the current delegate callback has returned.
    ///
    /// ### Arguments
    /// - `cx`: The table state context
    fn schedule_table_refresh(cx: &mut Context<TableState<Self>>) {
        let table = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = table.update(cx, Self::finish_table_edit);
        });
    }
}
