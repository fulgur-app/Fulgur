use super::super::{
    encoding::decode_text_file,
    notices::large_file_notice,
    remote_types::{RemoteBrowseResult, RemoteFileResult, RemoteOpenResult},
};
use crate::fulgur::i18n::ts;
use crate::fulgur::ui::tabs::editor_tab::LARGE_FILE_THRESHOLD_BYTES;
use crate::fulgur::{
    Fulgur,
    shared_state::AppNotification,
    sync::ssh::{self, url::RemoteSpec},
};
use futures::channel::mpsc::UnboundedSender;
use gpui_kit::component::notification::NotificationType;

impl Fulgur {
    /// Decode the bytes of a remote file into an open result, refusing binary content.
    ///
    /// ### Arguments
    /// - `spec`: Location the bytes were read from.
    /// - `bytes`: Raw remote file contents.
    /// - `version`: Version of the file the bytes were read from.
    ///
    /// ### Returns
    /// - `RemoteOpenResult::File`: The decoded text file.
    /// - `RemoteOpenResult::Binary`: The bytes look binary and were not decoded.
    fn remote_file_open_result(
        spec: &RemoteSpec,
        bytes: Vec<u8>,
        version: ssh::sftp::RemoteFileVersion,
    ) -> RemoteOpenResult {
        match decode_text_file(bytes) {
            Some(decoded) => RemoteOpenResult::File(RemoteFileResult {
                spec: spec.clone(),
                file_size: decoded.byte_len,
                content: decoded.content,
                encoding: decoded.encoding,
                line_ending: decoded.line_ending,
                lossy: decoded.lossy,
                version: Some(version),
            }),
            None => RemoteOpenResult::Binary(spec.clone()),
        }
    }

    /// Read a remote file into an open result, announcing it first when it is large.
    ///
    /// ### Arguments
    /// - `session`: Established SSH session with SFTP subsystem.
    /// - `spec`: Location of the file.
    /// - `remote_path`: Path to read, `spec.path` or its resolved form.
    /// - `notification_tx`: App notification channel used for the large-file notice.
    ///
    /// ### Errors
    /// - Returns an `SshError` when the file is refused or cannot be read.
    ///
    /// ### Returns
    /// - `Ok(RemoteOpenResult::File)`: The decoded text file.
    /// - `Ok(RemoteOpenResult::Binary)`: The file contents look binary.
    /// - `Err(SshError)`: The path is not a regular file, is too large, or failed to read.
    pub(super) fn read_remote_file_open_result(
        session: &ssh::session::SshSession,
        spec: &RemoteSpec,
        remote_path: &str,
        notification_tx: &UnboundedSender<AppNotification>,
    ) -> Result<RemoteOpenResult, ssh::error::SshError> {
        let (bytes, version) =
            ssh::sftp::read_remote_file(session, remote_path, |reported_size| {
                if reported_size > LARGE_FILE_THRESHOLD_BYTES {
                    let file_name = remote_path.rsplit('/').next().unwrap_or(remote_path);
                    let notice = AppNotification::foreground(
                        NotificationType::Info,
                        large_file_notice(file_name),
                    );
                    if notification_tx.unbounded_send(notice).is_err() {
                        log::debug!("Notification channel closed, dropping the large-file notice");
                    }
                }
            })?;
        Ok(Self::remote_file_open_result(spec, bytes, version))
    }

    /// Resolve a remote open request into either file contents or a browse fallback.
    ///
    /// ### Arguments
    /// - `session`: Established SSH session with SFTP subsystem.
    /// - `spec`: Requested remote location.
    /// - `notification_tx`: App notification channel used for the large-file notice.
    ///
    /// ### Errors
    /// - Returns an `SshError` when classification, listing or reading fails, or when the
    ///   target is a device, a FIFO or a socket.
    ///
    /// ### Returns
    /// - `Ok(RemoteOpenResult::File)`: Target is a readable file.
    /// - `Ok(RemoteOpenResult::Binary)`: Target is a file whose contents look binary.
    /// - `Ok(RemoteOpenResult::Browse)`: Target is a directory or missing path.
    /// - `Err(SshError)`: Remote classification or I/O failure, or a non-regular file.
    pub(super) fn resolve_remote_open_result(
        session: &ssh::session::SshSession,
        spec: &RemoteSpec,
        notification_tx: &UnboundedSender<AppNotification>,
    ) -> Result<RemoteOpenResult, ssh::error::SshError> {
        use ssh::sftp::{
            RemotePathKind, classify_remote_path, closest_existing_remote_directory,
            not_regular_file_error, resolve_home_relative_path,
        };

        let path = resolve_home_relative_path(session, &spec.path)?;
        match classify_remote_path(session, &path)? {
            RemotePathKind::File => {
                Self::read_remote_file_open_result(session, spec, &path, notification_tx)
            }
            RemotePathKind::Other => Err(not_regular_file_error(&path)),
            RemotePathKind::Directory => {
                Self::build_remote_browse_result(session, spec, &path, None)
            }
            RemotePathKind::Missing => {
                let fallback_directory = closest_existing_remote_directory(session, &path)?;
                let notice = Some(
                    ts!(
                        "notification.remote.missing_path",
                        path = spec.path,
                        directory = fallback_directory
                    )
                    .to_string(),
                );
                Self::build_remote_browse_result(session, spec, &fallback_directory, notice)
            }
        }
    }

    /// Build remote browser entries for a directory fallback dialog.
    ///
    /// ### Arguments
    /// - `session`: Established SSH session with SFTP subsystem.
    /// - `base_spec`: Original open request spec.
    /// - `directory_path`: Directory path to list.
    /// - `notice`: Optional informational message for the UI.
    ///
    /// ### Returns
    /// - `Ok(RemoteOpenResult::Browse)`: Browser payload with directory entries.
    /// - `Err(SshError)`: Directory listing failed.
    fn build_remote_browse_result(
        session: &ssh::session::SshSession,
        base_spec: &RemoteSpec,
        directory_path: &str,
        notice: Option<String>,
    ) -> Result<RemoteOpenResult, ssh::error::SshError> {
        let directory = if directory_path.trim().is_empty() {
            ssh::REMOTE_ROOT_PATH.to_string()
        } else {
            directory_path.to_string()
        };
        let mut directory_spec = base_spec.clone();
        directory_spec.path.clone_from(&directory);

        let mut listing = ssh::sftp::read_remote_directory(session, &directory)?.listing("");
        if directory != ssh::REMOTE_ROOT_PATH {
            let parent = ssh::sftp::parent_remote_path(&directory);
            listing.entries.insert(
                0,
                ssh::sftp::RemoteDirectoryEntry {
                    name: "..".to_string(),
                    is_dir: true,
                    full_path: parent,
                },
            );
        }

        Ok(RemoteOpenResult::Browse(RemoteBrowseResult {
            directory_spec,
            listing,
            notice,
        }))
    }
}
