#[cfg(feature = "gpui-test-support")]
use super::CsvToolbar;

#[cfg(feature = "gpui-test-support")]
use crate::fulgur::{
    Fulgur,
    languages::supported_languages::SupportedLanguage,
    ui::tabs::editor_tab::{CsvTableDelegate, CsvViewMode, replace_editor_text},
};
#[cfg(feature = "gpui-test-support")]
use core::prelude::v1::test;
#[cfg(feature = "gpui-test-support")]
use gpui_kit::component::table::TableDelegate;

#[cfg(feature = "gpui-test-support")]
use gpui_kit::test::TestWindowExt;
#[cfg(feature = "gpui-test-support")]
use gpui_kit::{Entity, TestAppContext, VisualTestContext};

#[cfg(feature = "gpui-test-support")]
use crate::test_support::setup_fulgur_with_root as setup_fulgur;

/// Set up a `Fulgur` window whose active tab is a CSV tab in table view,
/// and return its CSV toolbar entity.
#[cfg(feature = "gpui-test-support")]
fn setup_csv_toolbar(
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, Entity<CsvToolbar>, VisualTestContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.language = SupportedLanguage::Csv;
                editor.csv_delimiter = b',';
                editor.content.update(cx, |content, cx| {
                    content.set_value("a,b\n1,2", window, cx);
                });
            })
            .expect("expected active editor tab");
            this.toggle_csv_view_mode(window, cx);
        });
    });
    let toolbar = visual_cx.update(|_window, cx| fulgur.read(cx).csv_toolbar.clone());
    (fulgur, toolbar, visual_cx)
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_csv_toolbar_visible_only_in_table_view(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            assert!(!this.csv_toolbar_visible(cx));

            this.update_active_editor_tab(cx, |editor, cx| {
                editor.language = SupportedLanguage::Csv;
                editor.csv_delimiter = b',';
                editor.content.update(cx, |content, cx| {
                    content.set_value("a,b\n1,2", window, cx);
                });
            })
            .expect("expected active editor tab");
            assert!(!this.csv_toolbar_visible(cx));

            this.toggle_csv_view_mode(window, cx);
            assert!(this.csv_toolbar_visible(cx));

            this.toggle_csv_view_mode(window, cx);
            assert!(!this.csv_toolbar_visible(cx));
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_choosing_csv_detects_the_delimiter_and_keeps_the_view(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.content.update(cx, |content, cx| {
                    content.set_value("a;b\n1;2", window, cx);
                });
                editor.choose_language(cx, SupportedLanguage::Csv);
                assert_eq!(editor.csv_delimiter, b';');
                assert_eq!(editor.csv_view_mode, CsvViewMode::Text);
            })
            .expect("expected active editor tab");
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_table_view_uses_the_delimiter_typed_after_choosing_csv(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.choose_language(cx, SupportedLanguage::Csv);
                assert_eq!(editor.csv_delimiter, b',');
                editor.content.update(cx, |content, cx| {
                    content.set_value("a;b\n1;2", window, cx);
                });
            })
            .expect("expected active editor tab");
            this.toggle_csv_view_mode(window, cx);

            let editor = this.get_active_editor_tab(cx).expect("expected an editor");
            assert_eq!(editor.csv_view_mode, CsvViewMode::Table);
            assert_eq!(editor.csv_delimiter, b';');
        });
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_edit_active_table_inserts_row_through_toolbar(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_csv_toolbar(cx);

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::insert_row_below, window, cx);
        });

        let text = fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .content
            .read(cx)
            .text()
            .to_string();
        assert_eq!(text, "a,b\n1,2\n,");
    });
}

/// Read the active editor tab's CSV table entity.
#[cfg(feature = "gpui-test-support")]
fn active_csv_table(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
) -> Entity<gpui_kit::component::table::TableState<CsvTableDelegate>> {
    visual_cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .csv_table
            .clone()
            .expect("expected built CSV table")
    })
}

