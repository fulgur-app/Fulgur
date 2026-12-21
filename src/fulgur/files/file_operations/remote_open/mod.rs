use super::remote_types::{RemoteOpenTaskParams, RemoteReloadGuard};
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::tabs::{editor_tab::TabLocation, tab::TabId};
use crate::fulgur::{
    Fulgur,
    sync::ssh::url::{RemoteSpec, format_remote_history_url, format_remote_url},
    window_manager::WindowManager,
};
use gpui_kit::component::{WindowExt, notification::NotificationType};

mod resolve;
mod task;

impl Fulgur {
    /// Open a remote file from a parsed `RemoteSpec`.
    ///
    /// ### Arguments
    /// - `window`: The window to open the tab in
    /// - `cx`: The application context
    /// - `spec`: The parsed remote file specification
    pub fn do_open_remote_file(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        spec: RemoteSpec,
    ) {
        self.open_remote_file_in_new_tab(window, cx, spec, false);
    }

    /// Open a remote file from the URL submitted in the Open Remote File dialog.
    ///
    /// ### Arguments
    /// - `window`: The window to open the tab in
    /// - `cx`: The application context
    /// - `spec`: The parsed remote file specification
    pub fn open_remote_url_from_dialog(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        spec: RemoteSpec,
    ) {
        self.open_remote_file_in_new_tab(window, cx, spec, true);
    }

    /// Focus the tab already showing a remote location, or load it in a new tab.
    ///
    /// ### Arguments
    /// - `window`: The window to open the tab in
    /// - `cx`: The application context
    /// - `spec`: The parsed remote file specification
    /// - `record_in_history`: Whether the URL joins the remote history once opened
    fn open_remote_file_in_new_tab(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        spec: RemoteSpec,
        record_in_history: bool,
    ) {
        self.open_remote_file_with_target(window, cx, spec, None, record_in_history);
    }

    /// Bring forward a remote file that is already open instead of opening it twice.
    ///
    /// A tab of this window is focused. A tab of another window is reported with a
    /// notification, like an already open local file.
    ///
    /// ### Arguments
    /// - `spec`: The remote location, with its user resolved
    /// - `window`: The window the open was requested in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The file is already open, in this window or another one
    /// - `false`: No window has the file open
    pub(super) fn reveal_open_remote_file(
        &mut self,
        spec: &RemoteSpec,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
    ) -> bool {
        if let Some(tab_index) = self.find_tab_by_remote_spec(spec, cx) {
            self.set_active_tab(tab_index, window, cx);
            return true;
        }
        let Some(existing_window_id) =
            cx.global::<WindowManager>()
                .find_window_with_remote_spec(spec, self.window_id, cx)
        else {
            return false;
        };
        let file_name = spec.file_name();
        let message = ts!("notification.file.already_open_elsewhere", name = file_name);
        window.push_notification((NotificationType::Info, message), cx);
        log::debug!(
            "Remote file {}:{} is already open in window {existing_window_id:?}",
            spec.host,
            spec.path
        );
        true
    }

    /// Start loading a remote file and apply the result either to a new tab or an existing tab.
    ///
    /// ### Arguments
    /// - `window`: The target window
    /// - `cx`: The application context
    /// - `spec`: The remote specification
    /// - `target_tab_id`: Existing tab to refresh, or `None` to open in a new tab
    /// - `record_in_history`: Whether the URL, completed with the resolved user,
    ///   joins the remote history once opened
    fn open_remote_file_with_target(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        spec: RemoteSpec,
        target_tab_id: Option<TabId>,
        record_in_history: bool,
    ) {
        let target_request_id = target_tab_id.map(|tab_id| {
            let request_id = self.next_remote_request_id;
            self.next_remote_request_id = self.next_remote_request_id.wrapping_add(1);
            self.latest_remote_open_request_by_tab
                .insert(tab_id, request_id);
            request_id
        });
        let target_reload_guard = target_tab_id.and_then(|tab_id| {
            self.tab_entity_of(tab_id, cx).and_then(|tab| {
                tab.read(cx).as_editor().and_then(|editor| {
                    let TabLocation::Remote(source) = &editor.location else {
                        return None;
                    };
                    Some(RemoteReloadGuard {
                        content_revision: editor.content_revision(cx),
                        source_url: format_remote_url(source),
                    })
                })
            })
        });

        self.with_resolved_remote_user(window, cx, spec, move |fulgur, spec, window, cx| {
            let history_url = record_in_history.then(|| format_remote_history_url(&spec));
            if target_tab_id.is_none() {
                if fulgur.reveal_open_remote_file(&spec, window, cx) {
                    if let Some(history_url) = history_url {
                        Self::record_remote_history_url(history_url, cx);
                    }
                    return;
                }
                fulgur.last_failed_remote_open_url = Some(format_remote_url(&spec));
            }
            fulgur.spawn_ssh_open_task(
                window,
                cx,
                RemoteOpenTaskParams {
                    spec,
                    target_tab_id,
                    target_request_id,
                    target_reload_guard: target_reload_guard.clone(),
                    history_url,
                },
            );
        });
    }

    /// Lazily reconnect and reload a restored remote tab when the user activates it.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    /// - `tab_id`: Stable tab id to refresh
    /// - `spec`: Remote location spec for the tab
    pub fn ensure_remote_tab_loaded(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut gpui_kit::Context<Self>,
        tab_id: TabId,
        spec: RemoteSpec,
    ) {
        self.open_remote_file_with_target(window, cx, spec, Some(tab_id), false);
    }
}
