use super::{
    RemoteFileResult, RemoteOpenResult, binary_file_notice, remote_types::RemoteReloadGuard,
};
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::{Fulgur, editor_tab, tab::Tab};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{App, Context, Window};
use std::path::PathBuf;

impl Fulgur {
    /// Drain pending remote file results and open loaded content in new tabs.
    ///
    /// Called every render pass. When SSH background threads deliver results
    /// (success or error), this method consumes them and either opens new tabs with
    /// loaded content or shows error notifications.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn process_pending_remote_files(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outcomes = std::mem::take(&mut *self.pending_remote_open.lock());
        if outcomes.is_empty() {
            return;
        }
        for outcome in outcomes {
            let target_tab_id = outcome.target_tab_id;
            let target_reload_guard = outcome.target_reload_guard;
            let history_url = outcome.history_url;
            if let Some(tab_id) = target_tab_id {
                if let Some(request_id) = outcome.target_request_id {
                    if self.latest_remote_open_request_by_tab.get(&tab_id) != Some(&request_id) {
                        // A newer request for this tab is already in flight; ignore stale completion.
                        continue;
                    }
                    self.latest_remote_open_request_by_tab.remove(&tab_id);
                }
                self.inflight_content_loads.remove(&tab_id);
            }

            match outcome.result {
                Ok(RemoteOpenResult::File(remote_file)) => {
                    if let Some(tab_id) = target_tab_id {
                        if let Some(guard) = target_reload_guard {
                            self.apply_remote_reload_to_existing_tab(
                                tab_id,
                                &guard,
                                remote_file,
                                window,
                                cx,
                            );
                        }
                    } else {
                        self.last_failed_remote_open_url = None;
                        Self::record_remote_history_url_if_opened(
                            history_url,
                            &remote_file.spec,
                            cx,
                        );
                        // Another open of the same file may have completed first.
                        if self.reveal_open_remote_file(&remote_file.spec, window, cx) {
                            continue;
                        }
                        let recent_remote_url =
                            crate::fulgur::sync::ssh::url::format_remote_url(&remote_file.spec);
                        log::debug!(
                            "Remote file loaded: {}:{}",
                            remote_file.spec.host,
                            remote_file.spec.path
                        );
                        let new_tab_id = self.allocate_tab_id();
                        let mut editor_tab = editor_tab::EditorTab::from_remote_loaded(
                            new_tab_id,
                            remote_file,
                            window,
                            cx,
                            &self.settings.editor_settings,
                        );
                        if Self::shared_state(cx).read_only_session {
                            editor_tab.make_read_only(cx);
                        }
                        self.place_editor_tab_reusing_scratch(Tab::Editor(editor_tab), window, cx);
                        self.focus_active_tab(window, cx);
                        self.record_recent_file(PathBuf::from(recent_remote_url), cx);
                        self.save_state_async(cx, window);
                        cx.notify();
                    }
                }
                Ok(RemoteOpenResult::Browse(browse)) => {
                    if target_tab_id.is_some() {
                        window.push_notification(
                            (
                                NotificationType::Error,
                                gpui_kit::SharedString::from(
                                    "Restored remote tab path is no longer a file",
                                ),
                            ),
                            cx,
                        );
                    } else {
                        Self::record_remote_history_url_if_opened(
                            history_url,
                            &browse.directory_spec,
                            cx,
                        );
                        self.show_remote_path_browser_dialog(window, cx, &browse);
                    }
                }
                Ok(RemoteOpenResult::Binary(spec)) => {
                    log::warn!(
                        "Refusing to open binary remote file: {}:{}",
                        spec.host,
                        spec.path
                    );
                    let file_name = spec.file_name();
                    window.push_notification(
                        (
                            NotificationType::Warning,
                            gpui_kit::SharedString::from(binary_file_notice("open", file_name)),
                        ),
                        cx,
                    );
                }
                Err(msg) => {
                    window.push_notification(
                        (NotificationType::Error, gpui_kit::SharedString::from(msg)),
                        cx,
                    );
                }
            }
        }
    }

    /// Record a dialog URL in the remote history once its exact location was opened.
    ///
    /// ### Arguments
    /// - `history_url`: URL submitted in the Open Remote File dialog, `None` for other opens
    /// - `opened`: Location actually opened, as a file or in the remote browser
    /// - `cx`: The application context
    fn record_remote_history_url_if_opened(
        history_url: Option<String>,
        opened: &crate::fulgur::sync::ssh::url::RemoteSpec,
        cx: &mut App,
    ) {
        let Some(history_url) = history_url else {
            return;
        };
        if crate::fulgur::sync::ssh::url::format_remote_history_url(opened) == history_url {
            Self::record_remote_history_url(history_url, cx);
        }
    }

    /// Apply fresh remote contents to an already-restored tab after lazy reconnect.
    ///
    /// A tab that changed while the remote read was pending is left untouched, and
    /// stays awaiting its remote content.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable editor tab id to update
    /// - `guard`: Content revision and source captured before the SSH read
    /// - `remote_file`: Loaded remote payload from SSH worker
    /// - `window`: The window context
    /// - `cx`: The application context
    fn apply_remote_reload_to_existing_tab(
        &mut self,
        tab_id: TabId,
        guard: &RemoteReloadGuard,
        remote_file: RemoteFileResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab_entity) = self.tab_entity_of(tab_id, cx) else {
            return;
        };
        let can_apply = tab_entity.read(cx).as_editor().is_some_and(|editor| {
            editor.content_revision(cx) == guard.content_revision
                && matches!(
                    &editor.location,
                    crate::fulgur::editor_tab::TabLocation::Remote(spec)
                        if crate::fulgur::sync::ssh::url::format_remote_url(spec) == guard.source_url
                )
        });
        if !can_apply {
            log::warn!(
                "Discarding stale remote reload for tab {tab_id} because its source or content changed"
            );
            tab_entity.update(cx, |tab, cx| {
                if let Some(editor) = tab.as_editor_mut() {
                    editor.check_modified(cx);
                    cx.notify();
                }
            });
            window.push_notification(
                (
                    NotificationType::Warning,
                    gpui_kit::SharedString::from(
                        "Remote reload skipped because the tab changed while loading; local edits were kept",
                    ),
                ),
                cx,
            );
            return;
        }
        tab_entity.update(cx, |tab, cx| {
            tab.replace_with_saved_contents(
                &remote_file.content,
                remote_file.line_ending,
                window,
                cx,
            );
            let Some(editor_tab) = tab.as_editor_mut() else {
                return;
            };
            editor_tab.location =
                crate::fulgur::editor_tab::TabLocation::Remote(remote_file.spec.clone());
            editor_tab.encoding = remote_file.encoding;
            editor_tab.lossy_decode = remote_file.lossy;
            editor_tab.finish_awaiting_content(cx);
            editor_tab.remote_baseline.set(remote_file.version);
            editor_tab.record_file_metadata(
                remote_file.file_size,
                remote_file.version.and_then(|version| version.modified()),
            );
            editor_tab.title = remote_file.spec.file_name().to_string().into();
            let language = crate::fulgur::languages::supported_languages::language_from_content(
                editor_tab.title.as_ref(),
                &remote_file.content,
            );
            tab.force_language(cx, language);
            cx.notify();
        });
        cx.notify();
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod outcome_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod placeholder_tests;
#[cfg(all(test, feature = "gpui-test-support"))]
mod test_support;
