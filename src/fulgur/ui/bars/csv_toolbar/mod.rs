//! The bottom toolbar shown for CSV tabs in table view, rendered as its own entity.

use gpui_kit::component::{
    ActiveTheme, WindowExt, h_flex, notification::NotificationType, table::TableState,
};
use gpui_kit::{
    App, Context, Entity, IntoElement, ParentElement, Render, Styled, WeakEntity, Window, div,
};

use crate::fulgur::Fulgur;
use crate::fulgur::i18n::ts;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::ui::bars::search_bar::search_bar_button_factory;
use crate::fulgur::ui::components_utils::SEARCH_BAR_HEIGHT;
use crate::fulgur::ui::icons::CustomIcon;
use crate::fulgur::ui::tabs::editor_tab::{CsvTableDelegate, CsvViewMode};
use crate::fulgur::ui::window_blur;

/// The signature shared by all `CsvTableDelegate` structural-edit methods
type CsvTableEdit =
    fn(&mut CsvTableDelegate, &mut Window, &mut Context<TableState<CsvTableDelegate>>);

/// The CSV structural-edit toolbar, rendered as its own entity
pub(crate) struct CsvToolbar {
    fulgur: WeakEntity<Fulgur>,
}

impl CsvToolbar {
    /// Create a new CSV toolbar view
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads the active tab from
    ///
    /// ### Returns
    /// - `CsvToolbar`: The new CSV toolbar view
    pub(crate) fn new(fulgur: WeakEntity<Fulgur>) -> Self {
        Self { fulgur }
    }

    /// Get the active tab's CSV table state from the owning window
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<TableState<CsvTableDelegate>>)`: The built table state
    /// - `None`: If the window is gone or the active tab is not a CSV tab with a built table
    fn active_csv_table(&self, cx: &App) -> Option<Entity<TableState<CsvTableDelegate>>> {
        let fulgur = self.fulgur.upgrade()?;
        let editor = fulgur.read(cx).get_active_editor_tab(cx)?;
        if editor.language != SupportedLanguage::Csv {
            return None;
        }
        editor.csv_table.clone()
    }

    /// Apply a structural edit to the active tab's CSV table at its most
    /// recent selection (cell, column header, or row)
    ///
    /// ### Arguments
    /// - `edit`: The `CsvTableDelegate` edit to apply (e.g. `CsvTableDelegate::insert_row_above`)
    /// - `window`: The active window
    /// - `cx`: The application context
    fn edit_active_table(
        &mut self,
        edit: CsvTableEdit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = self.active_csv_table(cx) else {
            return;
        };
        table.update(cx, |state, cx| {
            edit(state.delegate_mut(), window, cx);
        });
    }
}

impl Fulgur {
    /// Whether the CSV toolbar should be mounted for the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: True if the active tab is an editable CSV tab in table view
    pub(crate) fn csv_toolbar_visible(&self, cx: &gpui_kit::App) -> bool {
        self.get_active_editor_tab(cx).is_some_and(|editor| {
            editor.language == SupportedLanguage::Csv
                && editor.csv_view_mode == CsvViewMode::Table
                && !editor.blocks_user_edits()
        })
    }

    /// Toggle the active CSV tab between the table and text views, moving the focus to the view shown
    ///
    /// ### Arguments
    /// - `window`: The active window
    /// - `cx`: The application context
    pub fn toggle_csv_view_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let warning = self.update_active_editor_tab(cx, |editor, cx| {
            if editor.language != SupportedLanguage::Csv || editor.large_file {
                return None;
            }
            editor.csv_view_mode = match editor.csv_view_mode {
                CsvViewMode::Table => CsvViewMode::Text,
                CsvViewMode::Text => CsvViewMode::Table,
            };
            cx.notify();
            if editor.csv_view_mode == CsvViewMode::Table {
                if editor.csv_table.is_none() {
                    // The text may have been typed since the delimiter was detected.
                    editor.sniff_csv_delimiter(cx);
                }
                editor.ensure_csv_table(window, cx)
            } else {
                None
            }
        });
        let Some(warning) = warning else {
            return;
        };
        if let Some(message) = warning {
            window.push_notification((NotificationType::Warning, message), cx);
        }
        self.focus_active_tab(window, cx);
        cx.notify();
    }
}

impl Render for CsvToolbar {
    /// Render the CSV structural-edit toolbar
    ///
    /// ### Arguments
    /// - `_window`: The window to render the CSV toolbar in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered CSV toolbar
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let border = cx.theme().border;
        div()
            .flex()
            .items_center()
            .w_full()
            .h(SEARCH_BAR_HEIGHT)
            .bg(window_blur::bar_fill(cx.theme().tab_bar, cx))
            .border_t_1()
            .border_color(border)
            .child(
                h_flex()
                    .border_r_1()
                    .border_color(border)
                    .child(
                        search_bar_button_factory(
                            "csv-add-row-above",
                            ts!("csv_toolbar.add_row_above"),
                            CustomIcon::AddRowAbove,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(CsvTableDelegate::insert_row_above, window, cx);
                        })),
                    )
                    .child(
                        search_bar_button_factory(
                            "csv-add-row-below",
                            ts!("csv_toolbar.add_row_below"),
                            CustomIcon::AddRowBelow,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(CsvTableDelegate::insert_row_below, window, cx);
                        })),
                    )
                    .child(
                        search_bar_button_factory(
                            "csv-delete-row",
                            ts!("csv_toolbar.delete_row"),
                            CustomIcon::DeleteRow,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(CsvTableDelegate::delete_row, window, cx);
                        })),
                    ),
            )
            .child(
                h_flex()
                    .child(
                        search_bar_button_factory(
                            "csv-add-column-before",
                            ts!("csv_toolbar.add_column_before"),
                            CustomIcon::AddColumnBefore,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(
                                CsvTableDelegate::insert_column_before,
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        search_bar_button_factory(
                            "csv-add-column-after",
                            ts!("csv_toolbar.add_column_after"),
                            CustomIcon::AddColumnAfter,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(
                                CsvTableDelegate::insert_column_after,
                                window,
                                cx,
                            );
                        })),
                    )
                    .child(
                        search_bar_button_factory(
                            "csv-delete-column",
                            ts!("csv_toolbar.delete_column"),
                            CustomIcon::DeleteColumn,
                            border,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit_active_table(CsvTableDelegate::delete_column, window, cx);
                        })),
                    ),
            )
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
