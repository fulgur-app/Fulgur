use super::{
    assert_recovery_content, restore_and_settle, restore_and_snapshot, sample_share_origin,
    startup_snapshot,
};
use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::FileMissingProbe;
use crate::fulgur::files::line_ending::LineEnding;
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::state::SnapshotKind;
use crate::fulgur::{
    shared_state::SharedAppState,
    state::persistence::{
        SerializedRemoteSpec, SerializedWindowBounds, TabContent, TabState, WindowState,
        WindowsState, format_modified_time,
    },
    tab::TabId,
    ui::components_utils::UNTITLED,
};
use crate::test_support::{
    notification_count, setup_fulgur_with_root as setup_fulgur, write_with_mtime,
};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::{fs, path::Path, time::Duration};
use tempfile::TempDir;

#[gpui_kit::test]
fn restore_consumes_the_window_slot_and_keeps_other_slots(cx: &mut TestAppContext) {
    let untouched_window = WindowState {
        window_id: 43,
        tabs: vec![TabState {
            tab_id: 20,
            title: UNTITLED.to_string(),
            file_path: None,
            content: Some(TabContent::from("payload of a window not yet opened")),
            last_saved: None,
            remote: None,
            log_view: false,
            color_tag: None,
            share: None,
            encoding: None,
            lossy_decode: false,
            line_ending: None,
            language_override: None,
            soft_wrap_override: None,
        }],
        active_tab_index: Some(0),
        window_bounds: SerializedWindowBounds::default(),
    };
    let mut state = startup_snapshot(TabState {
        tab_id: 10,
        title: UNTITLED.to_string(),
        file_path: None,
        content: Some(TabContent::from("restored payload")),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    });
    state.windows.push(untouched_window);
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let restored = restore_and_snapshot(&fulgur, &mut visual_cx, state);
    assert_recovery_content(&restored.tabs[0], "restored payload");

    let slots = visual_cx.update(|_, cx| {
        let slots = cx.global::<SharedAppState>().restore_state.borrow();
        (
            slots.len(),
            slots[0].is_none(),
            slots[1].as_ref().map(|window| window.window_id),
        )
    });
    assert_eq!(
        slots,
        (2, true, Some(43)),
        "the restored slot must be released while the other window keeps its payload and index"
    );

    let restored_again = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.load_state(window, cx, 0);
            this.build_window_state_without_bounds(cx, SnapshotKind::Blocking)
        })
    });
    assert_eq!(
        restored_again
            .tabs
            .iter()
            .map(|tab| tab.tab_id)
            .collect::<Vec<_>>(),
        vec![10],
        "a consumed slot must leave the window as it is instead of restoring again"
    );
}

#[gpui_kit::test]
fn restored_local_recovery_survives_repeated_snapshots(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("notes.txt");
    fs::write(&path, "saved on disk").expect("write saved file");
    let restored = TabState {
        tab_id: 7,
        title: "notes.txt".to_string(),
        file_path: Some(path.clone()),
        content: Some(TabContent::from("recovered local edits")),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let first = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));
    assert_recovery_content(&first.tabs[0], "recovered local edits");

    let second = restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        WindowsState {
            windows: vec![first],
        },
    );
    assert_recovery_content(&second.tabs[0], "recovered local edits");
    assert_eq!(fs::read_to_string(path).unwrap(), "saved on disk");
}

