use crate::fulgur::i18n::ts;
use anyhow::anyhow;
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, Window};

use crate::fulgur::Fulgur;
use crate::fulgur::files::file_operations::{DiskChangePolicy, SaveContinuation};
use crate::fulgur::state::SnapshotKind;
use crate::fulgur::ui::tabs::editor_tab::{EditorTab, TabLocation};
use crate::fulgur::ui::tabs::tab::TabId;

impl Fulgur {
    /// Whether closing would silently drop an editor tab's buffer because the
    /// session snapshot cannot hold it, under this window's persistence setting.
    ///
    /// ### Arguments
    /// - `editor_tab`: The editor tab to inspect
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the close flows must offer to save the tab first
    pub(crate) fn editor_needs_large_file_close_warning(
        &self,
        editor_tab: &EditorTab,
        cx: &App,
    ) -> bool {
        editor_tab.needs_large_file_close_warning(
            self.settings.app_settings.persist_unsaved_buffers,
            self.file_missing_probe(SnapshotKind::Blocking),
            cx,
        )
    }

    /// Collect the ids of editor tabs whose buffer would be silently dropped on
    /// close because it is too large to persist.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<TabId>`: The ids of the tabs needing a large-file warning, in tab order
    pub fn large_unpersistable_tabs(&self, cx: &App) -> Vec<TabId> {
        self.tabs
            .iter()
            .filter_map(|tab| {
                let editor_tab = tab.read(cx).as_editor()?;
                self.editor_needs_large_file_close_warning(editor_tab, cx)
                    .then_some(editor_tab.id)
            })
            .collect()
    }

    /// Save a tab named by a large-file close warning in the background, then
    /// run `resume`.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab to save
    /// - `resume`: Continues the close once the tab is saved
    /// - `window`: The window owning the tab
    /// - `cx`: The application context
    pub(super) fn save_tab_for_close(
        &mut self,
        tab_id: TabId,
        resume: SaveContinuation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.close_save_location(tab_id, cx) {
            Ok(location) if location.has_backing_file() => {
                self.save_editor_tab(tab_id, DiskChangePolicy::Prompt, Some(resume), window, cx);
            }
            Ok(_) => self.save_tab_as(tab_id, Some(resume), window, cx),
            Err(e) => self.report_close_save_failure(tab_id, &e, window, cx),
        }
    }

    /// The location of a tab that a close-time save may write without first
    /// asking the user to settle an earlier save or a lossy conversion.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab about to be saved
    /// - `cx`: The application context
    ///
    /// ### Errors
    /// - Returns an error if the tab already has a local save in flight, is
    ///   missing, is not an editor tab, or was decoded lossily.
    ///
    /// ### Returns
    /// - `Ok(TabLocation)`: Where the tab is saved
    /// - `Err(anyhow::Error)`: The tab must be saved manually
    fn close_save_location(&self, tab_id: TabId, cx: &App) -> anyhow::Result<TabLocation> {
        if self.inflight_saves.contains_key(&tab_id) {
            return Err(anyhow!(
                "a save of this tab is still in progress; try again once it completes"
            ));
        }
        let tab = self
            .tab_entity_of(tab_id, cx)
            .ok_or_else(|| anyhow!("tab no longer exists"))?;
        let tab = tab.read(cx);
        let editor_tab = tab
            .as_editor()
            .ok_or_else(|| anyhow!("tab is not an editor tab"))?;
        if editor_tab.lossy_decode {
            return Err(anyhow!(
                "file was decoded lossily; save it manually to confirm the conversion"
            ));
        }
        Ok(editor_tab.location.clone())
    }

    /// Log and notify a failed close-time save.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab that could not be saved
    /// - `error`: The save error
    /// - `window`: The window showing the notification
    /// - `cx`: The application context
    fn report_close_save_failure(
        &self,
        tab_id: TabId,
        error: &anyhow::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filename = self.tab_filename(tab_id, cx);
        log::error!("Failed to save large file '{filename}' on close: {error}");
        window.push_notification(
            (
                NotificationType::Error,
                ts!(
                    "notification.save_named_failed",
                    name = filename,
                    error = error
                ),
            ),
            cx,
        );
    }

