use super::super::{DecodedContents, binary_file_notice, decode_text_file};
use super::{notice_file_name, read_failure_notice};
use crate::fulgur::{
    Fulgur, editor_tab::ContentRevision, state::file_modified_system_time, tab::Tab,
    ui::tabs::tab::TabId,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{Context, SharedString, Window};
use std::path::PathBuf;
use std::time::SystemTime;

mod saved_contents;

/// Editor state that must remain unchanged while a local reload is in flight.
struct LocalReloadGuard {
    tab_id: TabId,
    path: PathBuf,
    content_revision: ContentRevision,
}

impl Fulgur {
    /// Reload tab content from disk
    ///
    /// ### Arguments
    /// - `tab_index`: The index of the tab to reload
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn reload_tab_from_disk(
        &mut self,
        tab_index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A placeholder still waiting for its first read gets the latest version
        // from that read, which re-checks the file once it lands.
        let guard = if let Some(Tab::Editor(editor_tab)) =
            self.tabs.get(tab_index).map(|tab| tab.read(cx))
            && !editor_tab.awaiting_content
        {
            editor_tab
                .file_path()
                .cloned()
                .map(|path| LocalReloadGuard {
                    tab_id: editor_tab.id,
                    path,
                    content_revision: editor_tab.content_revision(cx),
                })
        } else {
            None
        };
        let Some(guard) = guard else {
            return;
        };
        log::debug!("Reloading tab content from disk: {}", guard.path.display());
        cx.spawn_in(window, async move |view, window| {
            let read_path = guard.path.clone();
            let read_result = window
                .background_executor()
                .spawn(async move {
                    // Taken before the read so a write racing it reads as a later change.
                    let disk_modified = file_modified_system_time(&read_path);
                    std::fs::read(&read_path).map(|bytes| (decode_text_file(bytes), disk_modified))
                })
                .await;
            match read_result {
                Ok((Some(decoded), disk_modified)) => {
                    window
                        .update(|window, cx| {
                            _ = view.update(cx, |this, cx| {
                                this.apply_reloaded_contents(
                                    guard,
                                    decoded,
                                    disk_modified,
                                    window,
                                    cx,
                                );
                            });
                        })
                        .ok();
                }
                Ok((None, _)) => {
                    log::warn!(
                        "Refusing to reload {}: it now looks binary",
                        guard.path.display()
                    );
                    let notice = binary_file_notice("reload", &notice_file_name(&guard.path));
                    window
                        .update(|window, cx| {
                            window.push_notification(
                                (NotificationType::Warning, SharedString::from(notice)),
                                cx,
                            );
                        })
                        .ok();
                }
                Err(error) => {
                    log::error!("Failed to reload file {}: {error}", guard.path.display());
                    let notice = read_failure_notice("reload", &guard.path, &error);
                    window
                        .update(|window, cx| {
                            window.push_notification(
                                (NotificationType::Error, SharedString::from(notice)),
                                cx,
                            );
                        })
                        .ok();
                }
            }
        })
        .detach();
    }

    /// Apply freshly decoded file contents to the editor tab backing a path.
    ///
    /// ### Arguments
    /// - `guard`: Stable tab, path, and content revision captured before the read
    /// - `decoded`: The decoded file contents produced off the UI thread
    /// - `disk_modified`: The file's modification time, read just before its contents
    /// - `window`: The window context
    /// - `cx`: The application context
    fn apply_reloaded_contents(
        &mut self,
        guard: LocalReloadGuard,
        decoded: DecodedContents,
        disk_modified: Option<SystemTime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_index) = self.tab_index_of(guard.tab_id, cx) else {
            return;
        };
        let Some(tab_entity) = self.tabs.get(tab_index).cloned() else {
            return;
        };
        let Some((current_path, current_revision)) =
            tab_entity.read(cx).as_editor().and_then(|editor| {
                editor
                    .file_path()
                    .cloned()
                    .map(|path| (path, editor.content_revision(cx)))
            })
        else {
            return;
        };
        if current_path != guard.path {
            return;
        }
        if current_revision != guard.content_revision {
            log::warn!(
                "Discarding stale reload for {} because the buffer changed while reading",
                guard.path.display()
            );
            tab_entity.update(cx, |tab, cx| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.check_modified(cx);
                    cx.notify();
                }
            });
            if self.active_tab_index(cx) == Some(tab_index) {
                self.show_file_conflict_dialog(&guard.path, guard.tab_id, window, cx);
            } else {
                self.file_watch_state.pending_conflicts.insert(guard.path);
            }
            return;
        }
        tab_entity.update(cx, |tab, cx| {
            let Some(editor_tab) = tab.as_editor_mut() else {
                return;
            };
            let (cursor, scroll_offset) = {
                let input_state = editor_tab.content.read(cx);
                (input_state.cursor(), input_state.scroll_offset())
            };
            tab.load_disk_contents(decoded, disk_modified, window, cx);
            if let Some(editor_tab) = tab.as_editor_mut() {
                editor_tab.content.update(cx, |input_state, cx| {
                    input_state.set_selected_range(cursor..cursor, cx);
                    input_state.set_scroll_offset(scroll_offset, cx);
                });
            }
            log::debug!(
                "Tab reloaded successfully from disk: {}",
                guard.path.display()
            );
        });
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
