use super::super::persistence::{
    TabContent, TabState, get_file_modified_time, parse_modified_time,
};
use super::decision::{TabRestoreDecision, determine_tab_restore_strategy};
use crate::fulgur::{
    Fulgur,
    editor_tab::{EditorTab, FromFileParams, TabLocation, TabTitle},
    files::{file_operations::RemoteFileResult, line_ending::LineEnding},
    tab::{Tab, TabId},
    ui::components_utils::UTF_8,
    ui::tabs::color_tag::ColorTag,
};
use gpui_kit::{App, Context, Window};
use std::fs;
use std::path::PathBuf;

impl Fulgur {
    /// Restore tabs from the startup snapshot slot of this window
    ///
    /// ### Arguments
    /// - `window`: The window to load the state from
    /// - `cx`: The application context
    /// - `window_index`: Index of the window state to restore (0 = first window, etc.)
    pub fn load_state(&mut self, window: &mut Window, cx: &mut Context<Self>, window_index: usize) {
        log::debug!("Loading application state for window {window_index}...");
        // Temporarily disable indent guides during restoration to prevent crash
        let original_indent_guides = self.settings.editor_settings.show_indent_guides;
        self.settings.editor_settings.show_indent_guides = false;
        let window_state = cx
            .global::<crate::fulgur::shared_state::SharedAppState>()
            .restore_state
            .borrow_mut()
            .get_mut(window_index)
            .and_then(Option::take);
        if let Some(window_state) = window_state {
            log::debug!(
                "Restoring {} tabs from startup snapshot",
                window_state.tabs.len()
            );
            self.tabs.clear();
            self.inflight_content_loads.clear();
            // Restored tabs keep the identity they were persisted under, so the
            // first save of the session updates their rows in place rather than
            // deleting and reinserting every buffer under a fresh identity.
            let mut highest_tab_id = 0;
            let mut saved_active_editor_id = None;
            let mut changed_on_disk_tabs = Vec::new();
            let mut placeholder_reads = Vec::new();
            let active_tab_index = window_state.active_tab_index;
            for (saved_index, tab_state) in window_state.tabs.into_iter().enumerate() {
                let tab_id = TabId(tab_state.tab_id);
                let tab = self.restore_tab_from_state(tab_state, tab_id, window, cx);
                if let Some((mut editor_tab, changed_on_disk)) = tab {
                    if Fulgur::shared_state(cx).read_only_session
                        && !editor_tab.is_blank_scratch(cx)
                    {
                        editor_tab.make_read_only(cx);
                    }
                    if active_tab_index == Some(saved_index) {
                        saved_active_editor_id = Some(editor_tab.id);
                    }
                    if changed_on_disk && let Some(path) = editor_tab.file_path() {
                        changed_on_disk_tabs.push((editor_tab.id, path.clone()));
                    }
                    if editor_tab.awaiting_content
                        && let Some(path) = editor_tab.file_path()
                    {
                        placeholder_reads.push((editor_tab.id, path.clone()));
                    }
                    self.tabs.push(Tab::Editor(editor_tab).into_entity(cx));
                    highest_tab_id = highest_tab_id.max(tab_id.0);
                }
            }
            self.next_tab_id = TabId(highest_tab_id.saturating_add(1));
            self.insert_preview_tabs_for_markdown(cx);
            self.queue_restore_conflicts(changed_on_disk_tabs, cx);
            let startup_tab_id = (self.settings.app_settings.new_tab_on_startup
                && !self.tabs.is_empty())
            .then(|| self.trailing_scratch_tab(window, cx));
            self.active_tab_id = startup_tab_id
                .or(saved_active_editor_id)
                .or_else(|| self.tabs.first().map(|t| t.read(cx).id()));

            // A placeholder log tab turns its log view on once its read lands.
            let active_log_tab_id = self
                .active_tab(cx)
                .and_then(Tab::as_editor)
                .filter(|editor| editor.log_view && !editor.awaiting_content)
                .map(|editor| editor.id);
            if let Some(active_id) = active_log_tab_id {
                self.activate_log_view(active_id, window, cx);
            }
            // The active tab's file is read first, as the only one on screen.
            placeholder_reads.sort_by_key(|(tab_id, _)| Some(*tab_id) != self.active_tab_id);
            for (tab_id, path) in placeholder_reads {
                self.load_placeholder_file_content(tab_id, path, window, cx);
            }

            cx.notify();
        } else {
            log::warn!("No saved state for window {window_index}, starting fresh");
        }
        if self.tabs.is_empty() {
            log::debug!("No tabs restored, creating initial empty tab");
            let initial_tab = Tab::Editor(EditorTab::new(
                TabId(0),
                TabTitle::Untitled,
                window,
                cx,
                &self.settings.editor_settings,
            ));
            self.active_tab_id = Some(initial_tab.id());
            self.tabs.push(initial_tab.into_entity(cx));
            self.next_tab_id = TabId(1);
        }
        self.settings.editor_settings.show_indent_guides = original_indent_guides;
        if original_indent_guides {
            // Indent guides were disabled during restoration; push the real
            // settings into every restored tab once this update cycle is done.
            cx.defer_in(window, |this, window, cx| {
                this.apply_editor_settings_to_tabs(window, cx);
            });
        }
    }

