use super::{
    EditorTab, FromDuplicateParams, FromFileParams, TabLocation, TabTransferData,
    content_fingerprint_from_str,
};
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::settings::EditorSettings;
use crate::fulgur::sync::share::ShareOrigin;
use crate::fulgur::sync::ssh::sftp::RemoteBaseline;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::component::input::Position;
use gpui_kit::component::table::TableDelegate;
use gpui_kit::{
    AppContext, Context, IntoElement, Pixels, Render, SharedString, TestAppContext, Window,
    WindowOptions, div,
};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

struct EmptyView;

impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Build an OS-agnostic temporary test path.
///
/// ### Parameters
/// - `file_name`: The file name to append to the platform temp directory.
///
/// ### Returns
/// - `PathBuf`: A path under `std::env::temp_dir()` suitable for cross-platform tests.
fn temp_test_path(file_name: &str) -> PathBuf {
    std::env::temp_dir().join(file_name)
}

fn make_transfer_data() -> TabTransferData {
    TabTransferData {
        title: SharedString::from("transfer.rs"),
        content: "fn main() {}".to_string(),
        location: TabLocation::Local(std::path::PathBuf::from("/tmp/transfer.rs")),
        modified: false,
        original_content_hash: content_fingerprint_from_str("fn main() {}").0,
        original_content_len: "fn main() {}".len(),
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Rust,
        show_markdown_toolbar: true,
        show_markdown_preview: false,
        file_size_bytes: Some(12),
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        cursor_position: Position::default(),
        csv_view_mode: super::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
    }
}

