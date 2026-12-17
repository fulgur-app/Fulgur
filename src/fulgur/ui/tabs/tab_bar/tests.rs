use super::state::TabTooltipContent;
use super::{SetTabColor, TabBar, TabBarEvent};
use crate::fulgur::Fulgur;
use crate::fulgur::shared_state::SharedAppState;
use crate::fulgur::state::{StateDb, StateWriter};
use crate::fulgur::sync::share::ShareOrigin;
use crate::fulgur::sync::ssh::url::RemoteSpec;
use crate::fulgur::ui::components_utils::format_local_datetime;
use crate::fulgur::ui::tabs::color_tag::ColorTag;
use crate::fulgur::ui::tabs::editor_tab::TabLocation;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::window_manager::WindowManager;
use gpui_kit::{BorrowAppContext, Entity, TestAppContext, VisualTestContext, WindowId};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use time::macros::datetime;

use crate::test_support::{setup_fulgur, setup_fulgur_with_root};

// ========== get_tab_display_title tests ==========

#[gpui_kit::test]
fn test_get_tab_display_title_returns_filename_for_unique_path(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(e) = tab.as_editor_mut() {
                        e.location = TabLocation::Local(PathBuf::from("/projects/foo/main.rs"));
                    }
                });
            let filename_counts = TabBar::build_tab_filename_counts(&this.tabs, cx);
            let tab = this
                .tabs
                .first()
                .expect("expected at least one tab")
                .read(cx);
            let (filename, folder) = TabBar::get_tab_display_title(tab, &filename_counts, cx);
            assert_eq!(filename, "main.rs");
            assert!(
                folder.is_none(),
                "unique filename should have no parent folder suffix"
            );
        });
    });
}

#[gpui_kit::test]
fn test_get_tab_display_title_shows_parent_folder_for_duplicate_filenames(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(e) = tab.as_editor_mut() {
                        e.location = TabLocation::Local(PathBuf::from("/projects/a/main.rs"));
                    }
                });
            this.new_tab(window, cx);
            this.tabs[1].clone().update(cx, |tab, _cx| {
                if let Some(e) = tab.as_editor_mut() {
                    e.location = TabLocation::Local(PathBuf::from("/projects/b/main.rs"));
                }
            });
            let filename_counts = TabBar::build_tab_filename_counts(&this.tabs, cx);
            let tab0 = this
                .tabs
                .first()
                .expect("expected at least one tab")
                .read(cx);
            let (filename0, folder0) = TabBar::get_tab_display_title(tab0, &filename_counts, cx);
            assert_eq!(filename0, "main.rs");
            assert_eq!(
                folder0.as_deref(),
                Some("../a"),
                "first tab should show its parent folder when filename is shared"
            );
            let tab1 = this.tabs.get(1).expect("expected second tab").read(cx);
            let (filename1, folder1) = TabBar::get_tab_display_title(tab1, &filename_counts, cx);
            assert_eq!(filename1, "main.rs");
            assert_eq!(
                folder1.as_deref(),
                Some("../b"),
                "second tab should show its own parent folder"
            );
        });
    });
}

#[gpui_kit::test]
fn test_get_tab_display_title_returns_tab_title_for_untitled_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            // The default tab has no file_path; its display title should be the tab's own title
            let filename_counts = TabBar::build_tab_filename_counts(&this.tabs, cx);
            let tab = this
                .tabs
                .first()
                .expect("expected at least one tab")
                .read(cx);
            let tab_title = tab.title(cx).to_string();
            let (display_title, folder) = TabBar::get_tab_display_title(tab, &filename_counts, cx);
            assert_eq!(display_title, tab_title);
            assert!(folder.is_none());
        });
    });
}

#[gpui_kit::test]
fn test_remote_tab_indicator_label_returns_ssh_for_remote_editor_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(e) = tab.as_editor_mut() {
                        e.location = TabLocation::Remote(RemoteSpec {
                            host: "example.com".to_string(),
                            port: 22,
                            user: Some("alice".to_string()),
                            path: "/tmp/test.txt".to_string(),
                            password_in_url: None,
                        });
                    }
                });
            let tab = this
                .tabs
                .first()
                .expect("default tab should exist")
                .read(cx);
            assert_eq!(
                TabBar::remote_tab_indicator_label(tab).as_deref(),
                Some("R")
            );
        });
    });
}

