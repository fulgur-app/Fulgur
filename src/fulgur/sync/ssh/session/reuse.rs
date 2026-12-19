use super::SshSession;
use crate::fulgur::sync::ssh::error::{SftpProblem, SshError};

/// libssh2 session error recorded when the SFTP server answered a request with a failure status.
const LIBSSH2_ERROR_SFTP_PROTOCOL: i32 = -31;

impl SshSession {
    /// Report whether the session can go back to the pool after an operation on it failed.
    ///
    /// ### Arguments
    /// - `error`: The error the operation returned.
    ///
    /// ### Returns
    /// - `true`: The session is still usable.
    /// - `false`: The session may be broken and must be discarded.
    #[must_use]
    pub fn is_reusable_after(&self, error: &SshError) -> bool {
        is_local_refusal(error)
            || is_server_status(ssh2::Error::last_session_error(&self.session).as_ref())
    }
}

/// Report whether an error was decided by Fulgur without a failing request.
///
/// ### Arguments
/// - `error`: The error an operation returned.
///
/// ### Returns
/// - `true`: The operation stopped on its own, every request it sent succeeded.
/// - `false`: The error may come from a failed request.
fn is_local_refusal(error: &SshError) -> bool {
    matches!(
        error,
        SshError::Cancelled
            | SshError::SftpError(
                SftpProblem::NotRegularFile { .. }
                    | SftpProblem::TooLarge { .. }
                    | SftpProblem::HomeNotUtf8 { .. }
            )
    )
}

/// Report whether the last libssh2 error of a session is an SFTP status reply.
///
/// ### Arguments
/// - `last_error`: The last error libssh2 recorded on the session.
///
/// ### Returns
/// - `true`: The server answered the failed request, so the connection works.
/// - `false`: No error is recorded, or the request failed below the SFTP protocol.
fn is_server_status(last_error: Option<&ssh2::Error>) -> bool {
    last_error
        .is_some_and(|error| error.code() == ssh2::ErrorCode::Session(LIBSSH2_ERROR_SFTP_PROTOCOL))
}

#[cfg(test)]
mod tests {
    use super::{is_local_refusal, is_server_status};
    use crate::fulgur::sync::ssh::error::{ConnectionProblem, SftpProblem, SshError};

    /// Build an ssh2 error carrying a libssh2 session code.
    ///
    /// ### Arguments
    /// - `code`: The libssh2 session error code.
    ///
    /// ### Returns
    /// - `ssh2::Error`: The error.
    fn session_error(code: i32) -> ssh2::Error {
        ssh2::Error::from_errno(ssh2::ErrorCode::Session(code))
    }

    #[test]
    fn is_server_status_accepts_an_sftp_status_reply() {
        assert!(is_server_status(Some(&session_error(-31))));
    }

    #[test]
    fn is_server_status_rejects_transport_and_channel_failures() {
        for code in [-7, -9, -13, -26, -30, -43] {
            assert!(
                !is_server_status(Some(&session_error(code))),
                "code {code} breaks the session"
            );
        }
        assert!(!is_server_status(None));
    }

    #[test]
    fn is_local_refusal_accepts_errors_decided_without_a_request() {
        let path = "/srv/file".to_string();
        for error in [
            SshError::Cancelled,
            SshError::SftpError(SftpProblem::NotRegularFile { path: path.clone() }),
            SshError::SftpError(SftpProblem::TooLarge {
                path: path.clone(),
                limit_mib: 1024,
            }),
            SshError::SftpError(SftpProblem::HomeNotUtf8 { path }),
        ] {
            assert!(is_local_refusal(&error), "{error} is a local refusal");
        }
    }

    #[test]
    fn is_local_refusal_rejects_errors_from_a_request() {
        let path = "/srv/file".to_string();
        let error = "failure".to_string();
        for error in [
            SshError::SftpError(SftpProblem::Open {
                path: path.clone(),
                error: error.clone(),
            }),
            SshError::SftpError(SftpProblem::Read { path, error }),
            SshError::ConnectionFailed(ConnectionProblem::AuthRequest("closed".to_string())),
        ] {
            assert!(!is_local_refusal(&error), "{error} may come from a request");
        }
    }
}
