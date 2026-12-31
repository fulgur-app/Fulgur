use crate::fulgur::{Fulgur, shared_state::SharedAppState};
use crate::test_support::setup_fulgur_with_root;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{BorrowAppContext, Entity, TestAppContext, VisualTestContext};

/// Give the active tab a single line far wider than the window.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `visual_cx`: The visual test context of the window
fn fill_with_a_long_line(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.content.update(cx, |content, cx| {
                    content.set_value("word ".repeat(400), window, cx);
                });
            })
            .expect("expected active editor tab");
        });
    });
    visual_cx.run_until_parked();
}

/// Check whether the single line of a tab is displayed on several rows.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `index`: The position of the editor tab to read
/// - `visual_cx`: The visual test context of the window
///
/// ### Returns
/// - `bool`: `true` when the editor wraps the line
fn is_wrapped(fulgur: &Entity<Fulgur>, index: usize, visual_cx: &mut VisualTestContext) -> bool {
    visual_cx.update(|_window, cx| {
        let editor = fulgur.read(cx).tabs[index]
            .read(cx)
            .as_editor()
            .expect("expected an editor tab");
        editor.content.read(cx).display_map().wrap_row_count() > 1
    })
}

/// Press the soft wrap button of the status bar.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
fn click_soft_wrap(visual_cx: &mut VisualTestContext) {
    visual_cx.update(|window, cx| window.click("status-soft-wrap", cx));
    visual_cx.run_until_parked();
}

/// Change the `soft_wrap` setting for every window, as the settings page does.
///
/// ### Arguments
/// - `enabled`: The new setting
/// - `visual_cx`: The visual test context of the window
fn set_soft_wrap_setting(enabled: bool, visual_cx: &mut VisualTestContext) {
    visual_cx.update(|_window, cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.settings.editor_settings.soft_wrap = enabled;
        });
    });
    visual_cx.run_until_parked();
}

#[gpui_kit::test]
fn the_status_bar_button_toggles_the_wrapping_of_the_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    set_soft_wrap_setting(false, &mut visual_cx);
    fill_with_a_long_line(&fulgur, &mut visual_cx);
    assert!(!is_wrapped(&fulgur, 0, &mut visual_cx));

    click_soft_wrap(&mut visual_cx);
    assert!(is_wrapped(&fulgur, 0, &mut visual_cx));

    click_soft_wrap(&mut visual_cx);
    assert!(!is_wrapped(&fulgur, 0, &mut visual_cx));
}

#[gpui_kit::test]
fn a_toggled_tab_keeps_its_choice_when_the_setting_changes(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    set_soft_wrap_setting(false, &mut visual_cx);
    fill_with_a_long_line(&fulgur, &mut visual_cx);

    set_soft_wrap_setting(true, &mut visual_cx);
    assert!(
        is_wrapped(&fulgur, 0, &mut visual_cx),
        "an untouched tab must follow the setting"
    );

    click_soft_wrap(&mut visual_cx);
    set_soft_wrap_setting(false, &mut visual_cx);
    set_soft_wrap_setting(true, &mut visual_cx);
    assert!(
        !is_wrapped(&fulgur, 0, &mut visual_cx),
        "a toggled tab must keep its own choice"
    );
}

#[gpui_kit::test]
fn the_choice_follows_a_duplicate_and_a_window_transfer(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    set_soft_wrap_setting(false, &mut visual_cx);
    fill_with_a_long_line(&fulgur, &mut visual_cx);
    click_soft_wrap(&mut visual_cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.duplicate_tab(0, window, cx);
            let source = this.tabs[0].read(cx).id();
            let data = this
                .extract_tab_transfer_data(source, cx)
                .expect("expected transfer data");
            this.receive_transferred_tab(data, window, cx);
        });
    });
    visual_cx.run_until_parked();

    for index in 0..3 {
        // Rows are only laid out once the tab has been drawn.
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let id = this.tabs[index].read(cx).id();
                this.activate_tab(id, window, cx);
            });
        });
        visual_cx.run_until_parked();
        assert!(is_wrapped(&fulgur, index, &mut visual_cx), "tab {index}");
        visual_cx.update(|_window, cx| {
            let tab = fulgur.read(cx).tabs[index].read(cx);
            let editor = tab.as_editor().expect("expected an editor tab");
            assert_eq!(editor.soft_wrap_override, Some(true), "tab {index}");
        });
    }
}

#[gpui_kit::test]
fn a_large_file_shows_no_button_and_cannot_be_toggled(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    visual_cx.update(|window, cx| {
        assert!(!window.find_all("status-soft-wrap").is_empty());
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.enter_large_file_mode(window, cx);
                cx.notify();
            });
            this.toggle_soft_wrap(window, cx);
            let editor = this.get_active_editor_tab(cx).expect("editor tab");
            assert_eq!(editor.soft_wrap_override, None);
        });
    });
    visual_cx.run_until_parked();
    visual_cx.update(|window, _cx| {
        assert!(window.find_all("status-soft-wrap").is_empty());
    });
}