    /// Queue a file conflict for every restored tab whose file changed on disk
    /// after its unsaved edits were persisted.
    ///
    /// ### Arguments
    /// - `changed_on_disk_tabs`: The restored tab ids with their file paths
    /// - `cx`: The application context
    fn queue_restore_conflicts(&mut self, changed_on_disk_tabs: Vec<(TabId, PathBuf)>, cx: &App) {
        for (tab_id, path) in changed_on_disk_tabs {
            if self.tab_index_of(tab_id, cx).is_none() {
                continue;
            }
            log::warn!(
                "{} changed on disk after its unsaved edits were persisted, keeping the edits and raising a conflict",
                path.display()
            );
            self.file_watch_state.pending_conflicts.insert(path);
        }
    }

    /// Restore a single tab from saved state:
    ///
    /// - If the tab has no unsaved content and its file exists, it is restored as a placeholder awaiting its content, and `load_state` reads the file in the background. A file that then looks binary or fails to read closes the tab with a notification, as there is nothing to restore it from.
    /// - If the tab has unsaved content and its file exists, the saved content is restored as modified. When the file changed on disk after the save, the tab is flagged so a conflict is raised.
    /// - If the tab has unsaved content and its file is missing, the saved content is restored as modified and the tab keeps its path, encoding and lossy flag, marked as a missing file, since the file may only be unreachable for now.
    /// - If the tab has no unsaved content and its file is missing or unreadable, the tab is skipped.
    /// - If no path and no content is provided, the tab will be skipped.
    /// - A log file restored without unsaved content opens in log view. One with unsaved content stays in the editor, as the log view would replace it with the file.
    ///
    /// ### Arguments
    /// - `tab_state`: The saved state of the tab
    /// - `tab_id`: The ID to assign to this tab (based on position)
    /// - `window`: The window to restore the tab to
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some((EditorTab, bool))`: The restored tab, and whether its file changed on disk after its unsaved edits were persisted
    /// - `None`: If the tab could not be restored
    fn restore_tab_from_state(
        &mut self,
        tab_state: TabState,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(EditorTab, bool)> {
        log::debug!("Restoring tab: {}", tab_state.title);

        let color_tag = tab_state.color_tag.as_deref().and_then(ColorTag::from_key);
        let saved_encoding = tab_state.encoding.unwrap_or_else(|| UTF_8.to_string());
        let saved_lossy_decode = tab_state.lossy_decode;
        let saved_line_ending = tab_state.line_ending;
        let saved_language = tab_state.language_override;
        let file_exists = tab_state.file_path.as_ref().is_some_and(|p| p.exists());
        let file_modified_time = tab_state
            .file_path
            .as_deref()
            .and_then(get_file_modified_time);
        let readable_file = tab_state
            .file_path
            .as_ref()
            .and_then(|path| fs::File::open(path).ok());
        let can_read_file = readable_file.is_some();
        let persisted_baseline = tab_state
            .last_saved
            .as_deref()
            .and_then(parse_modified_time);
        let decision = determine_tab_restore_strategy(
            tab_state.file_path.clone(),
            tab_state.remote.clone(),
            tab_state.content.map(TabContent::into_string),
            tab_state.last_saved,
            file_exists,
            file_modified_time,
            can_read_file,
        );
        let editor_settings = &self.settings.editor_settings;
        let restore_local_recovery = |path: PathBuf,
                                      content: String,
                                      file_last_modified,
                                      window: &mut Window,
                                      cx: &mut App| {
            let (content, line_ending) = LineEnding::restore(content, saved_line_ending);
            let mut tab = EditorTab::from_file(
                FromFileParams {
                    id: tab_id,
                    path,
                    contents: content,
                    encoding: saved_encoding.clone(),
                    line_ending,
                    is_modified: true,
                    file_last_modified,
                },
                window,
                cx,
                editor_settings,
            );
            tab.lossy_decode = saved_lossy_decode;
            tab
        };
        let mut changed_on_disk = false;
        let mut tab = match decision {
            TabRestoreDecision::RestoreRemote { remote, content } => {
                let is_modified = content.is_some();
                let (restored_content, line_ending) =
                    LineEnding::restore(content.unwrap_or_default(), saved_line_ending);
                let mut tab = EditorTab::from_remote_loaded(
                    tab_id,
                    RemoteFileResult {
                        spec: remote.to_remote_spec(),
                        file_size: restored_content.len(),
                        content: restored_content,
                        encoding: saved_encoding,
                        line_ending,
                        lossy: saved_lossy_decode,
                        version: None,
                    },
                    window,
                    cx,
                    &self.settings.editor_settings,
                );
                if is_modified {
                    tab.mark_saved_baseline_unknown();
                } else {
                    tab.mark_awaiting_content(cx);
                }
                tab.color_tag = color_tag;
                tab.restore_language_choice(cx, saved_language);
                return Some((tab, false));
            }
            TabRestoreDecision::LoadFromFile { path } => {
                // A clean tab persists no buffer: its file is read in the
                // background once the window is built (`load_state`).
                let disk_len = readable_file
                    .and_then(|file| file.metadata().ok())
                    .map_or(0, |metadata| metadata.len());
                EditorTab::from_file_awaiting_content(
                    tab_id,
                    path,
                    disk_len,
                    window,
                    cx,
                    &self.settings.editor_settings,
                )
            }
            TabRestoreDecision::UseSavedContentWithPath {
                path,
                content,
                changed_on_disk: file_changed,
            } => {
                changed_on_disk = file_changed;
                // The edits are still based on the version persisted with them,
                // so an unresolved disk change keeps raising its conflict.
                let mut tab = restore_local_recovery(path, content, persisted_baseline, window, cx);
                if persisted_baseline.is_none() {
                    // Persisted while the file was missing: the file found now
                    // is unknown to the edits, even if its conflict is never shown.
                    tab.mark_file_deleted();
                }
                tab
            }
            TabRestoreDecision::UseSavedContentMissingFile { path, content } => {
                // Same state as a file deleted during the session: a save
                // recreates the file, unless another version is back by then.
                let mut tab = restore_local_recovery(path, content, persisted_baseline, window, cx);
                tab.mark_file_deleted();
                tab
            }
            TabRestoreDecision::UseSavedContentNoPath { content } => {
                let (content, line_ending) = LineEnding::restore(content, saved_line_ending);
                let mut tab = EditorTab::from_unsaved_content(
                    tab_id,
                    content,
                    TabTitle::from_persisted(&strip_legacy_modified_indicator(tab_state.title)),
                    tab_state
                        .share
                        .map_or(TabLocation::Untitled, TabLocation::Shared),
                    window,
                    cx,
                    &self.settings.editor_settings,
                );
                tab.adopt_line_ending(line_ending);
                tab
            }
            TabRestoreDecision::Skip => return None,
        };

        let opens_as_log = tab
            .file_path()
            .is_some_and(|path| crate::fulgur::ui::log_view::opens_as_log_by_default(path));
        // Tailing replaces the buffer with the file, so recovered edits stay in the editor.
        tab.log_view = !tab.modified && (tab_state.log_view || opens_as_log);
        tab.color_tag = color_tag;
        tab.restore_language_choice(cx, saved_language);
        Some((tab, changed_on_disk))
    }
}

/// Remove the " •" suffix that older versions baked into restored dirty tab titles
///
/// ### Arguments
/// - `title`: The title read from the session database
///
/// ### Returns
/// - `String`: The title without the legacy modified indicator
fn strip_legacy_modified_indicator(title: String) -> String {
    match title.strip_suffix(" •") {
        Some(stripped) => stripped.to_string(),
        None => title,
    }
}

#[cfg(test)]
mod tests {
    use super::strip_legacy_modified_indicator;

    #[test]
    fn test_strip_legacy_modified_indicator_removes_baked_suffix() {
        assert_eq!(
            strip_legacy_modified_indicator("notes.md •".to_string()),
            "notes.md"
        );
    }

    #[test]
    fn test_strip_legacy_modified_indicator_keeps_clean_title() {
        assert_eq!(
            strip_legacy_modified_indicator("notes.md".to_string()),
            "notes.md"
        );
    }
}