#[gpui_kit::test]
fn restored_local_recovery_keeps_encoding_and_lossy_flag(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("legacy.txt");
    fs::write(&path, [0x63, 0x61, 0x66, 0xE9]).expect("write legacy file");
    let restored = TabState {
        tab_id: 5,
        title: "legacy.txt".to_string(),
        file_path: Some(path),
        content: Some(TabContent::from("caf\u{e9} edited")),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: Some("windows-1252".to_string()),
        lossy_decode: true,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_eq!(snapshot.tabs[0].encoding.as_deref(), Some("windows-1252"));
    assert!(
        snapshot.tabs[0].lossy_decode,
        "a restored lossy buffer must still require save confirmation"
    );
}

#[gpui_kit::test]
fn recovery_of_a_file_missing_at_launch_keeps_its_path_and_encoding(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("unmounted").join("legacy.txt");
    let restored = TabState {
        tab_id: 9,
        title: "legacy.txt".to_string(),
        file_path: Some(path.clone()),
        content: Some(TabContent::from("caf\u{e9} edited")),
        last_saved: Some("2026-04-07T09:00:00Z".to_string()),
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: Some("windows-1252".to_string()),
        lossy_decode: true,
        line_ending: Some(LineEnding::Crlf),
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let first = restore_and_settle(&fulgur, &mut visual_cx, startup_snapshot(restored));
    let (is_missing, is_modified) = fulgur.read_with(&visual_cx, |this, cx| {
        let editor_tab = this.tabs[0].read(cx).as_editor().expect("editor tab");
        (
            editor_tab.local_file_missing(FileMissingProbe::Reported),
            editor_tab.modified,
        )
    });
    assert!(is_missing, "the restored tab must know its file is missing");
    assert!(is_modified, "the buffer is the only copy of its content");

    let second = restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        WindowsState {
            windows: vec![first],
        },
    );
    let persisted = &second.tabs[0];
    assert_recovery_content(persisted, "caf\u{e9} edited");
    assert_eq!(persisted.file_path.as_deref(), Some(path.as_path()));
    assert_eq!(persisted.title, "legacy.txt");
    assert_eq!(persisted.encoding.as_deref(), Some("windows-1252"));
    assert!(
        persisted.lossy_decode,
        "a restored lossy buffer must still require save confirmation"
    );
    assert_eq!(persisted.line_ending, Some(LineEnding::Crlf));
    assert!(
        persisted.last_saved.is_none(),
        "a missing file records no version, so its reappearance raises a conflict"
    );
}

/// Build the persisted state of an untitled tab holding unsaved text.
///
/// ### Arguments
/// - `content`: The persisted buffer text
/// - `line_ending`: The persisted line-ending style, `None` for a legacy row
///
/// ### Returns
/// - `TabState`: The persisted tab
fn untitled_recovery(content: &str, line_ending: Option<LineEnding>) -> TabState {
    TabState {
        tab_id: 6,
        title: UNTITLED.to_string(),
        file_path: None,
        content: Some(TabContent::from(content)),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending,
        language_override: None,
        soft_wrap_override: None,
    }
}

#[gpui_kit::test]
fn restored_recovery_keeps_its_persisted_line_ending(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let restored = untitled_recovery("a\nb", Some(LineEnding::Crlf));

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_recovery_content(&snapshot.tabs[0], "a\nb");
    assert_eq!(snapshot.tabs[0].line_ending, Some(LineEnding::Crlf));
}

#[gpui_kit::test]
fn restored_recovery_applies_its_language_override(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let mut restored = untitled_recovery("a;b;c\n1;2;3\n4;5;6\n", Some(LineEnding::Lf));
    restored.language_override = Some(SupportedLanguage::Csv);

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_eq!(
        snapshot.tabs[0].language_override,
        Some(SupportedLanguage::Csv)
    );
    visual_cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs[0].read(cx);
        let editor = tab.as_editor().expect("editor tab");
        assert_eq!(editor.language, SupportedLanguage::Csv);
        assert_eq!(editor.csv_delimiter, b';');
    });
}

#[gpui_kit::test]
fn restored_tabs_keep_their_soft_wrap_choice(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    for choice in [None, Some(false), Some(true)] {
        let mut restored = untitled_recovery("body", Some(LineEnding::Lf));
        restored.soft_wrap_override = choice;

        let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

        let restored = snapshot.tabs.last().expect("a restored tab");
        assert_eq!(restored.soft_wrap_override, choice);
    }
}

#[gpui_kit::test]
fn restored_legacy_recovery_is_normalized_to_its_line_ending(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let restored = untitled_recovery("a\r\nb", None);

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_recovery_content(&snapshot.tabs[0], "a\nb");
    assert_eq!(snapshot.tabs[0].line_ending, Some(LineEnding::Crlf));
}

