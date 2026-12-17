use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::fmt;

/// Why an SFTP operation on the remote host failed.
///
/// Remote paths and library error texts are kept as untranslated details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SftpProblem {
    /// The SFTP subsystem could not be started; holds the library message.
    Subsystem(String),
    /// The remote home directory could not be resolved.
    ResolveHome(String),
    /// The remote home directory is not valid UTF-8.
    HomeNotUtf8 { path: String },
    /// The attributes of a remote path could not be read.
    Inspect { path: String, error: String },
    /// A remote directory could not be listed.
    ListDirectory { path: String, error: String },
    /// A remote file could not be opened.
    Open { path: String, error: String },
    /// A remote file could not be read.
    Read { path: String, error: String },
    /// A remote path is a device, FIFO or socket.
    NotRegularFile { path: String },
    /// A remote file is larger than the remote file limit.
    TooLarge { path: String, limit_mib: u64 },
    /// A remote file could not be written.
    Write { path: String, error: String },
    /// Neither the temp file nor the direct write fallback could be created.
    TempAndDirectWrite {
        temp_path: String,
        temp_error: String,
        path: String,
        error: String,
    },
    /// A written temp file could not be moved over the destination.
    Replace { path: String, error: String },
}

impl fmt::Display for SftpProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SftpProblem::Subsystem(error) => write!(f, "{error}"),
            SftpProblem::ResolveHome(error) => {
                write!(f, "Cannot resolve the remote home directory: {error}")
            }
            SftpProblem::HomeNotUtf8 { path } => {
                write!(f, "Remote home directory {path} is not valid UTF-8")
            }
            SftpProblem::Inspect { path, error } => write!(f, "Cannot inspect {path}: {error}"),
            SftpProblem::ListDirectory { path, error } => {
                write!(f, "Cannot list directory {path}: {error}")
            }
            SftpProblem::Open { path, error } => write!(f, "Cannot open {path}: {error}"),
            SftpProblem::Read { path, error } => write!(f, "Read error on {path}: {error}"),
            SftpProblem::NotRegularFile { path } => write!(
                f,
                "Cannot open {path}: not a regular file (device, FIFO or socket)"
            ),
            SftpProblem::TooLarge { path, limit_mib } => write!(
                f,
                "Cannot open {path}: larger than the {limit_mib} MiB remote file limit"
            ),
            SftpProblem::Write { path, error } => write!(f, "Write error on {path}: {error}"),
            SftpProblem::TempAndDirectWrite {
                temp_path,
                temp_error,
                path,
                error,
            } => write!(
                f,
                "Cannot create temp file {temp_path}: {temp_error}; \
                 direct write to {path} failed: {error}"
            ),
            SftpProblem::Replace { path, error } => write!(f, "Cannot replace {path}: {error}"),
        }
    }
}

impl SftpProblem {
    /// Describe the problem to the user in the active language.
    ///
    /// ### Returns
    /// - `SharedString`: The translated description, with paths and library errors left as is
    #[must_use]
    pub fn user_message(&self) -> SharedString {
        match self {
            SftpProblem::Subsystem(error) => SharedString::from(error.clone()),
            SftpProblem::ResolveHome(error) => {
                ts!("error.ssh.sftp_problem.resolve_home", error = error)
            }
            SftpProblem::HomeNotUtf8 { path } => {
                ts!("error.ssh.sftp_problem.home_not_utf8", path = path)
            }
            SftpProblem::Inspect { path, error } => {
                ts!("error.ssh.sftp_problem.inspect", path = path, error = error)
            }
            SftpProblem::ListDirectory { path, error } => ts!(
                "error.ssh.sftp_problem.list_directory",
                path = path,
                error = error
            ),
            SftpProblem::Open { path, error } => {
                ts!("error.ssh.sftp_problem.open", path = path, error = error)
            }
            SftpProblem::Read { path, error } => {
                ts!("error.ssh.sftp_problem.read", path = path, error = error)
            }
            SftpProblem::NotRegularFile { path } => {
                ts!("error.ssh.sftp_problem.not_regular_file", path = path)
            }
            SftpProblem::TooLarge { path, limit_mib } => ts!(
                "error.ssh.sftp_problem.too_large",
                path = path,
                limit = limit_mib
            ),
            SftpProblem::Write { path, error } => {
                ts!("error.ssh.sftp_problem.write", path = path, error = error)
            }
            SftpProblem::TempAndDirectWrite {
                temp_path,
                temp_error,
                path,
                error,
            } => ts!(
                "error.ssh.sftp_problem.temp_and_direct_write",
                temp_path = temp_path,
                temp_error = temp_error,
                path = path,
                error = error
            ),
            SftpProblem::Replace { path, error } => {
                ts!("error.ssh.sftp_problem.replace", path = path, error = error)
            }
        }
    }
}
