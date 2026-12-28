mod begin;
mod bootstrap;
mod error;
mod limits;
mod outcome;
mod ping;
mod shared_files;
mod version;

pub use begin::{
    BeginOutcome, InitialSyncOutcome, initial_synchronization, list_pending_share_ids,
    queue_pending_shares,
};
pub use bootstrap::{begin_synchronization, set_sync_server_connection_status};
pub use error::{
    SynchronizationError, SynchronizationStatus, handle_ureq_error, is_authentication_rejection,
};
pub use limits::{
    MAX_HTTP_DEVICES_RESPONSE_BYTES, MAX_HTTP_SMALL_RESPONSE_BYTES, SHARE_STALL_TIMEOUT,
    max_http_single_share_response_bytes, resolve_server_max_file_size, share_transfer_timeout,
    store_server_max_file_size,
};
pub use outcome::{
    apply_initial_sync_outcome, record_fulgurant_version, record_server_min_fulgur_version,
};
pub use ping::{perform_ping_with_progress, ping_server};
pub use version::{
    FULGURANT_VERSION_HEADER, FULGURANT_VERSION_WITHOUT_HEADER,
    MIN_SUPPORTED_FULGURANT_VERSION_DISPLAY, RECOMMENDED_FULGURANT_VERSION, VersionCompatibility,
    compare_required_version, server_meets_minimum_version,
};