#[gpui_kit::test]
fn test_remote_tab_indicator_label_is_none_for_local_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.tabs
                .first()
                .expect("expected at least one tab")
                .clone()
                .update(cx, |tab, _cx| {
                    if let Some(e) = tab.as_editor_mut() {
                        e.location = TabLocation::Local(PathBuf::from("/tmp/local.txt"));
                    }
                });
            let tab = this
                .tabs
                .first()
                .expect("default tab should exist")
                .read(cx);
            assert_eq!(TabBar::remote_tab_indicator_label(tab), None);
        });
    });
}

// ========== tooltip tests ==========

/// Relocate the first tab, then build its tooltip content.
fn tooltip_for_location(
    fulgur: &Entity<Fulgur>,
    cx: &mut VisualTestContext,
    location: TabLocation,
) -> Option<TabTooltipContent> {
    cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            let tab = this
                .tabs
                .first()
                .expect("expected at least one tab")
                .clone();
            tab.update(cx, |tab, _cx| {
                let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                editor_tab.title =
                    crate::fulgur::ui::tabs::editor_tab::TabTitle::named("received.md");
                editor_tab.location = location;
            });
            TabBar::tab_tooltip_content(tab.read(cx))
        })
    })
}

#[gpui_kit::test]
fn test_tab_tooltip_describes_a_received_share(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let shared_at = datetime!(2026-09-22 12:30:00 UTC);
    let origin = ShareOrigin {
        source_device_name: Some("Work laptop".to_string()),
        shared_at: Some(shared_at),
        size_bytes: 2048,
    };

    let content = tooltip_for_location(&fulgur, &mut visual_cx, TabLocation::Shared(origin));

    let shared_on = format_local_datetime(shared_at).expect("format share date");
    assert_eq!(
        content,
        Some(TabTooltipContent {
            header: "received.md".to_string(),
            details: vec![
                "Size: 2.0 KB".to_string(),
                "Shared by: Work laptop".to_string(),
                format!("Shared on: {shared_on}"),
            ],
        })
    );
}

#[gpui_kit::test]
fn test_tab_tooltip_for_a_share_without_metadata_names_an_unknown_device(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let origin = ShareOrigin {
        source_device_name: None,
        shared_at: None,
        size_bytes: 5,
    };

    let content = tooltip_for_location(&fulgur, &mut visual_cx, TabLocation::Shared(origin))
        .expect("a received share must have a tooltip");

    assert_eq!(
        content.details,
        vec![
            "Size: 5 B".to_string(),
            "Shared by: Unknown device".to_string()
        ]
    );
}

#[gpui_kit::test]
fn test_tab_tooltip_shows_the_path_once_a_share_is_saved(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let content = tooltip_for_location(
        &fulgur,
        &mut visual_cx,
        TabLocation::Local(PathBuf::from("/tmp/received.md")),
    )
    .expect("a local file tab must have a tooltip");

    assert_eq!(content.header, "/tmp/received.md");
    assert!(
        content
            .details
            .iter()
            .all(|detail| !detail.starts_with("Shared")),
        "a saved file must show the regular file details, got {:?}",
        content.details
    );
}

#[gpui_kit::test]
fn test_tab_tooltip_is_none_for_an_untitled_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    assert_eq!(
        tooltip_for_location(&fulgur, &mut visual_cx, TabLocation::Untitled),
        None
    );
}

#[gpui_kit::test]
fn test_has_tab_tooltip_agrees_with_tooltip_content_for_every_location(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let locations = [
        TabLocation::Untitled,
        TabLocation::Local(PathBuf::from("/tmp/local.txt")),
        TabLocation::Remote(RemoteSpec {
            host: "example.com".to_string(),
            port: 22,
            user: Some("alice".to_string()),
            path: "/tmp/test.txt".to_string(),
            password_in_url: None,
        }),
        TabLocation::Shared(ShareOrigin {
            source_device_name: None,
            shared_at: None,
            size_bytes: 1,
        }),
    ];

    for location in locations {
        let label = format!("{location:?}");
        let content = tooltip_for_location(&fulgur, &mut visual_cx, location);
        let has_tooltip = visual_cx.update(|_window, cx| {
            let tab = fulgur
                .read(cx)
                .tabs
                .first()
                .expect("expected a tab")
                .clone();
            TabBar::has_tab_tooltip(tab.read(cx))
        });
        assert_eq!(
            has_tooltip,
            content.is_some(),
            "the per-frame tooltip check disagrees with the tooltip builder for {label}"
        );
    }
}

