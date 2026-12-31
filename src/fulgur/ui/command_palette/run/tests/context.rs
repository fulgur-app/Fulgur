use super::{context_with_active_editor, run};
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::{
    Fulgur,
    languages::supported_languages::SupportedLanguage,
    settings::ServerProfile,
    ui::command_palette::{PaletteCommand, PaletteContext},
    ui::tabs::editor_tab::{CsvViewMode, TabLocation},
};
use crate::test_support::{setup_fulgur, temp_test_path};
use gpui_kit::TestAppContext;

// ========== palette_context ==========

#[gpui_kit::test]
fn a_file_backed_tab_cannot_be_renamed(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.location = TabLocation::Local(temp_test_path("fulgur-palette-named.txt"));
    });

    assert!(!context.is_renameable);
    assert!(context.has_selectable_text);
}

#[gpui_kit::test]
fn a_csv_table_hides_the_selectable_text(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let (table, text) = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, cx| {
                editor.language = SupportedLanguage::Csv;
                editor.csv_view_mode = CsvViewMode::Table;
                let warning = editor.ensure_csv_table(window, cx);
                assert!(warning.is_none(), "the table should be built");
            })
            .expect("the test window should start on an editor tab");
            let table = this.palette_context(cx);
            this.update_active_editor_tab(cx, |editor, _| {
                editor.csv_view_mode = CsvViewMode::Text;
            })
            .expect("the CSV tab should still be active");
            (table, this.palette_context(cx))
        })
    });

    assert!(!table.has_selectable_text);
    assert!(text.has_selectable_text);
}

#[gpui_kit::test]
fn an_untitled_buffer_offers_an_editor_without_a_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |_| {});

    assert_eq!(
        context,
        PaletteContext {
            tab_count: 1,
            active_tab_index: Some(0),
            has_editor_tab: true,
            is_renameable: true,
            has_selectable_text: true,
            word_count_available: true,
            soft_wrap_available: true,
            color_picker_available: true,
            convertible_line_ending: Some(LineEnding::Lf),
            editable_language: Some(SupportedLanguage::Plain),
            ..PaletteContext::default()
        }
    );
}

#[gpui_kit::test]
fn a_window_without_tabs_derives_the_empty_context(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.close_all_tabs(window, cx);
            this.palette_context(cx)
        })
    });

    assert_eq!(context, PaletteContext::default());
}

#[gpui_kit::test]
fn both_markdown_flavours_count_as_markdown(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    for language in [
        SupportedLanguage::Markdown,
        SupportedLanguage::MarkdownInline,
    ] {
        let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
            editor.language = language;
            editor.location = TabLocation::Local(temp_test_path("fulgur-palette-notes.md"));
        });

        assert!(context.is_markdown, "{language:?} should count as Markdown");
        assert!(context.has_local_path);
        assert!(!context.is_csv);
        assert!(!context.log_toggle_available);
    }
}

#[gpui_kit::test]
fn a_csv_tab_is_flagged_as_csv(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.language = SupportedLanguage::Csv;
    });

    assert!(context.is_csv);
    assert!(!context.is_markdown);
    assert!(context.soft_wrap_available);
}

#[gpui_kit::test]
fn a_csv_table_cannot_be_soft_wrapped(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.language = SupportedLanguage::Csv;
        editor.csv_view_mode = CsvViewMode::Table;
    });

    assert!(!context.soft_wrap_available);
}

#[gpui_kit::test]
fn the_large_file_guard_reaches_the_context(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.language = SupportedLanguage::Markdown;
        editor.large_file = true;
    });

    assert!(context.is_large_file);
    assert!(context.is_markdown);
    assert!(!context.word_count_available);
    assert!(!context.soft_wrap_available);
}

#[gpui_kit::test]
fn a_log_view_cannot_count_its_words(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.log_view = true;
    });

    assert!(!context.word_count_available);
    assert!(!context.color_picker_available);
    assert!(context.soft_wrap_available);
}

#[gpui_kit::test]
fn the_log_toggle_follows_the_local_file_extension(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let log_context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.location = TabLocation::Local(temp_test_path("fulgur-palette-app.log"));
    });
    assert!(log_context.log_toggle_available);
    assert!(log_context.has_local_path);

    let rust_context = context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.location = TabLocation::Local(temp_test_path("fulgur-palette-main.rs"));
    });
    assert!(!rust_context.log_toggle_available);
}

#[gpui_kit::test]
fn a_settings_tab_hides_the_editor_state_of_the_tab_behind_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    context_with_active_editor(&fulgur, &mut visual_cx, |editor| {
        editor.language = SupportedLanguage::Markdown;
        editor.location = TabLocation::Local(temp_test_path("fulgur-palette-app.log"));
    });

    let context = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.open_settings(window, cx);
            this.palette_context(cx)
        })
    });

    assert_eq!(
        context,
        PaletteContext {
            tab_count: 2,
            active_tab_index: Some(1),
            ..PaletteContext::default()
        }
    );
}

#[gpui_kit::test]
fn recent_files_and_active_profiles_come_from_the_window_settings(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let (inactive_profile, active_profile) = visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.settings
                .recent_files
                .add_file(temp_test_path("fulgur-palette-recent.txt"));
            let sync = &mut this.settings.app_settings.synchronization_settings;
            sync.is_synchronization_activated = true;
            sync.profiles.push(ServerProfile::new("Inactive"));
            let inactive_profile = this.palette_context(cx);

            let sync = &mut this.settings.app_settings.synchronization_settings;
            sync.profiles[0].is_active = true;
            (inactive_profile, this.palette_context(cx))
        })
    });

    assert!(inactive_profile.has_recent_files);
    assert!(!inactive_profile.has_active_sync_profile);
    assert!(active_profile.has_active_sync_profile);
}

#[gpui_kit::test]
fn the_remote_history_reaches_the_context_and_its_command_clears_it(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let (empty, filled, cleared) = visual_cx.update(|window, cx| {
        let empty = fulgur.read(cx).palette_context(cx);
        Fulgur::record_remote_history_url("ssh://host/".to_string(), cx);
        let filled = fulgur.read(cx).palette_context(cx);
        fulgur.update(cx, |this, cx| {
            run(this, PaletteCommand::ClearRemoteHistory, window, cx);
        });
        (empty, filled, fulgur.read(cx).palette_context(cx))
    });

    assert!(!empty.has_remote_history);
    assert!(filled.has_remote_history);
    assert!(
        !cleared.has_remote_history,
        "running the command must forget every remote URL"
    );
}