/// Read the active editor tab's buffer text.
#[cfg(feature = "gpui-test-support")]
fn active_tab_text(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .content
            .read(cx)
            .text()
            .to_string()
    })
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_edit_active_table_inserts_column_at_selected_cell(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_csv_toolbar(cx);
    let table = active_csv_table(&fulgur, &mut visual_cx);

    visual_cx.update(|_window, cx| {
        table.update(cx, |state, cx| {
            state.set_selected_cell(0, 2, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::insert_column_before, window, cx);
        });
    });

    assert_eq!(active_tab_text(&fulgur, &mut visual_cx), "a,,b\n1,,2");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_column_ops_follow_column_header_selection(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_csv_toolbar(cx);
    let table = active_csv_table(&fulgur, &mut visual_cx);

    // Grid column 1 is data column 0 ("a"); grid column 0 is the
    // synthetic row-number column.
    visual_cx.update(|_window, cx| {
        table.update(cx, |state, cx| {
            state.set_selected_col(1, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::insert_column_before, window, cx);
        });
    });
    assert_eq!(active_tab_text(&fulgur, &mut visual_cx), ",a,b\n,1,2");

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::delete_column, window, cx);
        });
    });
    assert_eq!(active_tab_text(&fulgur, &mut visual_cx), "a,b\n1,2");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_column_edits_refresh_visible_grid_and_clamp_selection(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_csv_toolbar(cx);
    let table = active_csv_table(&fulgur, &mut visual_cx);

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("col-header", 3usize)).is_none());
        assert!(window.try_find("csv-th-3").is_none());
        assert!(window.try_find("csv-td-0-3").is_none());

        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::insert_column_after, window, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.find(("col-header", 3usize)).visible());
        assert!(window.find("csv-th-3").visible());
        assert!(window.find("csv-td-0-3").visible());

        table.update(cx, |state, cx| {
            state.set_selected_cell(0, 3, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::delete_column, window, cx);
        });
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("col-header", 3usize)).is_none());
        assert!(window.try_find("csv-th-3").is_none());
        assert!(window.try_find("csv-td-0-3").is_none());
        assert_eq!(table.read(cx).selected_cell(), Some((0, 2)));
    });
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_table_survives_its_own_commits(cx: &mut TestAppContext) {
    let (fulgur, toolbar, mut visual_cx) = setup_csv_toolbar(cx);
    let table_before = active_csv_table(&fulgur, &mut visual_cx);

    visual_cx.update(|window, cx| {
        toolbar.update(cx, |bar, cx| {
            bar.edit_active_table(CsvTableDelegate::insert_row_below, window, cx);
            bar.edit_active_table(CsvTableDelegate::insert_row_below, window, cx);
        });
    });
    visual_cx.run_until_parked();
    visual_cx.update(TestWindowExt::render_frame);

    let table_after = active_csv_table(&fulgur, &mut visual_cx);
    assert_eq!(table_before.entity_id(), table_after.entity_id());
    assert_eq!(active_tab_text(&fulgur, &mut visual_cx), "a,b\n1,2\n,\n,");
}

#[cfg(feature = "gpui-test-support")]
#[gpui_kit::test]
fn test_external_edit_rebuilds_table_on_next_render(cx: &mut TestAppContext) {
    let (fulgur, _toolbar, mut visual_cx) = setup_csv_toolbar(cx);
    let table_before = active_csv_table(&fulgur, &mut visual_cx);

    visual_cx.update(|window, cx| {
        let content = fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected active editor tab")
            .content
            .clone();
        content.update(cx, |state, cx| {
            replace_editor_text(state, "x,y,z\n1,2,3", window, cx);
        });
    });
    visual_cx.run_until_parked();

    // The tab's notify re-renders the window, which rebuilds the dropped
    // table from the new text.
    visual_cx.update(TestWindowExt::render_frame);
    let table_after = active_csv_table(&fulgur, &mut visual_cx);
    assert_ne!(table_before.entity_id(), table_after.entity_id());
    let columns = visual_cx.update(|_window, cx| table_after.read(cx).delegate().columns_count(cx));
    assert_eq!(columns, 4, "row-number column plus x, y and z");
}
