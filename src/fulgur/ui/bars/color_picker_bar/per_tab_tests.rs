//! Tests for the independence of the color picker bars of a window's tabs, and for the
//! tabs that never show one.

use super::ColorPickerBar;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::ui::tabs::editor_tab::EditorTab;
use crate::fulgur::{Fulgur, tab::TabId};
use crate::test_support::{open_fulgur_with_root, temp_test_path};
use gpui_kit::component::input::InputEvent;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{Context, Entity, Focusable, TestAppContext, VisualTestContext, Window};

/// Update the window entity, then let its effects settle and draw it.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `visual_cx`: The visual test context driving the window
/// - `f`: What to do on the window
///
/// ### Returns
/// - `R`: The result of the closure
fn on_window<R>(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    f: impl FnOnce(&mut Fulgur, &mut Window, &mut Context<Fulgur>) -> R,
) -> R {
    let result = visual_cx.update(|window, cx| fulgur.update(cx, |this, cx| f(this, window, cx)));
    visual_cx.run_until_parked();
    visual_cx.update(TestWindowExt::render_frame);
    result
}

/// Show the active tab's bar and commit a hex color in it.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `visual_cx`: The visual test context driving the window
/// - `hex`: The color to commit
///
/// ### Returns
/// - `(TabId, Entity<ColorPickerBar>)`: The active tab and its bar
fn pick_color(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    hex: &'static str,
) -> (TabId, Entity<ColorPickerBar>) {
    on_window(fulgur, visual_cx, |this, window, cx| {
        this.toggle_color_picker(window, cx);
        let bar = this
            .active_color_picker_bar(cx)
            .expect("toggling must create the active tab's bar");
        let hex_input = bar.read(cx).hex_input.clone();
        hex_input.update(cx, |input, cx| {
            input.set_value(hex, window, cx);
            cx.emit(InputEvent::PressEnter {
                secondary: false,
                shift: false,
            });
        });
        (this.active_tab_id.expect("expected an active tab"), bar)
    })
}

/// Read the hex text of a bar.
///
/// ### Arguments
/// - `bar`: The bar to read
/// - `visual_cx`: The visual test context driving the window
///
/// ### Returns
/// - `String`: The text of the hex input
fn hex_of(bar: &Entity<ColorPickerBar>, visual_cx: &mut VisualTestContext) -> String {
    visual_cx.update(|_window, cx| bar.read(cx).hex_input.read(cx).value().to_string())
}

/// Assert whether the bar and its status bar button are drawn in the window.
///
/// ### Arguments
/// - `visual_cx`: The visual test context driving the window
/// - `bar_shown`: Whether the color picker bar must be on screen
/// - `button_shown`: Whether the status bar button must be on screen
fn assert_drawn(visual_cx: &mut VisualTestContext, bar_shown: bool, button_shown: bool) {
    let bar = visual_cx.debug_bounds("color-insert-Hex").is_some();
    assert_eq!(bar, bar_shown, "color picker bar on screen");
    visual_cx.update(|window, _cx| {
        assert_eq!(
            !window.find_all("status-color-picker").is_empty(),
            button_shown,
            "status bar button on screen"
        );
    });
}

#[gpui_kit::test]
fn test_each_tab_keeps_its_own_bar_and_color(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let (first_tab, first_bar) = pick_color(&fulgur, &mut visual_cx, "#FF0000");
    assert_drawn(&mut visual_cx, true, true);

    on_window(&fulgur, &mut visual_cx, Fulgur::new_tab);
    assert_drawn(&mut visual_cx, false, true);

    let (_, second_bar) = pick_color(&fulgur, &mut visual_cx, "#0000FF");
    assert_ne!(first_bar, second_bar);
    on_window(&fulgur, &mut visual_cx, Fulgur::toggle_color_picker);
    assert_drawn(&mut visual_cx, false, true);

    on_window(&fulgur, &mut visual_cx, |this, window, cx| {
        this.activate_tab(first_tab, window, cx);
    });
    assert_drawn(&mut visual_cx, true, true);
    assert_eq!(hex_of(&first_bar, &mut visual_cx), "#FF0000");
    assert_eq!(hex_of(&second_bar, &mut visual_cx), "#0000FF");
}

#[gpui_kit::test]
fn test_closing_a_tab_releases_its_bar(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    on_window(&fulgur, &mut visual_cx, Fulgur::new_tab);
    let (tab_id, bar) = pick_color(&fulgur, &mut visual_cx, "#FF0000");
    let weak_bar = bar.downgrade();
    drop(bar);

    on_window(&fulgur, &mut visual_cx, |this, window, cx| {
        this.remove_tab_by_id(tab_id, window, cx);
    });

    assert!(weak_bar.upgrade().is_none(), "the bar must go with its tab");
}

#[gpui_kit::test]
fn test_a_transferred_tab_keeps_its_bar_and_color(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let (tab_id, source) = pick_color(&fulgur, &mut visual_cx, "#3B82F680");

    let restored = on_window(&fulgur, &mut visual_cx, |this, window, cx| {
        let data = this
            .extract_tab_transfer_data(tab_id, cx)
            .expect("expected an editor tab to transfer");
        this.receive_transferred_tab(data, window, cx);
        this.active_color_picker_bar(cx)
            .expect("the transferred tab must bring its bar")
    });

    assert_ne!(restored, source);
    assert_drawn(&mut visual_cx, true, true);
    assert_eq!(hex_of(&restored, &mut visual_cx), "#3B82F680");
    visual_cx.update(|_window, cx| {
        assert_eq!(restored.read(cx).snapshot(), source.read(cx).snapshot());
        let picked = restored.read(cx).color_picker_state.read(cx).value();
        assert_eq!(picked, Some(source.read(cx).color));
    });
}

