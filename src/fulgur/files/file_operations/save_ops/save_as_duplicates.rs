//! Keep a local path backed by one tab when "Save As" targets a file that is
//! already open, in this window or another one.

use crate::fulgur::{
    Fulgur,
    tab::{Tab, TabId},
    window_manager::WindowManager,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, Entity, SharedString, Window, WindowId};
use std::path::{Path, PathBuf};

/// Resolve a "Save As" destination to the canonical form tab paths are stored in,
/// including when the file does not exist yet.
///
/// ### Arguments
/// - `path`: The destination chosen by the user
///
/// ### Returns
/// - `PathBuf`: The canonical path, the file name joined onto the canonical parent
///   directory when the file does not exist, or `path` unchanged when neither resolves
pub(super) fn canonical_destination(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(file_name)) if !parent.as_os_str().is_empty() => {
            std::fs::canonicalize(parent)
                .map_or_else(|_| path.to_path_buf(), |dir| dir.join(file_name))
        }
        _ => path.to_path_buf(),
    }
}

impl Fulgur {
    /// Whether a tab backing `path` holds edits a "Save As" over that path would destroy.
    ///
    /// ### Arguments
    /// - `tab`: The tab to inspect
    /// - `path`: The canonical destination path
    ///
    /// ### Returns
    /// - `true`: The tab backs `path` and has unsaved changes or a save in flight
    /// - `false`: The tab does not back `path`, or is clean
    fn is_unsaved_tab_backing(&self, tab: &Tab, path: &Path) -> bool {
        tab.has_file_path(path)
            && (tab
                .as_editor()
                .is_some_and(|editor_tab| editor_tab.modified)
                || self.inflight_saves.contains_key(&tab.id()))
    }

    /// The other open windows, each with its `Fulgur` entity.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<(WindowId, Entity<Fulgur>)>`: Every live window other than this one
    fn other_windows(&self, cx: &App) -> Vec<(WindowId, Entity<Self>)> {
        let manager = cx.global::<WindowManager>();
        manager
            .get_all_window_ids()
            .into_iter()
            .filter(|window_id| *window_id != self.window_id)
            .filter_map(|window_id| Some((window_id, manager.get_window(window_id)?.upgrade()?)))
            .collect()
    }

    /// Whether a "Save As" to `path` would overwrite a tab with unsaved changes,
    /// in this window or another one.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab being saved, which may already back `path`
    /// - `path`: The canonical destination path
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: Another tab backing `path` has unsaved changes or a save in flight
    /// - `false`: Every other tab backing `path`, if any, is clean
    pub(super) fn save_as_would_overwrite_unsaved_tab(
        &self,
        tab_id: TabId,
        path: &Path,
        cx: &App,
    ) -> bool {
        let unsaved_here = self
            .tabs
            .iter()
            .map(|tab| tab.read(cx))
            .any(|tab| tab.id() != tab_id && self.is_unsaved_tab_backing(tab, path));
        unsaved_here
            || self.other_windows(cx).into_iter().any(|(_, fulgur)| {
                let other = fulgur.read(cx);
                other
                    .tabs
                    .iter()
                    .any(|tab| other.is_unsaved_tab_backing(tab.read(cx), path))
            })
    }

    /// Refuse a "Save As" whose destination is open with unsaved changes, before
    /// anything is written, and cancel the close that was waiting on it.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab whose "Save As" is refused
    /// - `path`: The canonical destination path
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn refuse_save_as_over_unsaved_tab(
        &mut self,
        tab_id: TabId,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::warn!(
            "Refusing Save As to {}: another tab has unsaved changes for it",
            path.display()
        );
        self.cancel_close_after_failed_local_save(tab_id);
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file");
        let message = format!(
            "Cannot save as '{file_name}': it is open with unsaved changes in another tab. \
             Save or close that tab first."
        );
        window.push_notification((NotificationType::Error, SharedString::from(message)), cx);
    }

    /// Close every tab other than `keep` that still backs `path`, in every window,
    /// after a "Save As" replaced that file. Their content is stale, and a path
    /// backed by two tabs splits the file watcher between them.
    ///
    /// ### Arguments
    /// - `path`: The canonical path just written
    /// - `keep`: The tab the file was saved from
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(super) fn close_tabs_superseded_by_save_as(
        &mut self,
        path: &Path,
        keep: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_clean_tabs_backing(path, Some(keep), window, cx);
        for (window_id, fulgur) in self.other_windows(cx) {
            if fulgur.read(cx).find_tab_by_path(path, cx).is_none() {
                continue;
            }
            let path = path.to_path_buf();
            cx.defer(move |cx| {
                let Some(handle) = cx
                    .windows()
                    .into_iter()
                    .find(|handle| handle.window_id() == window_id)
                else {
                    return;
                };
                handle
                    .update(cx, |_, target_window, cx| {
                        fulgur.update(cx, |this, cx| {
                            this.close_clean_tabs_backing(&path, None, target_window, cx);
                        });
                    })
                    .ok();
            });
        }
    }