#[gpui_kit::test]
fn test_resolve_tab_tooltip_content_looks_the_tab_up_by_id(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let expected = tooltip_for_location(
        &fulgur,
        &mut visual_cx,
        TabLocation::Local(PathBuf::from("/tmp/hovered.md")),
    );
    assert!(expected.is_some(), "a local file tab must have a tooltip");

    visual_cx.update(|_window, cx| {
        let owner = fulgur.downgrade();
        let tab_id = fulgur.read(cx).tabs[0].read(cx).id();
        assert_eq!(
            TabBar::resolve_tab_tooltip_content(&owner, tab_id, cx),
            expected
        );
        assert_eq!(
            TabBar::resolve_tab_tooltip_content(&owner, TabId(u64::MAX), cx),
            None,
            "an unknown tab id must not resolve to a tooltip"
        );
    });
}

// ========== send to window tests ==========

#[gpui_kit::test]
fn test_other_windows_lists_every_window_but_the_current_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    let current = WindowId::from(9_001);
    let other = WindowId::from(9_002);

    visual_cx.update(|_window, cx| {
        cx.update_global::<WindowManager, _>(|manager, _| {
            manager.register(current, fulgur.downgrade());
            manager.register(other, fulgur.downgrade());
        });
        let manager = cx.global::<WindowManager>();
        let current_name = manager
            .get_window_name(current)
            .expect("current window name")
            .to_string();
        let other_name = manager
            .get_window_name(other)
            .expect("other window name")
            .to_string();

        let names: Vec<String> = TabBar::other_windows(current, cx)
            .into_iter()
            .map(|(name, _)| name)
            .collect();

        assert!(names.contains(&other_name), "got {names:?}");
        assert!(!names.contains(&current_name), "got {names:?}");
    });
}

// ========== event routing tests ==========

#[gpui_kit::test]
fn test_tab_bar_events_are_routed_to_the_window(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let (tab_bar, initial_tab_count) = visual_cx.update(|_window, cx| {
        let this = fulgur.read(cx);
        (this.tab_bar.clone(), this.tabs.len())
    });
    visual_cx.update(|_window, cx| {
        tab_bar.update(cx, |_, cx| cx.emit(TabBarEvent::NewTab));
    });
    visual_cx.run_until_parked();

    let after = visual_cx.update(|_window, cx| fulgur.read(cx).tabs.len());
    assert_eq!(after, initial_tab_count + 1);
}

#[gpui_kit::test]
fn test_tab_bar_activate_event_switches_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    let (tab_bar, first_tab_id) = visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            let first_tab_id = this
                .tabs
                .first()
                .expect("expected at least one tab")
                .read(cx)
                .id();
            (this.tab_bar.clone(), first_tab_id)
        })
    });
    visual_cx.update(|_window, cx| {
        tab_bar.update(cx, |_, cx| cx.emit(TabBarEvent::Activate(first_tab_id)));
    });
    visual_cx.run_until_parked();

    let active = visual_cx.update(|_window, cx| fulgur.read(cx).active_tab_id);
    assert_eq!(active, Some(first_tab_id));
}

// ========== on_next_tab tests ==========

#[gpui_kit::test]
fn test_on_next_tab_advances_active_index_by_one(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            // Three tabs: move to index 0, then advance
            this.set_active_tab(0, window, cx);
            this.on_next_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), Some(1));
        });
    });
}

#[gpui_kit::test]
fn test_on_next_tab_wraps_around_from_last_to_first(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            let last = this.tabs.len() - 1;
            this.set_active_tab(last, window, cx);
            this.on_next_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), Some(0));
        });
    });
}

#[gpui_kit::test]
fn test_on_next_tab_is_noop_when_no_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);

    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.active_tab_id = None;
            this.on_next_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), None);
        });
    });
}

// ========== on_previous_tab tests ==========

#[gpui_kit::test]
fn test_on_previous_tab_moves_to_previous_index(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            let last = this.tabs.len() - 1;
            this.set_active_tab(last, window, cx);
            this.on_previous_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), Some(last - 1));
        });
    });
}