#[gpui_kit::test]
fn restored_remote_tab_keeps_encoding_and_lossy_flag(cx: &mut TestAppContext) {
    let restored = TabState {
        tab_id: 6,
        title: "remote.txt".to_string(),
        file_path: None,
        content: Some(TabContent::from("recovered remote edits")),
        last_saved: None,
        remote: Some(SerializedRemoteSpec {
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            path: "/srv/remote.txt".to_string(),
        }),
        log_view: false,
        color_tag: None,
        share: None,
        encoding: Some("Shift_JIS".to_string()),
        lossy_decode: true,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_eq!(snapshot.tabs[0].encoding.as_deref(), Some("Shift_JIS"));
    assert!(snapshot.tabs[0].lossy_decode);
}

#[gpui_kit::test]
fn only_a_restored_remote_tab_without_edits_awaits_its_content(cx: &mut TestAppContext) {
    let remote_tab = |tab_id, content: Option<&str>| TabState {
        tab_id,
        title: "remote.txt".to_string(),
        file_path: None,
        content: content.map(TabContent::from),
        last_saved: None,
        remote: Some(SerializedRemoteSpec {
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            path: "/srv/remote.txt".to_string(),
        }),
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let mut state = startup_snapshot(remote_tab(7, None));
    state.windows[0].tabs.push(remote_tab(8, Some("recovered")));

    restore_and_snapshot(&fulgur, &mut visual_cx, state);

    visual_cx.update(|_window, cx| {
        let tabs = &fulgur.read(cx).tabs;
        let (placeholder, recovered) = (&tabs[0], &tabs[1]);
        let placeholder = placeholder.read(cx).as_editor().expect("editor tab");
        let recovered = recovered.read(cx).as_editor().expect("editor tab");
        assert!(placeholder.awaiting_content);
        assert!(!placeholder.content.read(cx).is_editable());
        assert!(!recovered.awaiting_content);
        assert!(recovered.content.read(cx).is_editable());
        assert_eq!(
            recovered.remote_baseline.get(),
            None,
            "the first save of recovered edits must ask before replacing the server's version"
        );
    });
}

#[gpui_kit::test]
fn restored_remote_recovery_survives_repeated_snapshots(cx: &mut TestAppContext) {
    let restored = TabState {
        tab_id: 8,
        title: "remote.txt".to_string(),
        file_path: None,
        content: Some(TabContent::from("recovered remote edits")),
        last_saved: None,
        remote: Some(SerializedRemoteSpec {
            host: "example.com".to_string(),
            port: 22,
            user: "alice".to_string(),
            path: "/srv/remote.txt".to_string(),
        }),
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let first = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));
    assert_recovery_content(&first.tabs[0], "recovered remote edits");

    let second = restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        WindowsState {
            windows: vec![first],
        },
    );
    assert_recovery_content(&second.tabs[0], "recovered remote edits");
}

#[gpui_kit::test]
fn restored_shared_tab_keeps_its_origin(cx: &mut TestAppContext) {
    let origin = sample_share_origin();
    let restored = TabState {
        tab_id: 9,
        title: "received.md".to_string(),
        file_path: None,
        content: Some(TabContent::from("# received")),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: Some(origin.clone()),
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let snapshot = restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_recovery_content(&snapshot.tabs[0], "# received");
    assert_eq!(snapshot.tabs[0].share.as_ref(), Some(&origin));
}

#[gpui_kit::test]
fn restored_untitled_tab_installs_color_provider(cx: &mut TestAppContext) {
    let restored = TabState {
        tab_id: 11,
        title: UNTITLED.to_string(),
        file_path: None,
        content: Some(TabContent::from("#B2C299")),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    };
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    let (highlight_colors_setting, has_color_provider) =
        fulgur.read_with(&visual_cx, |this, cx| {
            let editor_tab = this
                .tabs
                .first()
                .and_then(|tab| tab.read(cx).as_editor())
                .expect("expected a restored editor tab");
            (
                this.settings.editor_settings.highlight_colors,
                editor_tab
                    .content
                    .read(cx)
                    .lsp()
                    .document_color_provider
                    .is_some(),
            )
        });
    assert!(highlight_colors_setting);
    assert!(
        has_color_provider,
        "a restored unsaved buffer must get the same color provider as a new tab"
    );
}

/// Build the persisted state of a clean local tab, which stores no buffer.
///
/// ### Arguments
/// - `tab_id`: The persisted tab id
/// - `path`: The local file the tab holds
///
/// ### Returns
/// - `TabState`: A clean tab restored by reading `path`
fn clean_local_tab(tab_id: u64, path: &Path) -> TabState {
    TabState {
        tab_id,
        title: path
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned()),
        file_path: Some(path.to_path_buf()),
        content: None,
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    }
}

