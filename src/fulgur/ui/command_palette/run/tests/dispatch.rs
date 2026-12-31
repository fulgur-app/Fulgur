use super::{active_text, context_with_active_editor, run};
use crate::fulgur::{
    editor_tab::WhitespaceCleanup, languages::supported_languages::SupportedLanguage, tab::Tab,
    ui::command_palette::PaletteCommand, ui::menus::CleanWhitespace,
};
use crate::test_support::{UiDriver, open_fulgur_with_root, setup_fulgur};
use gpui_kit::component::input::Undo;
use gpui_kit::{Entity, TestAppContext};

#[gpui_kit::test]
fn new_file_opens_and_activates_a_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::NewFile, window, cx);

            assert_eq!(this.tabs.len(), 2);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn next_and_previous_tab_wrap_around_the_strip(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            // Three tabs, so stepping forward and backward land on different tabs.
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), Some(2));

            run(this, PaletteCommand::NextTab, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(0));

            run(this, PaletteCommand::PreviousTab, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(2));

            run(this, PaletteCommand::PreviousTab, window, cx);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn duplicate_active_tab_copies_the_active_buffer_next_to_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.content.update(cx, |content, cx| {
                    content.set_value("duplicated text", window, cx);
                });
            });
            run(this, PaletteCommand::DuplicateActiveTab, window, cx);

            assert_eq!(this.tabs.len(), 3);
            assert_eq!(this.active_tab_index(cx), Some(2));
            assert_eq!(active_text(this, cx), "duplicated text");
        });
    });
}

#[gpui_kit::test]
fn close_other_tabs_keeps_only_the_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            this.set_active_tab(1, window, cx);
            let active_id = this.active_tab(cx).map(Tab::id);

            run(this, PaletteCommand::CloseOtherTabs, window, cx);

            assert_eq!(this.tabs.len(), 1);
            assert_eq!(this.active_tab(cx).map(Tab::id), active_id);
        });
    });
}

#[gpui_kit::test]
fn an_active_tab_command_without_tabs_is_a_no_op(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.close_all_tabs(window, cx);

            run(this, PaletteCommand::DuplicateActiveTab, window, cx);

            assert_eq!(this.tabs, [] as [Entity<Tab>; 0]);
        });
    });
}

#[gpui_kit::test]
fn toggle_markdown_preview_opens_then_closes_the_preview_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.language = SupportedLanguage::Markdown;
    });

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::ToggleMarkdownPreview, window, cx);
            assert_eq!(this.tabs.len(), 2);
            assert!(matches!(this.active_tab(cx), Some(Tab::MarkdownPreview(_))));

            run(this, PaletteCommand::ToggleMarkdownPreview, window, cx);
            assert_eq!(this.tabs.len(), 1);
            assert!(matches!(this.active_tab(cx), Some(Tab::Editor(_))));
        });
    });
}

#[gpui_kit::test]
fn find_in_file_toggles_the_search_bar(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::FindInFile, window, cx);
            assert!(this.active_search_bar_visible(cx));

            run(this, PaletteCommand::FindInFile, window, cx);
            assert!(!this.active_search_bar_visible(cx));
        });
    });
}

#[gpui_kit::test]
fn find_and_replace_keeps_the_search_bar_open(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::FindAndReplace, window, cx);
            assert!(this.active_search_bar_visible(cx));

            // Unlike Find, Find and Replace never toggles the bar shut.
            run(this, PaletteCommand::FindAndReplace, window, cx);
            assert!(this.active_search_bar_visible(cx));
        });
    });
}

#[gpui_kit::test]
fn a_whitespace_cleanup_is_one_undo_step_and_keeps_every_selection(cx: &mut TestAppContext) {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur.clone(), visual_cx);
    let content = ui.active_editor();
    let dirty = "\tone  \ntwo\t\n\tthree";

    ui.cx.update(|window, cx| {
        content.update(cx, |state, cx| {
            state.set_value(dirty, window, cx);
            // "three" selected backwards, and a caret in the first trailing spaces.
            state.set_selections(vec![(13..18, true), (5..5, false)], cx);
        });
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::TrimTrailingWhitespace, window, cx);
        });
    });
    ui.cx.run_until_parked();

    assert_eq!(ui.active_text(), "\tone\ntwo\n\tthree");
    assert!(ui.active_modified(), "a cleanup is an unsaved change");
    assert!(ui.editor_focused());
    assert_eq!(
        ui.cx.update(|_window, cx| content.read(cx).selections()),
        vec![(10..15, true), (4..4, false)]
    );

    ui.press_action(&Undo);
    assert_eq!(ui.active_text(), dirty);

    // The Edit menu dispatches the same cleanup as an action.
    ui.cx
        .dispatch_action(CleanWhitespace(WhitespaceCleanup::TrimTrailing));
    assert_eq!(ui.active_text(), "\tone\ntwo\n\tthree");
}

#[gpui_kit::test]
fn a_whitespace_cleanup_leaves_a_read_only_tab_alone(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.content.update(cx, |content, cx| {
                    content.set_value("locked  ", window, cx);
                });
                editor.make_read_only(cx);
            });

            run(this, PaletteCommand::TrimTrailingWhitespace, window, cx);
            run(this, PaletteCommand::EnsureFinalNewline, window, cx);

            assert_eq!(active_text(this, cx), "locked  ");
        });
    });
}

#[gpui_kit::test]
fn toggling_soft_wrap_flips_the_active_tab_choice(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings.editor_settings.soft_wrap = false;
            for expected in [Some(true), Some(false)] {
                run(this, PaletteCommand::ToggleSoftWrap, window, cx);
                let editor = this.get_active_editor_tab(cx).expect("editor tab");
                assert_eq!(editor.soft_wrap_override, expected);
            }
        });
    });
}
