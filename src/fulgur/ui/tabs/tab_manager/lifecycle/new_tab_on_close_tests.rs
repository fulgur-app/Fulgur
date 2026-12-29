use crate::fulgur::{
    Fulgur,
    tab::TabId,
    ui::tabs::{
        color_tag::ColorTag,
        editor_tab::{EditorTab, TabTitle},
    },
};
use crate::test_support::{
    dispatch_dialog_action, has_active_dialog, setup_fulgur, setup_fulgur_with_root,
};
use gpui_kit::base::actions::Confirm;
use gpui_kit::{App, Context, TestAppContext, Window};

/// Collect the ids of the currently open tabs
///
/// ### Arguments
/// - `fulgur`: The window state to read the tabs from
/// - `cx`: The application context
///
/// ### Returns
/// - `Vec<TabId>`: The ids of every open tab, in tab-strip order
fn tab_ids(fulgur: &Fulgur, cx: &App) -> Vec<TabId> {
    fulgur.tabs.iter().map(|t| t.read(cx).id()).collect()
}

/// Turn the setting on and open tabs that all hold text
///
/// ### Arguments
/// - `fulgur`: The window state to prepare
/// - `count`: The total number of open tabs wanted
/// - `window`: The window context
/// - `cx`: The application context
///
/// ### Returns
/// - `Vec<TabId>`: The ids of the open tabs, in tab-strip order
fn open_filled_tabs(
    fulgur: &mut Fulgur,
    count: usize,
    window: &mut Window,
    cx: &mut Context<Fulgur>,
) -> Vec<TabId> {
    fulgur.settings.app_settings.new_tab_on_close = true;
    while fulgur.tabs.len() < count {
        fulgur.new_tab(window, cx);
    }
    let ids = tab_ids(fulgur, cx);
    for id in &ids {
        fulgur
            .update_editor_tab(*id, cx, |editor, cx| {
                editor
                    .content
                    .update(cx, |content, cx| content.set_value("text", window, cx));
            })
            .expect("expected an editor tab to fill");
    }
    ids
}

/// Assert that the last tab is blank and that every tab before it is an expected one
///
/// ### Arguments
/// - `fulgur`: The window state to check
/// - `kept`: The ids expected before the blank tab
/// - `cx`: The application context
fn assert_kept_then_one_blank(fulgur: &Fulgur, kept: &[TabId], cx: &App) {
    let ids = tab_ids(fulgur, cx);
    assert_eq!(ids.len(), kept.len() + 1);
    assert_eq!(&ids[..kept.len()], kept);
    assert_eq!(
        fulgur.reusable_scratch_tab_id(cx),
        ids.last().copied(),
        "the last tab must be blank"
    );
}

#[gpui_kit::test]
fn closing_a_tab_opens_nothing_when_the_setting_is_off(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 2, window, cx);
            this.settings.app_settings.new_tab_on_close = false;
            this.close_tab(ids[0], window, cx);
            assert_eq!(tab_ids(this, cx), [ids[1]]);
        });
    });
}

#[gpui_kit::test]
fn closing_three_tabs_opens_a_single_new_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 4, window, cx);
            for index in 0..3 {
                this.close_tab(ids[index], window, cx);
                assert_kept_then_one_blank(this, &ids[index + 1..], cx);
            }
        });
    });
}

#[gpui_kit::test]
fn closing_the_active_tab_focuses_the_new_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 3, window, cx);
            this.activate_tab(ids[0], window, cx);
            this.close_active_tab(window, cx);
            assert_kept_then_one_blank(this, &ids[1..], cx);
            assert_eq!(this.active_tab_id, this.reusable_scratch_tab_id(cx));
        });
    });
}

#[gpui_kit::test]
fn closing_a_background_tab_keeps_the_active_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 3, window, cx);
            this.activate_tab(ids[1], window, cx);
            this.close_tab(ids[0], window, cx);
            assert_kept_then_one_blank(this, &ids[1..], cx);
            assert_eq!(this.active_tab_id, Some(ids[1]));
        });
    });
}

#[gpui_kit::test]
fn confirming_the_unsaved_changes_prompt_focuses_the_new_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let ids = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 2, window, cx);
            this.activate_tab(ids[0], window, cx);
            this.update_editor_tab(ids[0], cx, |editor, _| editor.modified = true)
                .expect("expected an editor tab to flag as modified");
            this.close_active_tab(window, cx);
            ids
        })
    });

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

    visual_cx.update(|_, cx| {
        let this = fulgur.read(cx);
        assert_kept_then_one_blank(this, &ids[1..], cx);
        assert_eq!(this.active_tab_id, this.reusable_scratch_tab_id(cx));
    });
}

#[gpui_kit::test]
fn closing_the_only_tab_activates_the_new_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 1, window, cx);
            this.close_tab(ids[0], window, cx);
            assert_kept_then_one_blank(this, &[], cx);
            assert_eq!(this.active_tab_id, this.reusable_scratch_tab_id(cx));
        });
    });
}

#[gpui_kit::test]
fn closing_the_blank_tab_does_not_replace_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 1, window, cx);
            this.new_tab(window, cx);
            this.close_active_tab(window, cx);
            assert_eq!(tab_ids(this, cx), ids);
        });
    });
}

#[gpui_kit::test]
fn bulk_closes_leave_a_single_blank_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 5, window, cx);
            this.close_tabs_to_left(1, window, cx);
            assert_kept_then_one_blank(this, &ids[1..], cx);
            this.close_tabs_to_right(2, window, cx);
            assert_kept_then_one_blank(this, &ids[1..4], cx);
            this.close_other_tabs(ids[2], window, cx);
            assert_kept_then_one_blank(this, &ids[2..3], cx);
            assert_eq!(this.active_tab_id, Some(ids[2]));
            this.close_all_tabs(window, cx);
            assert_kept_then_one_blank(this, &[], cx);
            assert_eq!(this.active_tab_id, this.reusable_scratch_tab_id(cx));
        });
    });
}

#[gpui_kit::test]
fn close_all_keeps_the_new_tab_across_unsaved_changes_prompts(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 3, window, cx);
            this.update_editor_tab(ids[1], cx, |editor, _| editor.modified = true)
                .expect("expected an editor tab to flag as modified");
            this.close_all_tabs(window, cx);
            assert_eq!(tab_ids(this, cx)[..2], ids[1..]);
        });
    });
    assert!(has_active_dialog(&mut visual_cx));

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

    assert!(!has_active_dialog(&mut visual_cx));
    visual_cx.update(|_, cx| assert_kept_then_one_blank(fulgur.read(cx), &[], cx));
}

#[gpui_kit::test]
fn closing_a_renamed_or_colored_empty_tab_opens_a_new_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let customizations: [fn(&mut EditorTab); 2] = [
        |editor| editor.title = TabTitle::named("Groceries"),
        |editor| editor.color_tag = Some(ColorTag::Red),
    ];
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let ids = open_filled_tabs(this, 1, window, cx);
            for customize in customizations {
                this.new_tab(window, cx);
                let customized_id = this.active_tab_id.expect("expected an active tab");
                this.update_editor_tab(customized_id, cx, |editor, _| customize(editor))
                    .expect("expected an editor tab to customize");
                this.close_tab(customized_id, window, cx);
                assert_kept_then_one_blank(this, &ids, cx);
                let blank_id = this
                    .reusable_scratch_tab_id(cx)
                    .expect("expected a trailing blank tab");
                this.close_tab(blank_id, window, cx);
                assert_eq!(tab_ids(this, cx), ids);
            }
        });
    });
}
