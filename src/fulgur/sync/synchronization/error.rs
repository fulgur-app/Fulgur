use crate::fulgur::i18n::ts;
use gpui_kit::SharedString;
use std::fmt;

/// Tell whether an HTTP status means the server refused the credentials
///
/// ### Arguments
/// - `status`: The HTTP status code of the response
///
/// ### Returns
/// - `true`: The status is 401 or 403
/// - `false`: Any other status
#[must_use]
pub fn is_authentication_rejection(status: u16) -> bool {
    status == 401 || status == 403
}

/// Handle ureq errors and convert them to `SynchronizationError` with appropriate logging
///
/// ### Arguments
/// - `error`: The ureq error to handle
/// - `context`: Human-readable context for logging (e.g., "Failed to get devices")
///
/// ### Returns
/// - `SynchronizationError`: The mapped synchronization error
#[must_use]
pub fn handle_ureq_error(error: ureq::Error, context: &str) -> SynchronizationError {
    match error {
        ureq::Error::StatusCode(code) => {
            log::error!("{context}: HTTP status {code}");
            if is_authentication_rejection(code) {
                SynchronizationError::AuthenticationFailed
            } else if code == 400 {
                SynchronizationError::BadRequest
            } else if code == 413 {
                SynchronizationError::ContentTooLarge {
                    file_size: 0,
                    max_size: 0,
                }
            } else {
                SynchronizationError::ServerError(code)
            }
        }
        ureq::Error::Io(io_error) => {
            log::error!("{context} (IO): {io_error}");
            match io_error.kind() {
                std::io::ErrorKind::TimedOut => SynchronizationError::Timeout(io_error.to_string()),
                std::io::ErrorKind::ConnectionRefused
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::NetworkUnreachable
                | std::io::ErrorKind::NetworkDown
                | std::io::ErrorKind::HostUnreachable
                | std::io::ErrorKind::NotConnected => SynchronizationError::ConnectionFailed,
                std::io::ErrorKind::AddrNotAvailable => SynchronizationError::HostNotFound,
                _ => SynchronizationError::Other(io_error.to_string()),
            }
        }
        ureq::Error::ConnectionFailed => {
            log::error!("{context}: Connection failed");
            SynchronizationError::ConnectionFailed
        }
        ureq::Error::HostNotFound => {
            log::error!("{context}: Host not found");
            SynchronizationError::HostNotFound
        }
        ureq::Error::Timeout(timeout) => {
            log::error!("{context}: Timeout ({timeout})");
            SynchronizationError::Timeout(timeout.to_string())
        }
        e => {
            log::error!("{context}: {e}");
            SynchronizationError::Other(e.to_string())
        }
    }
}

#[derive(Debug, Clone)]
pub enum SynchronizationError {
    AuthenticationFailed,
    BadRequest,
    CompressionFailed,
    ConnectionFailed,
    ContentMissing,
    ContentTooLarge { file_size: usize, max_size: usize },
    ContentTooCompressible { file_size: usize, max_size: usize },
    DeviceIdsMissing,
    DeviceKeyMissing,
    EmailMissing,
    EncryptionFailed,
    FileNameMissing,
    HostNotFound,
    InvalidPublicKey(String),
    InvalidResponse(String),
    KeychainUnavailable(String),
    MissingEncryptionKey,
    MissingPublicKey(String),
    MissingExpirationDate,
    Other(String),
    ServerError(u16),
    ServerTooOld { required: &'static str },
    ServerUrlMissing,
    ShareTooLarge { limit_bytes: u64 },
    Timeout(String),
}

impl fmt::Display for SynchronizationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SynchronizationError::AuthenticationFailed => write!(f, "Authentication failed"),
            SynchronizationError::BadRequest => write!(f, "Bad request"),
            SynchronizationError::CompressionFailed => write!(f, "Compression failed"),
            SynchronizationError::ConnectionFailed => write!(f, "Cannot connect to sync server"),
            SynchronizationError::ContentMissing => write!(f, "Content is missing"),
            SynchronizationError::ContentTooLarge {
                file_size: 0,
                max_size: 0,
            } => write!(f, "File is too large to share (rejected by server)"),
            SynchronizationError::ContentTooLarge {
                file_size,
                max_size,
            } => write!(
                f,
                "File is too large to share ({} KB, max {} KB)",
                file_size / 1024,
                max_size / 1024
            ),
            SynchronizationError::ContentTooCompressible {
                file_size,
                max_size,
            } => write!(
                f,
                "File is too repetitive to share ({} KB): it compresses so well that receivers only accept {} KB of it",
                file_size / 1024,
                max_size / 1024
            ),
            SynchronizationError::DeviceIdsMissing => write!(f, "Device IDs are missing"),
            SynchronizationError::DeviceKeyMissing => write!(f, "Key is missing"),
            SynchronizationError::EmailMissing => write!(f, "Email is missing"),
            SynchronizationError::EncryptionFailed => write!(f, "Encryption failed"),
            SynchronizationError::FileNameMissing => write!(f, "File name is missing"),
            SynchronizationError::HostNotFound => write!(f, "Host not found"),
            SynchronizationError::InvalidPublicKey(name) => {
                write!(f, "Invalid public key for device: {name}")
            }
            SynchronizationError::InvalidResponse(e) | SynchronizationError::Other(e) => {
                write!(f, "{e}")
            }
            SynchronizationError::KeychainUnavailable(e) => {
                write!(f, "Cannot read the device key from the keychain: {e}")
            }
            SynchronizationError::MissingEncryptionKey => write!(f, "Missing encryption key"),
            SynchronizationError::MissingExpirationDate => write!(f, "Missing expiration date"),
            SynchronizationError::MissingPublicKey(e) => {
                write!(f, "Missing public key for device: {e}")
            }
            SynchronizationError::ServerError(e) => write!(f, "{e}"),
            SynchronizationError::ServerTooOld { required } => write!(
                f,
                "Server is too old: Fulgurant {required} or newer is required"
            ),
            SynchronizationError::ServerUrlMissing => write!(f, "Server URL is missing"),
            SynchronizationError::ShareTooLarge { limit_bytes } => write!(
                f,
                "Shared file exceeds the {} KB download limit",
                limit_bytes / 1024
            ),
            SynchronizationError::Timeout(timeout) => write!(f, "Timeout: {timeout}"),
        }
    }
}