#[gpui_kit::test]
fn clean_local_tab_restores_as_a_placeholder_until_its_read_lands(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("notes.txt");
    fs::write(&path, "restored from disk\n").expect("write file");
    let disk_modified = fs::metadata(&path)
        .and_then(|metadata| metadata.modified())
        .expect("read mtime");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );

    visual_cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs[0].read(cx);
        let editor = tab.as_editor().expect("editor tab");
        assert!(
            editor.awaiting_content,
            "the window must not wait for the file before its first frame"
        );
        assert!(!editor.content.read(cx).is_editable());
        assert_eq!(editor.content.read(cx).text().len(), 0);
    });

    visual_cx.run_until_parked();

    visual_cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs[0].read(cx);
        let editor = tab.as_editor().expect("editor tab");
        assert!(!editor.awaiting_content);
        assert!(!editor.modified);
        assert!(editor.content.read(cx).is_editable());
        assert_eq!(
            editor.content.read(cx).text().to_string(),
            "restored from disk\n"
        );
        assert_eq!(editor.file_last_modified, Some(disk_modified));
    });
}

#[gpui_kit::test]
fn restored_csv_placeholder_detects_its_delimiter_once_loaded(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("table.csv");
    fs::write(&path, "a;b;c\n1;2;3\n4;5;6\n").expect("write csv");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_settle(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );

    visual_cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs[0].read(cx);
        let editor = tab.as_editor().expect("editor tab");
        assert_eq!(editor.csv_delimiter, b';');
    });
}

#[gpui_kit::test]
fn save_of_a_restored_local_placeholder_is_refused(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("keep.txt");
    fs::write(&path, "original").expect("write file");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.save_file(window, cx));
    });
    visual_cx.run_until_parked();

    assert_eq!(
        fs::read_to_string(&path).expect("read file"),
        "original",
        "saving the empty placeholder would have truncated the file"
    );
    assert_eq!(notification_count(&mut visual_cx), 1);
}

#[gpui_kit::test]
fn restore_closes_clean_tab_whose_file_now_looks_binary(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("became_binary.txt");
    fs::write(&path, [0x7F, b'E', b'L', b'F', 0x00, 0x01]).expect("write binary file");
    let text_path = temp_dir.path().join("text.txt");
    fs::write(&text_path, "text").expect("write text file");
    let mut state = startup_snapshot(clean_local_tab(7, &path));
    state.windows[0].tabs.push(clean_local_tab(8, &text_path));
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let restored = restore_and_settle(&fulgur, &mut visual_cx, state);

    let restored_paths: Vec<_> = restored
        .tabs
        .iter()
        .filter_map(|tab| tab.file_path.clone())
        .collect();
    assert_eq!(
        restored_paths,
        vec![text_path],
        "a clean tab whose file now looks binary must be closed, as opening it would be refused"
    );
    assert_eq!(notification_count(&mut visual_cx), 1);
}