    /// The display filename for a tab, for use in warning messages.
    ///
    /// ### Arguments
    /// - `tab_id`: The tab to describe
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `String`: The file name, or the tab title when there is no path
    pub(super) fn tab_filename(&self, tab_id: TabId, cx: &App) -> String {
        self.tab_entity_of(tab_id, cx)
            .and_then(|tab| {
                let tab = tab.read(cx);
                let editor_tab = tab.as_editor()?;
                let name = editor_tab
                    .file_path()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .map_or_else(|| editor_tab.title.display().to_string(), str::to_string);
                Some(name)
            })
            .unwrap_or_else(|| "file".to_string())
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use crate::fulgur::{
        Fulgur,
        editor_tab::{TabLocation, replace_editor_text},
        files::file_operations::SaveContinuation,
        tab::TabId,
    };
    use crate::test_support::{has_active_dialog, setup_fulgur_with_root};
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use std::time::SystemTime;
    use tempfile::TempDir;

    /// "café" as stored in windows-1252, where the accented letter is the single byte 0xE9.
    const LEGACY_BYTES: &[u8] = b"caf\xE9";

    /// Point the window's tab at a windows-1252 file on disk and type `text` into it.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `path`: The legacy-encoded file the tab is backed by
    /// - `text`: The edited buffer content
    /// - `lossy_decode`: Whether the file is flagged as decoded with replacement characters
    ///
    /// ### Returns
    /// - `TabId`: The id of the prepared tab
    fn open_legacy_tab(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        path: &Path,
        text: &str,
        lossy_decode: bool,
    ) -> TabId {
        std::fs::write(path, LEGACY_BYTES).expect("failed to write legacy file");
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.stop_file_watcher();
                let tab = this.tabs.last().expect("expected a tab").clone();
                tab.update(cx, |tab, cx| {
                    let editor_tab = tab.as_editor_mut().expect("expected an editor tab");
                    editor_tab.location = TabLocation::Local(path.to_path_buf());
                    editor_tab.encoding = "windows-1252".to_string();
                    editor_tab.lossy_decode = lossy_decode;
                    editor_tab.content.update(cx, |state, cx| {
                        replace_editor_text(state, text, window, cx);
                    });
                });
                tab.read(cx).id()
            })
        })
    }

    /// Start the close-time save of a tab with a continuation counting its runs.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `tab_id`: The tab to save
    ///
    /// ### Returns
    /// - `Rc<Cell<usize>>`: How many times the close plan was resumed
    fn start_close_save(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        tab_id: TabId,
    ) -> Rc<Cell<usize>> {
        let resumed = Rc::new(Cell::new(0));
        let counter = Rc::clone(&resumed);
        let resume: SaveContinuation = Rc::new(move |_, _, _| counter.set(counter.get() + 1));
        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.save_tab_for_close(tab_id, resume, window, cx);
            });
        });
        resumed
    }

    /// Check that a close-time save stopped the close without touching the tab or file.
    ///
    /// ### Arguments
    /// - `fulgur`: The window state owning the tab
    /// - `visual_cx`: The visual test context of the window
    /// - `tab_id`: The tab that was saved
    /// - `path`: The tab's backing file
    /// - `resumed`: The run counter of the close continuation
    fn assert_close_stopped(
        fulgur: &Entity<Fulgur>,
        visual_cx: &mut VisualTestContext,
        tab_id: TabId,
        path: &Path,
        resumed: &Cell<usize>,
    ) {
        visual_cx.run_until_parked();
        assert_eq!(resumed.get(), 0, "a refused save must not resume the close");
        visual_cx.update(|_, cx| {
            let tab = fulgur
                .read(cx)
                .tab_entity_of(tab_id, cx)
                .expect("tab should exist");
            assert!(
                tab.read(cx).as_editor().expect("editor tab").modified,
                "a refused save must keep the edits dirty"
            );
        });
        assert_eq!(
            std::fs::read(path).expect("file should exist"),
            LEGACY_BYTES
        );
    }

    #[gpui_kit::test]
    fn test_close_save_writes_in_background_then_resumes(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("large.txt");
        let tab_id = open_legacy_tab(&fulgur, &mut visual_cx, &path, "café au lait", false);

        let resumed = start_close_save(&fulgur, &mut visual_cx, tab_id);
        visual_cx.update(|_, cx| {
            assert!(
                fulgur.read(cx).inflight_saves.contains_key(&tab_id),
                "the write must be dispatched to the background, not done inline"
            );
        });
        assert_eq!(resumed.get(), 0, "the close must wait for the write");
        visual_cx.run_until_parked();

        assert_eq!(resumed.get(), 1);
        assert_eq!(
            std::fs::read(&path).expect("file should exist"),
            b"caf\xE9 au lait"
        );
        visual_cx.update(|_, cx| {
            let tab = fulgur
                .read(cx)
                .tab_entity_of(tab_id, cx)
                .expect("tab should exist");
            assert!(!tab.read(cx).as_editor().expect("editor tab").modified);
        });
        assert!(!has_active_dialog(&mut visual_cx));
    }

    #[gpui_kit::test]
    fn test_close_save_stops_on_unmappable_content(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("large.txt");
        let tab_id = open_legacy_tab(&fulgur, &mut visual_cx, &path, "café ☃", false);

        let resumed = start_close_save(&fulgur, &mut visual_cx, tab_id);

        assert_close_stopped(&fulgur, &mut visual_cx, tab_id, &path, &resumed);
        assert!(
            has_active_dialog(&mut visual_cx),
            "the lossy-save dialog must offer the conversion"
        );
    }

    #[gpui_kit::test]
    fn test_close_save_refuses_lossy_decoded_tab(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("large.txt");
        let tab_id = open_legacy_tab(&fulgur, &mut visual_cx, &path, "café", true);

        let resumed = start_close_save(&fulgur, &mut visual_cx, tab_id);

        assert_close_stopped(&fulgur, &mut visual_cx, tab_id, &path, &resumed);
    }

    #[gpui_kit::test]
    fn test_close_save_stops_on_file_changed_on_disk(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("large.txt");
        let tab_id = open_legacy_tab(&fulgur, &mut visual_cx, &path, "café", false);
        visual_cx.update(|_, cx| {
            fulgur.update(cx, |this, cx| {
                this.update_editor_tab(tab_id, cx, |editor_tab, _| {
                    // The file on disk was written after the version the buffer is based on.
                    editor_tab.file_last_modified = Some(SystemTime::UNIX_EPOCH);
                });
            });
        });

        let resumed = start_close_save(&fulgur, &mut visual_cx, tab_id);

        assert_close_stopped(&fulgur, &mut visual_cx, tab_id, &path, &resumed);
        assert!(
            has_active_dialog(&mut visual_cx),
            "the save-conflict dialog must open"
        );
    }

    #[gpui_kit::test]
    fn test_close_save_refuses_tab_with_save_in_flight(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur_with_root(cx);
        let dir = TempDir::new().expect("failed to create temp dir");
        let path = dir.path().join("large.txt");
        let tab_id = open_legacy_tab(&fulgur, &mut visual_cx, &path, "café", false);
        fulgur.update(cx, |this, _| {
            this.inflight_saves.insert(tab_id, path.clone());
        });

        let resumed = start_close_save(&fulgur, &mut visual_cx, tab_id);

        assert_close_stopped(&fulgur, &mut visual_cx, tab_id, &path, &resumed);
        fulgur.update(cx, |this, _| {
            this.inflight_saves.remove(&tab_id);
        });
    }
}