impl SynchronizationError {
    /// Describe the error to the user in the active language.
    ///
    /// ### Description
    /// `Display` stays English for the logs; this is the text notifications and
    /// sheets show. Details coming from the server or the network stack are
    /// passed through untranslated.
    ///
    /// ### Returns
    /// - `String`: The translated, user-facing message
    #[must_use]
    pub fn user_message(&self) -> String {
        let message = match self {
            SynchronizationError::AuthenticationFailed => ts!("error.sync.authentication_failed"),
            SynchronizationError::BadRequest => ts!("error.sync.bad_request"),
            SynchronizationError::CompressionFailed => ts!("error.sync.compression_failed"),
            SynchronizationError::ConnectionFailed => ts!("error.sync.connection_failed"),
            SynchronizationError::ContentMissing => ts!("error.sync.content_missing"),
            SynchronizationError::ContentTooLarge {
                file_size: 0,
                max_size: 0,
            } => ts!("error.sync.content_too_large_server"),
            SynchronizationError::ContentTooLarge {
                file_size,
                max_size,
            } => ts!(
                "error.sync.content_too_large",
                size = file_size / 1024,
                max = max_size / 1024
            ),
            SynchronizationError::ContentTooCompressible {
                file_size,
                max_size,
            } => ts!(
                "error.sync.content_too_compressible",
                size = file_size / 1024,
                max = max_size / 1024
            ),
            SynchronizationError::DeviceIdsMissing => ts!("error.sync.device_ids_missing"),
            SynchronizationError::DeviceKeyMissing => ts!("error.sync.device_key_missing"),
            SynchronizationError::EmailMissing => ts!("error.sync.email_missing"),
            SynchronizationError::EncryptionFailed => ts!("error.sync.encryption_failed"),
            SynchronizationError::FileNameMissing => ts!("error.sync.file_name_missing"),
            SynchronizationError::HostNotFound => ts!("error.sync.host_not_found"),
            SynchronizationError::InvalidPublicKey(name) => {
                ts!("error.sync.invalid_public_key", device = name)
            }
            SynchronizationError::InvalidResponse(detail) | SynchronizationError::Other(detail) => {
                return detail.clone();
            }
            SynchronizationError::KeychainUnavailable(detail) => {
                ts!("error.sync.keychain_unavailable", error = detail)
            }
            SynchronizationError::MissingEncryptionKey => ts!("error.sync.missing_encryption_key"),
            SynchronizationError::MissingExpirationDate => {
                ts!("error.sync.missing_expiration_date")
            }
            SynchronizationError::MissingPublicKey(name) => {
                ts!("error.sync.missing_public_key", device = name)
            }
            SynchronizationError::ServerError(code) => ts!("error.sync.server_error", code = code),
            SynchronizationError::ServerTooOld { required } => {
                ts!("error.sync.server_too_old", required = required)
            }
            SynchronizationError::ServerUrlMissing => ts!("error.sync.server_url_missing"),
            SynchronizationError::ShareTooLarge { limit_bytes } => {
                ts!("error.sync.share_too_large", limit = limit_bytes / 1024)
            }
            SynchronizationError::Timeout(detail) => ts!("error.sync.timeout", error = detail),
        };
        message.to_string()
    }