#[gpui_kit::test]
fn test_on_previous_tab_wraps_around_from_first_to_last(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.new_tab(window, cx);
            this.new_tab(window, cx);
            this.set_active_tab(0, window, cx);
            this.on_previous_tab(window, cx);
            let last = this.tabs.len() - 1;
            assert_eq!(this.active_tab_index(cx), Some(last));
        });
    });
}

#[gpui_kit::test]
fn test_on_previous_tab_is_noop_when_no_active_tab(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.active_tab_id = None;
            this.on_previous_tab(window, cx);
            assert_eq!(this.active_tab_index(cx), None);
        });
    });
}

// ========== on_set_tab_color tests ==========

/// Point the shared state writer at a fresh writer over the database file at `path`.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
/// - `path`: Path of the database file the new writer persists to
fn install_file_backed_writer(visual_cx: &mut VisualTestContext, path: &Path) {
    let db = StateDb::open(path).expect("open file-backed state database");
    visual_cx.update(|_window, cx| {
        cx.update_global::<SharedAppState, _>(|shared, _| {
            shared.state_writer =
                Arc::new(StateWriter::new(Some(db), shared.notification_tx.clone()));
        });
    });
}

/// Read back the color tag key persisted for a tab.
///
/// ### Arguments
/// - `path`: Path of the state database file
/// - `tab_id`: Id of the persisted tab to look up
///
/// ### Returns
/// - `Some(String)`: The persisted color tag key
/// - `None`: The tab was persisted without a color tag
fn persisted_color_tag(path: &Path, tab_id: TabId) -> Option<String> {
    StateDb::open(path)
        .expect("reopen the state database")
        .load()
        .expect("load the persisted session")
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .find(|tab| tab.tab_id == tab_id.0)
        .expect("the tab must be persisted")
        .color_tag
        .clone()
}

/// Read the color tag currently assigned to the first editor tab.
///
/// ### Arguments
/// - `fulgur`: The window entity
/// - `visual_cx`: The visual test context of the window
///
/// ### Returns
/// - `Some(ColorTag)`: The assigned color tag
/// - `None`: The tab has no color tag
fn first_tab_color(fulgur: &Entity<Fulgur>, visual_cx: &mut VisualTestContext) -> Option<ColorTag> {
    visual_cx.update(|_window, cx| {
        fulgur.read(cx).tabs[0]
            .read(cx)
            .as_editor()
            .expect("expected an editor tab")
            .color_tag
    })
}

#[gpui_kit::test]
fn test_set_tab_color_action_sets_clears_and_persists_the_tag(cx: &mut TestAppContext) {
    let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
    let dir = tempfile::tempdir().expect("create temp directory");
    let state_path = dir.path().join("state.db");
    install_file_backed_writer(&mut visual_cx, &state_path);
    let tab_id = visual_cx.update(|window, cx| {
        let window_id = window.window_handle().window_id();
        cx.update_global::<WindowManager, _>(|manager, _| {
            manager.register(window_id, fulgur.downgrade());
        });
        // An empty untitled tab is never persisted, a clean file tab is
        let tab = fulgur.read(cx).tabs[0].clone();
        tab.update(cx, |tab, _cx| {
            if let Some(editor_tab) = tab.as_editor_mut() {
                editor_tab.location = TabLocation::Local(dir.path().join("colored.rs"));
            }
        });
        tab.read(cx).id()
    });
    // The action is handled inside the window content, so the dispatch path must start there
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| this.focus_active_tab(window, cx));
        window.draw(cx).clear(cx);
    });

    visual_cx.dispatch_action(SetTabColor(tab_id, Some(ColorTag::BlueLight)));
    visual_cx.run_until_parked();
    assert_eq!(
        first_tab_color(&fulgur, &mut visual_cx),
        Some(ColorTag::BlueLight)
    );
    install_file_backed_writer(&mut visual_cx, &state_path);
    assert_eq!(
        persisted_color_tag(&state_path, tab_id).as_deref(),
        Some(ColorTag::BlueLight.key()),
        "setting a color tag must persist it"
    );

    visual_cx.dispatch_action(SetTabColor(tab_id, None));
    visual_cx.run_until_parked();
    assert_eq!(first_tab_color(&fulgur, &mut visual_cx), None);
    install_file_backed_writer(&mut visual_cx, &state_path);
    assert_eq!(
        persisted_color_tag(&state_path, tab_id),
        None,
        "clearing a color tag must persist the removal"
    );
}