    /// Close the clean tabs of this window that back `path`, except `keep`.
    ///
    /// ### Arguments
    /// - `path`: The canonical path just written
    /// - `keep`: The tab to leave open, if it lives in this window
    /// - `window`: The window context
    /// - `cx`: The application context
    fn close_clean_tabs_backing(
        &mut self,
        path: &Path,
        keep: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (unsaved, stale): (Vec<&Tab>, Vec<&Tab>) = self
            .tabs
            .iter()
            .map(|tab| tab.read(cx))
            .filter(|tab| Some(tab.id()) != keep && tab.has_file_path(path))
            .partition(|tab| self.is_unsaved_tab_backing(tab, path));
        for tab in unsaved {
            log::warn!(
                "Tab {} still backs {} with unsaved changes after Save As",
                tab.id(),
                path.display()
            );
        }
        let stale: Vec<TabId> = stale.into_iter().map(Tab::id).collect();
        if stale.is_empty() {
            return;
        }
        for tab_id in stale {
            log::debug!("Closing tab {tab_id}: Save As replaced {}", path.display());
            self.remove_tab_by_id(tab_id, window, cx);
        }
        self.save_state_async(cx, window);
        cx.notify();
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::super::snapshot::{EncodedSave, SaveSnapshot};
    use crate::fulgur::{
        Fulgur,
        editor_tab::TabLocation,
        files::file_operations::test_helpers::{
            notification_count, open_window_with_fulgur, setup_fulgur_with_root,
        },
        tab::{Tab, TabId},
        ui::components_utils::UTF_8,
    };
    use crate::test_support::register_window_in_global_manager;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    /// Write a file holding `"on disk"` and return its canonical path.
    ///
    /// ### Arguments
    /// - `dir`: The temporary directory to write into
    ///
    /// ### Returns
    /// - `PathBuf`: The canonical path of the written file
    fn existing_file(dir: &TempDir) -> PathBuf {
        let path = dir.path().join("target.txt");
        std::fs::write(&path, "on disk").expect("failed to write the destination");
        std::fs::canonicalize(&path).expect("failed to canonicalize the destination")
    }

    /// Point a window's first tab at `path`, clean or with unsaved changes.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's Fulgur entity
    /// - `path`: The path the tab must back
    /// - `modified`: Whether the tab has unsaved changes
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `TabId`: The id of the retargeted tab
    fn back_first_tab_with(
        fulgur: &Entity<Fulgur>,
        path: &Path,
        modified: bool,
        cx: &mut TestAppContext,
    ) -> TabId {
        fulgur.update(cx, |this, cx| {
            let tab = this.tabs.first().expect("expected a first tab").clone();
            tab.update(cx, |tab, _cx| {
                let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                editor_tab.location = TabLocation::Local(path.to_path_buf());
                editor_tab.modified = modified;
            });
            tab.read(cx).id()
        })
    }

    /// Open a new untitled tab holding `"saved as"` and run "Save As" on it to `path`.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's Fulgur entity
    /// - `visual_cx`: The window's visual test context
    /// - `path`: The "Save As" destination
    ///
    /// ### Returns
    /// - `TabId`: The id of the tab that was saved
    fn save_new_tab_as(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        path: &Path,
    ) -> TabId {
        let tab_id = visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.new_tab(window, cx);
                let tab = this.tabs.last().expect("expected the new tab").clone();
                let prepared = tab.update(cx, |tab, cx| {
                    let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                    editor_tab.content.update(cx, |state, cx| {
                        state.set_value("saved as", window, cx);
                    });
                    SaveSnapshot::capture(editor_tab, cx).prepare(UTF_8)
                });
                let tab_id = tab.read(cx).id();
                let encoded = EncodedSave {
                    bytes: prepared.encoded.expect("UTF-8 encodes any text"),
                    encoding: UTF_8.to_string(),
                    fingerprint: prepared.fingerprint,
                };
                this.finalize_save_as(tab_id, path, encoded, window, cx);
                tab_id
            })
        });
        visual_cx.run_until_parked();
        tab_id
    }

    /// The ids of a window's tabs that back `path`.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's Fulgur entity
    /// - `path`: The path to look for
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `Vec<TabId>`: The ids of the tabs backing `path`, in tab order
    fn tabs_backing(fulgur: &Entity<Fulgur>, path: &Path, cx: &mut TestAppContext) -> Vec<TabId> {
        fulgur.read_with(cx, |this, cx| {
            this.tabs
                .iter()
                .map(|tab| tab.read(cx))
                .filter(|tab| tab.has_file_path(path))
                .map(Tab::id)
                .collect()
        })
    }

    /// Open a second Fulgur window and register both windows with the window manager.
    ///
    /// ### Arguments
    /// - `first`: The Fulgur entity of the already open window
    /// - `cx`: The test application context
    ///
    /// ### Returns
    /// - `Entity<Fulgur>`: The Fulgur entity of the second window
    fn open_second_window(first: &Entity<Fulgur>, cx: &mut TestAppContext) -> Entity<Fulgur> {
        let first_window_id = first.read_with(cx, |this, _| this.window_id);
        register_window_in_global_manager(cx, first_window_id, first);
        let (second_window_id, second) = open_window_with_fulgur(cx);
        register_window_in_global_manager(cx, second_window_id, &second);
        second
    }

    #[gpui_kit::test]
    fn save_as_over_a_clean_tab_closes_it_and_keeps_the_watch(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir);
        back_first_tab_with(&fulgur, &path, false, cx);
        fulgur.update(cx, |this, cx| {
            this.start_file_watcher(cx);
            this.watch_file(&path);
        });

        let saved_tab_id = save_new_tab_as(&fulgur, &mut visual_cx, &path);

        assert_eq!(
            tabs_backing(&fulgur, &path, cx),
            vec![saved_tab_id],
            "the stale clean tab must be closed, leaving the saved tab as the only one"
        );
        assert_eq!(
            std::fs::read_to_string(&path).expect("failed to read the destination"),
            "saved as"
        );
        let still_watched = fulgur.read_with(cx, |this, _| {
            this.file_watch_state
                .file_watcher
                .as_ref()
                .is_some_and(|watcher| watcher.is_watching(&path))
        });
        assert!(
            still_watched,
            "closing the superseded tab must not unwatch the path the saved tab now backs"
        );
    }

    #[gpui_kit::test]
    fn save_as_over_an_unsaved_tab_is_refused_before_writing(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir);
        let unsaved_tab_id = back_first_tab_with(&fulgur, &path, true, cx);
        let notifications_before = notification_count(&mut visual_cx);

        save_new_tab_as(&fulgur, &mut visual_cx, &path);

        assert_eq!(
            std::fs::read_to_string(&path).expect("failed to read the destination"),
            "on disk",
            "a refused Save As must not write anything"
        );
        assert_eq!(
            tabs_backing(&fulgur, &path, cx),
            vec![unsaved_tab_id],
            "the unsaved tab must stay open and stay the only tab backing the path"
        );
        assert_eq!(
            notification_count(&mut visual_cx),
            notifications_before + 1,
            "the user must be told why the Save As was refused"
        );
    }

    #[gpui_kit::test]
    fn save_as_over_a_clean_tab_in_another_window_closes_it(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_window(&fulgur, cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir);
        back_first_tab_with(&second, &path, false, cx);

        let saved_tab_id = save_new_tab_as(&fulgur, &mut visual_cx, &path);
        cx.run_until_parked();

        assert!(
            tabs_backing(&second, &path, cx).is_empty(),
            "the other window's stale clean tab must be closed"
        );
        assert_eq!(tabs_backing(&fulgur, &path, cx), vec![saved_tab_id]);
    }

    #[gpui_kit::test]
    fn save_as_over_an_unsaved_tab_in_another_window_is_refused(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let second = open_second_window(&fulgur, cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = existing_file(&dir);
        let unsaved_tab_id = back_first_tab_with(&second, &path, true, cx);

        save_new_tab_as(&fulgur, &mut visual_cx, &path);
        cx.run_until_parked();

        assert_eq!(
            std::fs::read_to_string(&path).expect("failed to read the destination"),
            "on disk",
            "a refused Save As must not write anything"
        );
        assert_eq!(tabs_backing(&second, &path, cx), vec![unsaved_tab_id]);
        assert!(
            tabs_backing(&fulgur, &path, cx).is_empty(),
            "the saving tab must not be retargeted at a refused destination"
        );
    }
}
