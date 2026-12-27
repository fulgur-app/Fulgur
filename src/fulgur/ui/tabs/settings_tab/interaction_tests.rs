//! Headless interaction tests for settings changes reaching every open editor.

use crate::fulgur::Fulgur;
use crate::fulgur::i18n::ts;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::ui::tabs::tab::Tab;
use crate::test_support::{
    open_fulgur_with_root, open_rendered_window, register_window_in_global_manager,
};
use gpui_kit::component::input::EditorState;
use gpui_kit::component::setting::SelectIndex;
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::{
    Entity, Focusable, Modifiers, Pixels, Role, SharedString, TestAppContext, VisualTestContext,
    point, px, size,
};

/// Element id gpui-component gives every boolean settings field.
const SETTING_SWITCH: &str = "check";

/// Accessibility label of the switch under test, as shown on the Editor settings page.
///
/// ### Returns
/// - `SharedString`: The Auto Close Pairs title in the active locale
fn auto_close_pairs_label() -> SharedString {
    ts!("settings.editor.indentation.auto_close_pairs.title")
}

/// Focus a window's active editor and empty it.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity of the window
/// - `visual_cx`: The visual test context driving that window
///
/// ### Returns
/// - `Entity<EditorState>`: The active editor's content
fn focus_empty_editor(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
) -> Entity<EditorState> {
    let editor = visual_cx.update(|window, cx| {
        let editor = fulgur
            .read(cx)
            .get_active_editor_tab(cx)
            .expect("expected an active editor tab")
            .content
            .clone();
        editor.update(cx, |editor, cx| editor.set_value("", window, cx));
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        editor
    });
    visual_cx.run_until_parked();
    editor
}

/// Type an opening parenthesis into a freshly emptied editor and read back the buffer.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity of the window
/// - `visual_cx`: The visual test context driving that window
///
/// ### Returns
/// - `String`: The buffer after typing, `"()"` when pairs are auto-closed and `"("` otherwise
fn type_open_paren(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) -> String {
    let editor = focus_empty_editor(fulgur, visual_cx);
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window.input("(", cx);
    });
    visual_cx.run_until_parked();
    visual_cx.update(|_window, cx| editor.read(cx).value().to_string())
}

/// Read the toggle state of the Auto Close Pairs switch on the open settings page.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window showing the settings tab
///
/// ### Returns
/// - `Some(bool)`: Whether the switch reports itself on
/// - `None`: The switch exposes no toggle state
fn auto_close_switch_checked(visual_cx: &mut VisualTestContext) -> Option<bool> {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all(SETTING_SWITCH)
            .into_iter()
            .find(|switch| switch.label() == Some(auto_close_pairs_label().as_ref()))
            .expect("the Editor page must show the Auto Close Pairs switch")
            .checked()
    })
}

/// Click the Auto Close Pairs switch on the open settings page.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window showing the settings tab
fn click_auto_close_switch(visual_cx: &mut VisualTestContext) {
    let center = visual_cx.update(|window, cx| {
        window.render_frame(cx);
        let switch = window
            .find_all(SETTING_SWITCH)
            .into_iter()
            .find(|switch| switch.label() == Some(auto_close_pairs_label().as_ref()))
            .expect("the Editor page must show the Auto Close Pairs switch");
        assert!(
            switch.visible(),
            "the switch must be on screen to be clicked"
        );
        switch.bounds().center()
    });
    visual_cx.simulate_click(center, Modifiers::none());
    visual_cx.run_until_parked();
}

/// Click an entry of the settings sidebar, a page or one of its groups.
///
/// ### Arguments
/// - `label`: The title of the page or group, as listed in the sidebar
/// - `visual_cx`: The visual test context of the window showing the settings tab
fn click_sidebar_entry(label: &str, visual_cx: &mut VisualTestContext) {
    let center = visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::TreeItem)
            .into_iter()
            .find(|item| item.label() == Some(label))
            .unwrap_or_else(|| panic!("the settings sidebar must list {label}"))
            .bounds()
            .center()
    });
    visual_cx.simulate_click(center, Modifiers::none());
    visual_cx.run_until_parked();
}