/// On Unix a directory opens as a file but fails on read, which reproduces a
/// read error after a successful open.
#[cfg(unix)]
#[gpui_kit::test]
fn restore_replaces_the_only_tab_whose_file_fails_to_read(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("unreadable.txt");
    fs::create_dir(&path).expect("create directory standing in for the file");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let restored = restore_and_settle(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );

    assert!(
        restored
            .tabs
            .iter()
            .all(|tab| tab.file_path.as_deref() != Some(path.as_path())),
        "a clean tab whose file fails to read must be closed, as no buffer was persisted"
    );
    let live_tab_count = fulgur.read_with(&visual_cx, |this, _| this.tabs.len());
    assert_eq!(
        live_tab_count, 1,
        "a window left without tabs gets an untitled one"
    );
    assert_eq!(notification_count(&mut visual_cx), 1);
}

#[gpui_kit::test]
fn restore_closes_clean_tab_whose_file_is_missing_once_its_read_lands(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("deleted.txt");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let before_read = restore_and_snapshot(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );
    assert_eq!(
        before_read.tabs[0].file_path.as_deref(),
        Some(path.as_path()),
        "the restore must not look at the file, so its tab is still there"
    );
    assert!(
        before_read.tabs[0].content.is_none(),
        "quitting before the read lands must not persist the empty placeholder as edits"
    );

    visual_cx.run_until_parked();

    fulgur.read_with(&visual_cx, |this, cx| {
        assert!(this.find_tab_by_path(&path, cx).is_none());
        assert_eq!(this.tabs.len(), 1, "the window gets an untitled tab");
    });
    assert_eq!(notification_count(&mut visual_cx), 1);
}

#[gpui_kit::test]
fn closing_an_inactive_tab_with_a_missing_file_leaves_the_focus_alone(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("deleted.txt");
    let mut state = startup_snapshot(untitled_recovery("active", None));
    state.windows[0].tabs.push(clean_local_tab(7, &path));
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    restore_and_snapshot(&fulgur, &mut visual_cx, state);
    let user_focus = visual_cx.update(|window, cx| {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        focus_handle
    });

    visual_cx.run_until_parked();

    fulgur.read_with(&visual_cx, |this, cx| {
        assert!(this.find_tab_by_path(&path, cx).is_none());
    });
    assert!(
        visual_cx.update(|window, _| user_focus.is_focused(window)),
        "a read failing late must not take the keyboard from an open dialog"
    );
}

#[gpui_kit::test]
fn restored_files_are_watched_only_once_reached_in_the_background(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let clean_path = temp_dir.path().join("clean.txt");
    fs::write(&clean_path, "clean").expect("write clean file");
    let dirty_path = temp_dir.path().join("dirty.txt");
    let dirty_version = write_with_mtime(&dirty_path, "on disk", 1_000_000_000);
    let mut state = startup_snapshot(clean_local_tab(7, &clean_path));
    state.windows[0].tabs.push(TabState {
        content: Some(TabContent::from("edits")),
        last_saved: format_modified_time(dirty_version),
        ..clean_local_tab(8, &dirty_path)
    });
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    restore_and_snapshot(&fulgur, &mut visual_cx, state);
    let watched = |visual_cx: &VisualTestContext| {
        fulgur.read_with(visual_cx, |this, _| {
            let watcher = this.file_watch_state.file_watcher.as_ref();
            [&clean_path, &dirty_path]
                .map(|path| watcher.is_some_and(|watcher| watcher.is_watching(path)))
        })
    };

    visual_cx.update(|_, cx| fulgur.update(cx, Fulgur::start_file_watcher));
    assert_eq!(
        watched(&visual_cx),
        [false, false],
        "watching a file reads its metadata, which must not hold back the window"
    );

    visual_cx.run_until_parked();
    assert_eq!(watched(&visual_cx), [true, true]);
}

const LOG_ON_DISK: &str = "line1\n";
const LOG_WITH_EDITS: &str = "line1\nunsaved edit\n";

