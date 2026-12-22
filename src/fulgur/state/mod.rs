pub(crate) mod db;
mod operations;
mod persistence;
mod writer;

pub use db::{StateDb, import_legacy_json};
pub(crate) use operations::schedule_session_autosave;
pub use operations::{SnapshotKind, TabRestoreDecision, determine_tab_restore_strategy};
pub use persistence::{
    DeviceKeyPins, DeviceKeyStatus, MAX_REMOTE_HISTORY_ENTRIES, RemoteHistory,
    SerializedRemoteSpec, SerializedWindowBounds, TabContent, TabState, UnacknowledgedShares,
    WindowState, WindowsState, file_modified_system_time, get_file_modified_time, is_file_newer,
};
pub use writer::{SaveReceipt, StateWriter};