/// Read whether the settings sidebar marks an entry as the one on display.
///
/// ### Arguments
/// - `label`: The title of the page or group, as listed in the sidebar
/// - `visual_cx`: The visual test context of the window showing the settings tab
///
/// ### Returns
/// - `Some(bool)`: Whether the entry is marked selected
/// - `None`: The entry is not listed or exposes no selection state
fn sidebar_entry_selected(label: &str, visual_cx: &mut VisualTestContext) -> Option<bool> {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::TreeItem)
            .into_iter()
            .find(|item| item.label() == Some(label))
            .and_then(|item| item.selected())
    })
}

/// Read where every settings switch of the page on display sits vertically.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window showing the settings tab
///
/// ### Returns
/// - `Vec<(String, Pixels)>`: Each switch's label and the top of its bounds, which move with
///   the page's scroll position
fn switch_positions(visual_cx: &mut VisualTestContext) -> Vec<(String, Pixels)> {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all(SETTING_SWITCH)
            .into_iter()
            .filter_map(|switch| Some((switch.label()?.to_string(), switch.bounds().origin.y)))
            .collect()
    })
}

#[gpui_kit::test]
fn test_settings_tab_keeps_its_page_and_group_across_a_tab_switch(cx: &mut TestAppContext) {
    let (fulgur, _handle, mut visual_cx) = open_fulgur_with_root(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.open_settings(window, cx));
    });
    visual_cx.run_until_parked();

    click_sidebar_entry(&ts!("settings.app.title"), &mut visual_cx);
    let page_top = switch_positions(&mut visual_cx);
    click_sidebar_entry(&ts!("settings.app.sync.title"), &mut visual_cx);
    let at_group = switch_positions(&mut visual_cx);
    assert!(
        !at_group.is_empty(),
        "the Application page must show switches"
    );
    assert_ne!(
        page_top, at_group,
        "selecting a lower group must scroll the page"
    );

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let editor_index = this
                .tabs
                .iter()
                .position(|tab| matches!(tab.read(cx), Tab::Editor(_)))
                .expect("the window must keep its editor tab");
            this.set_active_tab(editor_index, window, cx);
        });
        window.render_frame(cx);
    });
    visual_cx.run_until_parked();
    assert!(
        sidebar_entry_selected(&ts!("settings.app.title"), &mut visual_cx).is_none(),
        "the settings must be unmounted while the editor tab is active"
    );

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.open_settings(window, cx));
    });
    visual_cx.run_until_parked();

    let selected_index = visual_cx.update(|_window, cx| {
        let Some(Tab::Settings(settings_tab)) = fulgur.read(cx).active_tab(cx) else {
            panic!("the settings tab must be active again");
        };
        settings_tab.state.read(cx).selected_index()
    });
    assert_eq!(
        selected_index,
        SelectIndex {
            page_ix: 1,
            group_ix: Some(3),
        },
        "the Application page and its Synchronization group must stay selected"
    );
    assert_eq!(
        sidebar_entry_selected(&ts!("settings.app.sync.title"), &mut visual_cx),
        Some(true),
        "the sidebar must still mark the Synchronization group"
    );
    assert_eq!(
        switch_positions(&mut visual_cx),
        at_group,
        "the page must come back scrolled to the Synchronization group"
    );
}

