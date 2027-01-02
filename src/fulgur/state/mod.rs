pub(crate) mod db;
mod launch_claim;
mod operations;
mod persistence;
mod writer;

pub use db::{SessionLock, StateDb, import_legacy_json};
pub use launch_claim::LaunchClaim;
pub(crate) use operations::schedule_session_autosave;
pub use operations::{
    RecoveredFileStatus, SnapshotKind, TabRestoreDecision, determine_recovered_file_status,
    determine_tab_restore_strategy,
};
pub use persistence::{
    DeviceKeyPins, DeviceKeyStatus, MAX_REMOTE_HISTORY_ENTRIES, RemoteHistory,
    SerializedRemoteSpec, SerializedWindowBounds, TabContent, TabState, UnacknowledgedShares,
    WindowState, WindowsState, file_modified_system_time, is_file_newer,
};
pub use writer::{SaveReceipt, StateWriter};