#[gpui_kit::test]
fn test_tabs_without_an_editor_never_show_the_bar(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let (tab_id, _) = pick_color(&fulgur, &mut visual_cx, "#FF0000");
    let toggle_and_check = |visual_cx: &mut VisualTestContext| {
        assert_drawn(visual_cx, false, false);
        on_window(&fulgur, visual_cx, Fulgur::toggle_color_picker);
        assert_drawn(visual_cx, false, false);
    };

    on_window(&fulgur, &mut visual_cx, Fulgur::open_settings);
    toggle_and_check(&mut visual_cx);

    on_window(&fulgur, &mut visual_cx, |this, window, cx| {
        this.activate_tab(tab_id, window, cx);
        this.update_active_editor_tab(cx, |editor, cx| {
            editor.force_language(cx, SupportedLanguage::Markdown);
        });
        this.open_markdown_preview_tab(window, cx);
        assert!(this.get_active_editor_tab(cx).is_none());
    });
    toggle_and_check(&mut visual_cx);

    on_window(&fulgur, &mut visual_cx, |this, window, cx| {
        this.activate_tab(tab_id, window, cx);
    });
    assert_drawn(&mut visual_cx, true, true);
}

/// Check that a tab state hides an open bar, refuses to toggle it, and gives it back.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `enter`: Puts the active editor tab in a state where its text cannot be edited
/// - `leave`: Makes the text editable again
fn assert_bar_hidden_while(
    cx: &mut TestAppContext,
    enter: impl FnOnce(&mut EditorTab),
    leave: impl FnOnce(&mut EditorTab),
) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    pick_color(&fulgur, &mut visual_cx, "#FF0000");
    let mutate = |visual_cx: &mut VisualTestContext, f: Box<dyn FnOnce(&mut EditorTab) + '_>| {
        on_window(&fulgur, visual_cx, |this, _window, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                f(editor);
                cx.notify();
            });
            cx.notify();
        });
    };

    mutate(&mut visual_cx, Box::new(enter));
    assert_drawn(&mut visual_cx, false, false);
    on_window(&fulgur, &mut visual_cx, Fulgur::toggle_color_picker);

    mutate(&mut visual_cx, Box::new(leave));
    assert_drawn(&mut visual_cx, true, true);
}

#[gpui_kit::test]
fn test_a_log_view_hides_the_bar(cx: &mut TestAppContext) {
    assert_bar_hidden_while(cx, |tab| tab.log_view = true, |tab| tab.log_view = false);
}

#[gpui_kit::test]
fn test_a_read_only_tab_hides_the_bar(cx: &mut TestAppContext) {
    assert_bar_hidden_while(cx, |tab| tab.read_only = true, |tab| tab.read_only = false);
}

#[gpui_kit::test]
fn test_a_csv_table_hides_the_bar(cx: &mut TestAppContext) {
    use crate::fulgur::ui::tabs::editor_tab::CsvViewMode;
    assert_bar_hidden_while(
        cx,
        |tab| {
            tab.language = SupportedLanguage::Csv;
            tab.csv_view_mode = CsvViewMode::Table;
        },
        |tab| tab.csv_view_mode = CsvViewMode::Text,
    );
}

#[gpui_kit::test]
fn test_hiding_the_bar_gives_the_focus_back_to_the_editor(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    let path = temp_test_path("fulgur-color-picker-focus.log");
    std::fs::write(&path, "").expect("the log file must be written");
    on_window(&fulgur, &mut visual_cx, |this, _window, cx| {
        this.update_active_editor_tab(cx, |editor, _| {
            editor.location = crate::fulgur::ui::tabs::editor_tab::TabLocation::Local(path.clone());
        });
    });
    let (_, bar) = pick_color(&fulgur, &mut visual_cx, "#FF0000");
    let focus_hex = |visual_cx: &mut VisualTestContext| {
        visual_cx.update(|window, cx| {
            let handle = bar.read(cx).hex_input.focus_handle(cx);
            window.focus(&handle, cx);
        });
    };
    let assert_editor_focused = |visual_cx: &mut VisualTestContext| {
        visual_cx.update(|window, cx| {
            let content = fulgur
                .read(cx)
                .active_editor_content(cx)
                .expect("expected an active editor tab");
            assert!(content.focus_handle(cx).is_focused(window));
        });
    };

    focus_hex(&mut visual_cx);
    on_window(&fulgur, &mut visual_cx, Fulgur::toggle_color_picker);
    assert_editor_focused(&mut visual_cx);

    on_window(&fulgur, &mut visual_cx, Fulgur::toggle_color_picker);
    focus_hex(&mut visual_cx);
    on_window(&fulgur, &mut visual_cx, Fulgur::toggle_log_view);
    assert_drawn(&mut visual_cx, false, false);
    assert_editor_focused(&mut visual_cx);
    let _ = std::fs::remove_file(&path);
}