    /// Tell whether the same request is worth retrying later unchanged.
    ///
    /// ### Returns
    /// - `true`: The failure is transient; retry with backoff.
    /// - `false`: The failure is permanent until the user changes something.
    #[must_use]
    pub fn is_transient(&self) -> bool {
        match self {
            SynchronizationError::AuthenticationFailed
            | SynchronizationError::BadRequest
            | SynchronizationError::CompressionFailed
            | SynchronizationError::ContentMissing
            | SynchronizationError::ContentTooLarge { .. }
            | SynchronizationError::ContentTooCompressible { .. }
            | SynchronizationError::DeviceIdsMissing
            | SynchronizationError::DeviceKeyMissing
            | SynchronizationError::EmailMissing
            | SynchronizationError::EncryptionFailed
            | SynchronizationError::FileNameMissing
            | SynchronizationError::InvalidPublicKey(_)
            | SynchronizationError::InvalidResponse(_)
            | SynchronizationError::MissingEncryptionKey
            | SynchronizationError::MissingPublicKey(_)
            | SynchronizationError::MissingExpirationDate
            | SynchronizationError::ServerTooOld { .. }
            | SynchronizationError::ServerUrlMissing
            | SynchronizationError::ShareTooLarge { .. } => false,
            SynchronizationError::ServerError(code) => !is_permanent_client_error(*code),
            SynchronizationError::ConnectionFailed
            | SynchronizationError::HostNotFound
            | SynchronizationError::KeychainUnavailable(_)
            | SynchronizationError::Other(_)
            | SynchronizationError::Timeout(_) => true,
        }
    }
}

/// Tell whether an HTTP status is a client error that a retry cannot fix
///
/// ### Arguments
/// - `status`: The HTTP status code of the response
///
/// ### Returns
/// - `true`: The status is a 4xx other than 408 (Request Timeout) and 429 (Too Many Requests)
/// - `false`: Any other status
fn is_permanent_client_error(status: u16) -> bool {
    (400..500).contains(&status) && status != 408 && status != 429
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SynchronizationStatus {
    Connected,
    Connecting,
    Disconnected,
    AuthenticationFailed,
    ConnectionFailed,
    Other,
    NotActivated,
}

impl SynchronizationStatus {
    /// Convert the error to a synchronization status
    ///
    /// ### Arguments
    /// - `error`: The error
    ///
    /// ### Returns
    /// - `SynchronizationStatus`: The synchronization status
    #[must_use]
    pub fn from_error(error: &SynchronizationError) -> SynchronizationStatus {
        match error {
            SynchronizationError::AuthenticationFailed => {
                SynchronizationStatus::AuthenticationFailed
            }
            SynchronizationError::HostNotFound
            | SynchronizationError::ConnectionFailed
            | SynchronizationError::Timeout(_) => SynchronizationStatus::ConnectionFailed,
            _ => SynchronizationStatus::Other,
        }
    }

    /// Check if the synchronization status is connected
    ///
    /// ### Returns
    /// - `true` if the synchronization status is connected, `false` otherwise
    #[must_use]
    pub fn is_connected(&self) -> bool {
        match self {
            SynchronizationStatus::Connected => true,
            SynchronizationStatus::Connecting
            | SynchronizationStatus::Disconnected
            | SynchronizationStatus::AuthenticationFailed
            | SynchronizationStatus::ConnectionFailed
            | SynchronizationStatus::Other
            | SynchronizationStatus::NotActivated => false,
        }
    }

    /// Return a short label for display in tooltips and status pills
    ///
    /// ### Returns
    /// - `SharedString`: "Connected", "Connecting", "Disconnected", "Inactive" or
    ///   "Error", in the active language
    #[must_use]
    pub fn label(self) -> SharedString {
        match self {
            SynchronizationStatus::Connected => ts!("sync_status.connected"),
            SynchronizationStatus::Connecting => ts!("sync_status.connecting"),
            SynchronizationStatus::Disconnected => ts!("sync_status.disconnected"),
            SynchronizationStatus::NotActivated => ts!("sync_status.inactive"),
            SynchronizationStatus::AuthenticationFailed
            | SynchronizationStatus::ConnectionFailed
            | SynchronizationStatus::Other => ts!("sync_status.error"),
        }
    }
}