#[gpui_kit::test]
fn test_editor_tab_new_construction(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::new(TabId(7), "Scratch", window, cx, &settings);
            assert_eq!(tab.id, TabId(7));
            assert_eq!(tab.title, SharedString::from("Scratch"));
            assert!(tab.file_path().is_none());
            assert!(!tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("").0
            );
            assert_eq!(tab.original_content_len, 0);
            assert_eq!(tab.encoding, "UTF-8");
            assert_eq!(tab.language, SupportedLanguage::Plain);
            assert_eq!(
                tab.show_markdown_toolbar,
                settings.markdown_settings.show_markdown_toolbar
            );
            assert_eq!(
                tab.show_markdown_preview,
                settings.markdown_settings.show_markdown_preview
            );
            assert_eq!(tab.file_size_bytes, None);
            assert_eq!(tab.file_last_modified, None);
            assert_eq!(tab.content.read(cx).text().to_string(), "");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_from_share_construction(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut settings = EditorSettings::new();
    settings.markdown_settings.show_markdown_toolbar = true;
    settings.markdown_settings.show_markdown_preview = false;

    let contents = "fn main() {\n    println!(\"hi\");\n}".to_string();
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let origin = ShareOrigin {
                source_device_name: Some("Work laptop".to_string()),
                shared_at: None,
                size_bytes: contents.len() as u64,
            };
            let tab = EditorTab::from_share(
                TabId(9),
                &contents,
                "shared.rs".to_string(),
                origin.clone(),
                window,
                cx,
                &settings,
            );
            assert_eq!(tab.id, TabId(9));
            assert_eq!(tab.title, SharedString::from("shared.rs"));
            assert!(tab.file_path().is_none());
            assert_eq!(tab.location.share_origin(), Some(&origin));
            assert!(tab.is_renameable());
            assert!(tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("").0
            );
            assert_eq!(tab.original_content_len, 0);
            assert_eq!(tab.encoding, "UTF-8");
            assert_eq!(tab.language, SupportedLanguage::Rust);
            assert!(tab.show_markdown_toolbar);
            assert!(!tab.show_markdown_preview);
            assert_eq!(tab.file_size_bytes, None);
            assert_eq!(tab.file_last_modified, None);
            assert_eq!(tab.content.read(cx).text().to_string(), contents);
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_from_file_construction(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let path = temp_test_path("test_file.md");
    let contents = "# title\nbody".to_string();
    let disk_modified = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let params = FromFileParams {
        id: TabId(13),
        path: path.clone(),
        contents: contents.clone(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: true,
        file_last_modified: Some(disk_modified),
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_file(params, window, cx, &settings);
            assert_eq!(tab.id, TabId(13));
            assert_eq!(tab.title, SharedString::from("test_file.md"));
            assert_eq!(tab.file_path().cloned(), Some(path));
            assert!(tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str(&contents).0
            );
            assert_eq!(tab.original_content_len, contents.len());
            assert_eq!(tab.encoding, "UTF-8");
            assert_eq!(tab.language, SupportedLanguage::Markdown);
            assert_eq!(tab.file_size_bytes, Some(12));
            assert_eq!(tab.file_last_modified, Some(disk_modified));
            assert_eq!(tab.content.read(cx).text().to_string(), "# title\nbody");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_awaiting_file_content_starts_locked_and_sized_for_the_file(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let large_len = super::LARGE_FILE_THRESHOLD_BYTES + 1;

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let small = EditorTab::from_file_awaiting_content(
                TabId(1),
                temp_test_path("placeholder.md"),
                12,
                window,
                cx,
                &settings,
            );
            assert!(small.awaiting_content);
            assert!(!small.modified);
            assert!(!small.large_file);
            assert!(!small.content.read(cx).is_editable());
            assert_eq!(small.language, SupportedLanguage::Markdown);
            assert_eq!(small.file_size_bytes, Some(12));
            assert_eq!(small.file_last_modified, None);

            let large = EditorTab::from_file_awaiting_content(
                TabId(2),
                temp_test_path("placeholder.log"),
                large_len,
                window,
                cx,
                &settings,
            );
            assert!(large.awaiting_content);
            assert!(
                large.large_file,
                "a placeholder for a large file must render as the large file will"
            );
            assert_eq!(large.file_size_bytes, Some(large_len));
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_from_duplicate_construction(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromDuplicateParams {
        id: TabId(22),
        title: SharedString::from("copy.rs"),
        current_content: "let value = 42;".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Rust,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_duplicate(params, window, cx, &settings);
            assert_eq!(tab.id, TabId(22));
            assert_eq!(tab.title, SharedString::from("copy.rs"));
            assert!(tab.file_path().is_none());
            assert!(tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("").0
            );
            assert_eq!(tab.original_content_len, 0);
            assert_eq!(tab.encoding, "UTF-8");
            assert_eq!(tab.language, SupportedLanguage::Rust);
            assert_eq!(tab.file_size_bytes, None);
            assert_eq!(tab.file_last_modified, None);
            assert_eq!(tab.content.read(cx).text().to_string(), "let value = 42;");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_check_modified_and_mark_as_saved(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(31),
        path: temp_test_path("modified_state.md"),
        contents: "original".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            assert!(!tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("original").0
            );
            assert_eq!(tab.original_content_len, "original".len());

            tab.content.update(cx, |content, cx| {
                content.set_value("changed", window, cx);
            });

            assert!(tab.check_modified(cx));
            assert!(tab.modified);

            tab.mark_as_saved(cx);
            assert!(!tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("changed").0
            );
            assert_eq!(tab.original_content_len, "changed".len());
            assert!(!tab.check_modified(cx));

            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_recovered_file_stays_modified_after_edit_and_undo(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(34),
        path: temp_test_path("recovered.md"),
        contents: "recovered content".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: true,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            assert!(!tab.saved_baseline_known);
            assert!(tab.content_differs_from_original(cx));

            tab.content.update(cx, |content, cx| {
                content.set_value("temporary edit", window, cx);
                content.set_value("recovered content", window, cx);
            });

            assert!(
                tab.check_modified(cx),
                "returning to recovered text must stay dirty while its saved baseline is unknown"
            );

            tab.mark_as_saved(cx);
            assert!(tab.saved_baseline_known);
            assert!(!tab.content_differs_from_original(cx));
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_check_modified_detects_same_length_content_change(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(32),
        path: temp_test_path("modified_same_len.md"),
        contents: "abcd".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.content.update(cx, |content, cx| {
                content.set_value("abce", window, cx);
            });
            assert!(tab.check_modified(cx));
            assert!(tab.modified);
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_check_modified_handles_multibyte_utf8_content(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(33),
        path: temp_test_path("modified_utf8.md"),
        contents: "\u{00E9}\u{1F642}\u{6F22}".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            assert!(
                !tab.check_modified(cx),
                "unchanged UTF-8 content must remain unmodified"
            );
            tab.content.update(cx, |content, cx| {
                content.set_value("\u{00E9}\u{1F643}\u{6F22}", window, cx);
            });
            assert!(
                tab.check_modified(cx),
                "changing a multibyte character must set modified=true"
            );
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_from_file_title_is_file_name_clean_and_dirty(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();

    let clean = FromFileParams {
        id: TabId(41),
        path: temp_test_path("clean.md"),
        contents: "clean".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };
    let dirty = FromFileParams {
        id: TabId(42),
        path: temp_test_path("dirty.md"),
        contents: "dirty".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: true,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let clean_tab = EditorTab::from_file(clean, window, cx, &settings);
            let dirty_tab = EditorTab::from_file(dirty, window, cx, &settings);

            assert_eq!(clean_tab.title, SharedString::from("clean.md"));
            assert_eq!(dirty_tab.title, SharedString::from("dirty.md"));
            assert!(dirty_tab.modified);

            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_get_suggested_filename_of_modified_file(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(51),
        path: temp_test_path("suggested_name.md"),
        contents: "content".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: true,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_file(params, window, cx, &settings);
            assert_eq!(tab.title, SharedString::from("suggested_name.md"));
            assert_eq!(
                tab.get_suggested_filename(),
                Some("suggested_name.md".to_string())
            );

            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_share_file_name_uses_local_file_name(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(52),
        path: temp_test_path("shared_name.md"),
        contents: "content".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: true,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_file(params, window, cx, &settings);
            assert_eq!(tab.share_file_name(), "shared_name.md");

            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_share_file_name_uses_renamed_title_for_untitled_tab(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let renamed = EditorTab::new(TabId(53), "notes.md", window, cx, &settings);
            assert!(renamed.file_path().is_none());
            assert_eq!(renamed.share_file_name(), "notes.md");

            let default_tab = EditorTab::new(TabId(54), "Untitled 2", window, cx, &settings);
            assert_eq!(default_tab.share_file_name(), "Untitled");

            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

// ========== from_transfer() tests ==========

#[gpui_kit::test]
fn test_from_transfer_preserves_all_fields(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab =
                EditorTab::from_transfer(TabId(99), make_transfer_data(), window, cx, &settings);
            assert_eq!(tab.id, TabId(99));
            assert_eq!(tab.title, SharedString::from("transfer.rs"));
            assert_eq!(
                tab.file_path().cloned(),
                Some(std::path::PathBuf::from("/tmp/transfer.rs"))
            );
            assert!(!tab.modified);
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("fn main() {}").0
            );
            assert_eq!(tab.original_content_len, "fn main() {}".len());
            assert_eq!(tab.encoding, "UTF-8");
            assert_eq!(tab.language, SupportedLanguage::Rust);
            assert!(tab.show_markdown_toolbar);
            assert!(!tab.show_markdown_preview);
            assert_eq!(tab.file_size_bytes, Some(12));
            assert!(tab.file_last_modified.is_none());
            assert_eq!(tab.content.read(cx).text().to_string(), "fn main() {}");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_from_transfer_assigns_new_id(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab =
                EditorTab::from_transfer(TabId(77), make_transfer_data(), window, cx, &settings);
            assert_eq!(
                tab.id,
                TabId(77),
                "id must be the parameter, not from transfer data"
            );
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_from_transfer_untitled_no_file_metadata(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let data = TabTransferData {
        title: SharedString::from("Untitled"),
        content: "scratch content".to_string(),
        location: TabLocation::Untitled,
        modified: false,
        original_content_hash: content_fingerprint_from_str("").0,
        original_content_len: 0,
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Plain,
        show_markdown_toolbar: false,
        show_markdown_preview: false,
        file_size_bytes: None,
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        cursor_position: Position::default(),
        csv_view_mode: super::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_transfer(TabId(1), data, window, cx, &settings);
            assert!(tab.file_path().is_none());
            assert!(tab.file_size_bytes.is_none());
            assert!(tab.file_last_modified.is_none());
            assert_eq!(tab.content.read(cx).text().to_string(), "scratch content");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_from_transfer_modified_state_preserved(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let data = TabTransferData {
        title: SharedString::from("changed.md"),
        content: "edited content".to_string(),
        location: TabLocation::Local(std::path::PathBuf::from("/tmp/changed.md")),
        modified: true,
        original_content_hash: content_fingerprint_from_str("original content").0,
        original_content_len: "original content".len(),
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Markdown,
        show_markdown_toolbar: false,
        show_markdown_preview: false,
        file_size_bytes: None,
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        cursor_position: Position::default(),
        csv_view_mode: super::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_transfer(TabId(2), data, window, cx, &settings);
            assert!(tab.modified, "modified flag must be preserved");
            assert_eq!(
                tab.original_content_hash,
                content_fingerprint_from_str("original content").0,
                "original content must differ from current"
            );
            assert_eq!(tab.content.read(cx).text().to_string(), "edited content");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_from_transfer_preserves_language(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let data = TabTransferData {
        title: SharedString::from("script.py"),
        content: "print('hello')".to_string(),
        location: TabLocation::Untitled,
        modified: false,
        original_content_hash: content_fingerprint_from_str("print('hello')").0,
        original_content_len: "print('hello')".len(),
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Python,
        show_markdown_toolbar: false,
        show_markdown_preview: false,
        file_size_bytes: None,
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        cursor_position: Position::default(),
        csv_view_mode: super::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_transfer(TabId(3), data, window, cx, &settings);
            assert_eq!(tab.language, SupportedLanguage::Python);
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_from_transfer_preserves_markdown_flags(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let data = TabTransferData {
        title: SharedString::from("note.md"),
        content: "# Note".to_string(),
        location: TabLocation::Untitled,
        modified: false,
        original_content_hash: content_fingerprint_from_str("# Note").0,
        original_content_len: "# Note".len(),
        saved_baseline_known: true,
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        saved_line_ending: LineEnding::Lf,
        lossy_decode: false,
        language: SupportedLanguage::Markdown,
        show_markdown_toolbar: true,
        show_markdown_preview: true,
        file_size_bytes: None,
        file_last_modified: None,
        file_missing: false,
        remote_baseline: RemoteBaseline::default(),
        cursor_position: Position::default(),
        csv_view_mode: super::CsvViewMode::Text,
        csv_delimiter: b',',
        color_tag: None,
        log_view: false,
        read_only: false,
        awaiting_content: false,
        search: None,
    };
    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_transfer(TabId(4), data, window, cx, &settings);
            assert!(tab.show_markdown_toolbar);
            assert!(tab.show_markdown_preview);
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_editor_tab_from_file_csv_defaults_to_table(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(70),
        path: temp_test_path("data.csv"),
        contents: "name,age\nAlice,30\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_file(params, window, cx, &settings);
            assert_eq!(tab.language, SupportedLanguage::Csv);
            assert_eq!(tab.csv_view_mode, super::CsvViewMode::Table);
            assert_eq!(tab.csv_delimiter, b',');
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[test]
fn test_initial_csv_state_large_file_forces_text_mode() {
    let mut content = String::from("name,age\n");
    let threshold =
        usize::try_from(super::LARGE_FILE_THRESHOLD_BYTES).expect("threshold fits in usize");
    content.push_str(&"x".repeat(threshold));
    let (mode, delimiter) = super::initial_csv_state(SupportedLanguage::Csv, &content);
    assert_eq!(mode, super::CsvViewMode::Text);
    assert_eq!(delimiter, b',');
}

#[test]
fn test_initial_csv_state_small_file_uses_table_mode() {
    let (mode, delimiter) =
        super::initial_csv_state(SupportedLanguage::Csv, "name;age\nAlice;30\n");
    assert_eq!(mode, super::CsvViewMode::Table);
    assert_eq!(delimiter, b';');
}

#[gpui_kit::test]
fn test_editor_tab_from_file_csv_detects_semicolon(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(71),
        path: temp_test_path("euro.csv"),
        contents: "name;age\nAlice;30\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_file(params, window, cx, &settings);
            assert_eq!(tab.csv_delimiter, b';');
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_csv_table_insert_row_commits_to_buffer(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(72),
        path: temp_test_path("grid.csv"),
        contents: "a,b\n1,2\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.ensure_csv_table(window, cx);
            let table = tab.csv_table.clone().expect("table should be built");
            table.update(cx, |state, cx| {
                state.delegate_mut().insert_row_below(window, cx);
            });
            assert_eq!(tab.content.read(cx).text().to_string(), "a,b\n1,2\n,\n");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_csv_table_move_column_reorders_data(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(73),
        path: temp_test_path("reorder.csv"),
        contents: "a,b,c\n1,2,3\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.ensure_csv_table(window, cx);
            let table = tab.csv_table.clone().expect("table should be built");
            // Grid column 1 is data column "a"; move it to grid column 3 (last).
            table.update(cx, |state, cx| {
                state.delegate_mut().move_column(1, 3, window, cx);
            });
            assert_eq!(tab.content.read(cx).text().to_string(), "b,c,a\n2,3,1\n");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

/// Open a CSV document in a test window and fit each of its data columns.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `contents`: The CSV document
///
/// ### Returns
/// - `Vec<Pixels>`: The width of each data column after its fit
fn fitted_csv_column_widths(cx: &mut TestAppContext, contents: &str) -> Vec<Pixels> {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(74),
        path: temp_test_path("fit.csv"),
        contents: contents.to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        let mut widths = Vec::new();
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.ensure_csv_table(window, cx);
            let table = tab.csv_table.clone().expect("table should be built");
            widths = table.update(cx, |state, cx| {
                let grid_columns = 1..state.delegate().columns_count(cx);
                grid_columns
                    .map(|col_ix| {
                        assert!(state.fit_col(col_ix, window, cx));
                        state.col_width(col_ix).expect("column should exist")
                    })
                    .collect()
            });
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
        widths
    })
}

#[gpui_kit::test]
fn test_csv_fit_gives_wide_glyphs_more_room_than_narrow_ones(cx: &mut TestAppContext) {
    let wide = "\u{1F600}".repeat(10);
    let widths = fitted_csv_column_widths(cx, &format!("x,y\n{wide},iiiiiiiiii\n"));
    assert!(widths[0] > widths[1], "{widths:?}");
}

#[gpui_kit::test]
fn test_csv_fit_uses_the_widest_line_of_a_multiline_cell(cx: &mut TestAppContext) {
    let widths = fitted_csv_column_widths(cx, "x,y\n\"aaaaaaaaaa\n\nbb\",aaaaaaaaaa\n");
    assert_eq!(widths[0], widths[1]);
}

#[gpui_kit::test]
fn test_csv_fit_counts_the_header(cx: &mut TestAppContext) {
    let widths = fitted_csv_column_widths(cx, "a long header,y\n1,a long header\n");
    assert_eq!(widths[0], widths[1]);
}

#[gpui_kit::test]
fn test_csv_fit_reaches_a_long_cell_outside_the_measured_sample(cx: &mut TestAppContext) {
    let mut contents = String::from("x,y\n");
    for row_ix in 0..5000 {
        let first = if row_ix == 1237 {
            "a long outlier value"
        } else {
            "1"
        };
        contents.push_str(first);
        contents.push_str(",a long outlier value\n");
    }
    let widths = fitted_csv_column_widths(cx, &contents);
    assert_eq!(widths[0], widths[1]);
}

#[gpui_kit::test]
fn test_csv_fit_leaves_the_row_number_column_alone(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = FromFileParams {
        id: TabId(75),
        path: temp_test_path("fit_row_numbers.csv"),
        contents: "x\n1\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.ensure_csv_table(window, cx);
            let table = tab.csv_table.clone().expect("table should be built");
            table.update(cx, |state, cx| {
                assert!(state.delegate_mut().fit_column(0, window, cx).is_none());
                assert!(state.delegate_mut().fit_column(9, window, cx).is_none());
                assert!(!state.fit_col(0, window, cx));
            });
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_enter_large_file_mode_drops_the_features_large_files_skip(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let mut settings = EditorSettings::new();
    settings.highlight_colors = true;
    let params = FromFileParams {
        id: TabId(78),
        path: temp_test_path("grown_past_threshold.csv"),
        contents: "a,b\n1,2\n".to_string(),
        encoding: "UTF-8".to_string(),
        line_ending: LineEnding::Lf,
        is_modified: false,
        file_last_modified: None,
    };

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.ensure_csv_table(window, cx);
            assert!(
                tab.csv_table.is_some(),
                "fixture should start in table view"
            );
            assert!(
                tab.highlight_colors,
                "fixture should start with swatches on"
            );

            tab.enter_large_file_mode(window, cx);

            assert!(tab.large_file);
            assert!(!tab.highlight_colors);
            assert!(tab.csv_table.is_none());
            assert_eq!(tab.csv_view_mode, super::CsvViewMode::Text);
            tab.set_original_content_from_str("a,b\n1,2\n3,4\n");
            assert_eq!(
                tab.original_content_hash, 0,
                "a large-file baseline must be tracked by length only"
            );
            tab.update_settings(window, cx, &settings);
            assert!(
                !tab.highlight_colors,
                "a settings refresh must not turn features back on"
            );
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

/// Build the parameters of a clean local tab holding a file in buffer form.
///
/// ### Arguments
/// - `contents`: The buffer text
/// - `line_ending`: The file's line-ending style
///
/// ### Returns
/// - `FromFileParams`: The parameters of the tab
fn clean_file_params(contents: &str, line_ending: LineEnding) -> FromFileParams {
    FromFileParams {
        id: TabId(21),
        path: temp_test_path("line_endings.txt"),
        contents: contents.to_string(),
        encoding: "UTF-8".to_string(),
        line_ending,
        is_modified: false,
        file_last_modified: None,
    }
}

#[gpui_kit::test]
fn test_converting_a_mixed_file_normalizes_its_buffer(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = clean_file_params("a\r\nb\nc", LineEnding::Mixed);

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            assert!(tab.convert_line_endings(LineEnding::Crlf, window, cx));
            assert_eq!(tab.line_ending, LineEnding::Crlf);
            assert_eq!(tab.content.read(cx).text().to_string(), "a\nb\nc");
            assert!(tab.modified, "a conversion is an unsaved change");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_converting_line_endings_is_refused_by_a_read_only_tab(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();
    let params = clean_file_params("a\nb", LineEnding::Lf);

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let mut tab = EditorTab::from_file(params, window, cx, &settings);
            tab.make_read_only(cx);
            assert!(!tab.convert_line_endings(LineEnding::Crlf, window, cx));
            assert_eq!(tab.line_ending, LineEnding::Lf);
            assert!(!tab.modified);
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}

#[gpui_kit::test]
fn test_a_received_crlf_share_opens_in_buffer_form(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let settings = EditorSettings::new();

    cx.update(|cx| {
        cx.open_window(WindowOptions::default(), |window, cx| {
            let tab = EditorTab::from_share(
                TabId(22),
                "a\r\nb\r\n",
                "shared.txt".to_string(),
                ShareOrigin {
                    source_device_name: None,
                    shared_at: None,
                    size_bytes: 8,
                },
                window,
                cx,
                &settings,
            );
            assert_eq!(tab.line_ending, LineEnding::Crlf);
            assert_eq!(tab.content.read(cx).text().to_string(), "a\nb\n");
            cx.new(|_| EmptyView)
        })
        .expect("failed to open test window");
    });
}