/// Build the persisted state of a log tab holding unsaved edits, based on the
/// version of the file currently on disk.
///
/// ### Arguments
/// - `tab_id`: The persisted tab id
/// - `path`: The log file to write and to point the tab at
///
/// ### Returns
/// - `TabState`: A tab restored with `LOG_WITH_EDITS` over a file holding `LOG_ON_DISK`
fn dirty_log_tab(tab_id: u64, path: &Path) -> TabState {
    let disk_version = write_with_mtime(path, LOG_ON_DISK, 1_000_000_000);
    TabState {
        content: Some(TabContent::from(LOG_WITH_EDITS)),
        last_saved: format_modified_time(disk_version),
        ..clean_local_tab(tab_id, path)
    }
}

/// Leave a log poll task the time to read its file, then assert that a restored
/// log tab is still an editable, modified editor tab holding its edits.
///
/// ### Arguments
/// - `fulgur`: The application entity holding the tab
/// - `visual_cx`: The visual test context containing the application window
/// - `tab_id`: The restored log tab
fn assert_log_edits_survive(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    tab_id: TabId,
) {
    visual_cx.run_until_parked();
    visual_cx
        .background_executor
        .advance_clock(Duration::from_secs(1));
    visual_cx.run_until_parked();
    let next_snapshot = fulgur.read_with(visual_cx, |this, cx| {
        let editor = this.editor_tab(tab_id, cx).expect("editor tab");
        assert!(!editor.log_view, "unsaved edits must stay in the editor");
        assert!(editor.modified);
        assert!(editor.content.read(cx).is_editable());
        assert_eq!(editor.content.read(cx).text().to_string(), LOG_WITH_EDITS);
        this.build_window_state_without_bounds(cx, SnapshotKind::Blocking)
    });
    let persisted = next_snapshot
        .tabs
        .iter()
        .find(|tab| tab.tab_id == tab_id.0)
        .expect("the log tab must be persisted again");
    assert_recovery_content(persisted, LOG_WITH_EDITS);
}

#[gpui_kit::test]
fn restored_active_log_tab_keeps_its_unsaved_edits(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let restored = dirty_log_tab(7, &temp_dir.path().join("edited.log"));
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_log_edits_survive(&fulgur, &mut visual_cx, TabId(7));
}

#[gpui_kit::test]
fn restored_inactive_log_tab_keeps_its_unsaved_edits_once_activated(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let active_path = temp_dir.path().join("active.txt");
    fs::write(&active_path, "active").expect("write active file");
    let mut state = startup_snapshot(clean_local_tab(7, &active_path));
    // A session saved by an older release carries the flag with the edits.
    state.windows[0].tabs.push(TabState {
        log_view: true,
        ..dirty_log_tab(8, &temp_dir.path().join("edited.log"))
    });
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    restore_and_snapshot(&fulgur, &mut visual_cx, state);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.activate_tab(TabId(8), window, cx));
    });

    assert_log_edits_survive(&fulgur, &mut visual_cx, TabId(8));
}

#[gpui_kit::test]
fn restored_log_tab_of_a_deleted_file_stays_modified(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("deleted.log");
    let restored = TabState {
        log_view: true,
        ..dirty_log_tab(7, &path)
    };
    fs::remove_file(&path).expect("delete log file");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_snapshot(&fulgur, &mut visual_cx, startup_snapshot(restored));

    assert_log_edits_survive(&fulgur, &mut visual_cx, TabId(7));
}

#[gpui_kit::test]
fn restored_clean_log_tab_opens_in_log_view(cx: &mut TestAppContext) {
    let temp_dir = TempDir::new().expect("create temp dir");
    let path = temp_dir.path().join("clean.log");
    fs::write(&path, LOG_ON_DISK).expect("write log file");
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    restore_and_settle(
        &fulgur,
        &mut visual_cx,
        startup_snapshot(clean_local_tab(7, &path)),
    );

    fulgur.read_with(&visual_cx, |this, cx| {
        let editor = this.editor_tab(TabId(7), cx).expect("editor tab");
        assert!(editor.log_view);
        assert!(this.log_tail_state.contains_key(&TabId(7)));
        assert_eq!(editor.content.read(cx).text().to_string(), LOG_ON_DISK);
    });
}
