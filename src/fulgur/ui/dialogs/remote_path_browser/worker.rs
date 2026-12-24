use crate::fulgur::sync::ssh::{
    self,
    auth::NoPrompt,
    pool::{PooledSession, SessionAttempt, retry_once_on_reused_session},
    sftp::{RemoteDirectory, RemoteDirectoryListing},
    url::RemoteSpec,
};
use futures::channel::oneshot;
use std::sync::mpsc;

use super::{RemotePathBrowserConnection, paths::parse_remote_browser_input};

/// Background-worker request for one remote browser listing.
pub(super) struct BrowserListRequest {
    pub(super) raw_input: String,
    pub(super) response_tx: oneshot::Sender<Result<RemoteDirectoryListing, String>>,
}

/// The last folder read by a browser worker.
struct CachedDirectory {
    /// Folder named by the input, which may differ from the one read when it does not exist.
    requested: String,
    contents: RemoteDirectory,
}

/// List the entries for one browser input value, reading the folder only when it changed.
///
/// ### Arguments
/// - `cache`: The last folder read, replaced when the input names another one and emptied
///   when the read fails.
/// - `raw_input`: Path string from the browser input.
/// - `read_directory`: Reads the folder with the given path.
///
/// ### Returns
/// - `Ok(RemoteDirectoryListing)`: Entries matching the current prefix filter.
/// - `Err(String)`: The folder had to be read and `read_directory` failed.
fn list_entries_for_input(
    cache: &mut Option<CachedDirectory>,
    raw_input: &str,
    read_directory: impl FnOnce(&str) -> Result<RemoteDirectory, String>,
) -> Result<RemoteDirectoryListing, String> {
    let (directory, filter) = parse_remote_browser_input(raw_input);
    let current = match cache.take() {
        Some(cached) if cached.requested == directory => cached,
        _ => CachedDirectory {
            contents: read_directory(&directory)?,
            requested: directory,
        },
    };
    Ok(cache.insert(current).contents.listing(&filter))
}

/// Read a remote folder, or its closest existing parent, over a pooled session.
///
/// ### Arguments
/// - `connection`: Remote connection + credential-cache + session-pool context.
/// - `directory`: Folder named by the browser input.
///
/// ### Returns
/// - `Ok(RemoteDirectory)`: Every entry of the folder.
/// - `Err(String)`: If credentials are missing or the remote read failed.
fn read_directory_over_ssh(
    connection: &RemotePathBrowserConnection,
    directory: &str,
) -> Result<RemoteDirectory, String> {
    retry_once_on_reused_session(
        || match checkout_browser_session(connection, directory) {
            Ok(pooled) => pooled
                .run(|session| {
                    ssh::sftp::closest_existing_remote_directory(session, directory)
                        .and_then(|parent| ssh::sftp::read_remote_directory(session, &parent))
                })
                .map_err(|e| e.user_message()),
            Err(error) => SessionAttempt::checkout_failed(error),
        },
        || true,
    )
}

/// Check out an SSH session for one browser listing call.
///
/// ### Arguments
/// - `connection`: Remote host + credential-cache + session-pool metadata.
/// - `directory`: Current directory context used to seed the remote spec.
///
/// ### Returns
/// - `Ok(PooledSession)`: Pool-managed session ready for SFTP listings.
/// - `Err(String)`: Credentials are missing or SSH connection failed.
fn checkout_browser_session(
    connection: &RemotePathBrowserConnection,
    directory: &str,
) -> Result<PooledSession, String> {
    let cached_auth = connection
        .ssh_session_cache
        .lock()
        .get(&connection.credential_key)
        .cloned()
        .ok_or_else(|| {
            "SSH credentials are no longer available. Re-open the remote URL.".to_string()
        })?;

    let spec = RemoteSpec {
        host: connection.host.clone(),
        port: connection.port,
        user: Some(connection.user.clone()),
        path: directory.to_string(),
        password_in_url: None,
    };

    connection
        .ssh_session_pool
        .checkout_or_connect(
            &spec,
            &connection.user,
            Some(&cached_auth),
            |_, _, _| ssh::HostKeyDecision::Reject,
            &mut NoPrompt,
        )
        .map(|(session, _)| session)
        .map_err(|e| e.user_message())
}

/// Spawn a browser worker thread that pulls a session from the global pool per folder read.
///
/// ### Arguments
/// - `connection`: Remote connection + credential-cache + session-pool metadata.
///
/// ### Returns
/// - `mpsc::Sender<BrowserListRequest>`: Request channel for asynchronous listing jobs.
pub(super) fn spawn_browser_worker(
    connection: RemotePathBrowserConnection,
) -> mpsc::Sender<BrowserListRequest> {
    let (request_tx, request_rx) = mpsc::channel::<BrowserListRequest>();
    std::thread::spawn(move || {
        let mut cache = None;
        while let Ok(request) = request_rx.recv() {
            let mut latest_request = request;
            while let Ok(next) = request_rx.try_recv() {
                let _ = latest_request.response_tx.send(Err(
                    "Remote browser request superseded by newer input".to_string(),
                ));
                latest_request = next;
            }

            let result =
                list_entries_for_input(&mut cache, &latest_request.raw_input, |directory| {
                    read_directory_over_ssh(&connection, directory)
                });
            let _ = latest_request.response_tx.send(result);
        }
    });
    request_tx
}

#[cfg(test)]
mod tests {
    use super::{CachedDirectory, list_entries_for_input};
    use crate::fulgur::sync::ssh::sftp::{RemoteDirectory, RemoteDirectoryEntry};

    /// Remote stand-in that records which folders are read.
    #[derive(Default)]
    struct FakeRemote {
        cache: Option<CachedDirectory>,
        reads: Vec<String>,
    }

    impl FakeRemote {
        fn list(&mut self, raw_input: &str) -> Vec<String> {
            let reads = &mut self.reads;
            list_entries_for_input(&mut self.cache, raw_input, |directory| {
                reads.push(directory.to_string());
                Ok(RemoteDirectory::from_entries(
                    ["syslog", "auth.log", "System"].map(|name| RemoteDirectoryEntry {
                        name: name.to_string(),
                        is_dir: false,
                        full_path: format!("{directory}/{name}"),
                    }),
                ))
            })
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.full_path)
            .collect()
        }
    }

    #[test]
    fn test_filter_changes_read_the_folder_once() {
        let mut remote = FakeRemote::default();
        assert_eq!(remote.list("/var/log/").len(), 3);
        assert_eq!(
            remote.list("/var/log/sys"),
            ["/var/log/syslog", "/var/log/System"]
        );
        assert_eq!(remote.list("/var/log/a"), ["/var/log/auth.log"]);
        assert_eq!(remote.list("/var/log/").len(), 3);
        assert_eq!(remote.reads, ["/var/log"]);
    }

    #[test]
    fn test_folder_changes_read_again() {
        let mut remote = FakeRemote::default();
        remote.list("/var/log/sys");
        assert_eq!(remote.list("/etc/a"), ["/etc/auth.log"]);
        remote.list("/var/log/sys");
        assert_eq!(remote.reads, ["/var/log", "/etc", "/var/log"]);
    }

    #[test]
    fn test_failed_read_is_reported_and_not_cached() {
        let mut remote = FakeRemote::default();
        remote.list("/var/log/");
        let error = list_entries_for_input(&mut remote.cache, "/root/", |_| {
            Err("permission denied".to_string())
        })
        .unwrap_err();
        assert_eq!(error, "permission denied");
        assert_eq!(remote.list("/root/a"), ["/root/auth.log"]);
        assert_eq!(remote.reads, ["/var/log", "/root"]);
    }
}
