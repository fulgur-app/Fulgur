use crate::fulgur::{
    Fulgur,
    editor_tab::TabLocation,
    files::file_operations::remote_types::RemoteReloadGuard,
    sync::ssh::{sftp::RemoteFileVersion, url::RemoteSpec},
    tab::Tab,
    ui::tabs::tab::TabId,
};
use gpui_kit::{Context, Entity};

/// Build the remote location shared by the restored tab and its delayed result.
///
/// ### Returns
/// - `RemoteSpec`: A deterministic remote file location for the test
pub(super) fn remote_spec() -> RemoteSpec {
    RemoteSpec {
        host: "example.com".to_string(),
        port: 22,
        user: Some("alice".to_string()),
        path: "/tmp/reconnect.txt".to_string(),
        password_in_url: None,
    }
}

/// Version the server reports for the file in these tests.
///
/// ### Returns
/// - `RemoteFileVersion`: A fixed version
pub(super) fn server_version() -> RemoteFileVersion {
    RemoteFileVersion {
        size: Some(14),
        mtime: Some(1_000),
    }
}

/// Turn the first tab into a clean restored remote tab awaiting its lazy reload.
///
/// ### Arguments
/// - `this`: The application under test
/// - `cx`: The application context
///
/// ### Returns
/// - `(Entity<Tab>, TabId, RemoteReloadGuard)`: The tab, its id and a guard matching its state
pub(super) fn restored_remote_tab(
    this: &mut Fulgur,
    cx: &mut Context<Fulgur>,
) -> (Entity<Tab>, TabId, RemoteReloadGuard) {
    let tab_entity = this.tabs.first().expect("expected an editor tab").clone();
    let (tab_id, content_revision) = tab_entity.update(cx, |tab, cx| {
        let editor = tab.as_editor_mut().expect("expected an editor tab");
        editor.location = TabLocation::Remote(remote_spec());
        editor.set_original_content_from_str("");
        editor.modified = false;
        editor.mark_awaiting_content(cx);
        (editor.id, editor.content_revision(cx))
    });
    let guard = RemoteReloadGuard {
        content_revision,
        source_url: crate::fulgur::sync::ssh::url::format_remote_url(&remote_spec()),
    };
    (tab_entity, tab_id, guard)
}

/// Point a tab at a port nothing listens on, so that a read it starts fails at once
/// instead of reaching the network.
///
/// ### Arguments
/// - `tab_entity`: The tab to update
/// - `cx`: The application context
pub(super) fn point_at_unreachable_host(tab_entity: &Entity<Tab>, cx: &mut Context<Fulgur>) {
    tab_entity.update(cx, |tab, _cx| {
        let editor = tab.as_editor_mut().expect("expected an editor tab");
        editor.location = TabLocation::Remote(RemoteSpec {
            host: "127.0.0.1".to_string(),
            port: 1,
            ..remote_spec()
        });
    });
}