#[gpui_kit::test]
fn test_settings_switch_reaches_editors_in_every_window(cx: &mut TestAppContext) {
    let (settings_window, settings_handle, mut settings_cx) = open_fulgur_with_root(cx);
    register_window_in_global_manager(cx, settings_handle.window_id(), &settings_window);
    let (other_window, other_handle, mut other_cx) = open_rendered_window(cx);
    register_window_in_global_manager(cx, other_handle.window_id(), &other_window);
    other_cx.update(|_window, cx| {
        other_window.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.force_language(cx, SupportedLanguage::Rust);
            });
        });
    });
    assert_eq!(
        type_open_paren(&other_window, &mut other_cx),
        "()",
        "a Rust editor auto-closes pairs by default"
    );

    settings_cx.update(|window, cx| {
        settings_window.update(cx, |this, cx| this.open_settings(window, cx));
    });
    settings_cx.run_until_parked();
    assert_eq!(auto_close_switch_checked(&mut settings_cx), Some(true));

    click_auto_close_switch(&mut settings_cx);

    assert_eq!(
        auto_close_switch_checked(&mut settings_cx),
        Some(false),
        "the switch must reflect the new value"
    );
    assert!(
        !other_cx.update(|_window, cx| {
            other_window
                .read(cx)
                .settings
                .editor_settings
                .auto_close_pairs
        }),
        "the other window's settings snapshot must follow"
    );
    assert_eq!(
        type_open_paren(&other_window, &mut other_cx),
        "(",
        "an editor in another window must stop auto-closing pairs"
    );
}

/// Click a transparency slider at a fraction of its width.
///
/// ### Arguments
/// - `index`: The position of the slider on the page, 0 for the window and 1 for the content
/// - `fraction`: Where to click, strictly between 0 (left edge) and 1 (right edge)
/// - `visual_cx`: The visual test context of the window showing the settings tab
fn click_transparency_slider(index: usize, fraction: f32, visual_cx: &mut VisualTestContext) {
    let position = visual_cx.update(|window, cx| {
        window.render_frame(cx);
        let slider = window
            .find_all_by_role(Role::Slider)
            .into_iter()
            .nth(index)
            .expect("the Application page must show both transparency sliders");
        assert!(
            slider.visible(),
            "the slider must be on screen to be clicked"
        );
        let bounds = slider.bounds();
        point(
            bounds.left() + bounds.size.width * fraction,
            bounds.center().y,
        )
    });
    visual_cx.simulate_click(position, Modifiers::none());
    visual_cx.run_until_parked();
}

#[gpui_kit::test]
fn test_transparency_sliders_reach_every_window_only_when_frosted(cx: &mut TestAppContext) {
    let (settings_window, settings_handle, mut settings_cx) = open_fulgur_with_root(cx);
    register_window_in_global_manager(cx, settings_handle.window_id(), &settings_window);
    let (other_window, other_handle, mut other_cx) = open_rendered_window(cx);
    register_window_in_global_manager(cx, other_handle.window_id(), &other_window);
    settings_cx.update(|window, cx| {
        settings_window.update(cx, |this, cx| this.open_settings(window, cx));
    });
    settings_cx.run_until_parked();
    click_sidebar_entry(&ts!("settings.app.title"), &mut settings_cx);
    // Tall enough to show the whole General group, whose last rows are the sliders.
    settings_cx.simulate_resize(size(px(1200.0), px(2000.0)));
    settings_cx.run_until_parked();
    let transparencies = |other_cx: &mut VisualTestContext| {
        other_cx.update(|_window, cx| {
            let settings = &other_window.read(cx).settings.app_settings;
            (settings.window_transparency, settings.content_transparency)
        })
    };

    click_transparency_slider(0, 0.9, &mut settings_cx);
    click_transparency_slider(1, 0.9, &mut settings_cx);
    assert_eq!(
        transparencies(&mut other_cx),
        (40, 20),
        "the sliders must ignore input while windows are not frosted"
    );

    settings_cx.update(|_window, cx| {
        settings_window.update(cx, |this, cx| {
            this.settings.app_settings.window_blur = true;
            this.publish_settings(cx);
        });
    });
    settings_cx.run_until_parked();
    click_transparency_slider(0, 0.9, &mut settings_cx);
    assert_eq!(transparencies(&mut other_cx), (90, 20));
    click_transparency_slider(1, 0.7, &mut settings_cx);
    assert_eq!(transparencies(&mut other_cx), (90, 70));
}
