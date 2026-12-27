mod load_problem;
mod persistence;
mod propagation;
mod types;
mod writer;

pub use load_problem::{Preservation, Replacement, SettingsLoadProblem};
pub use persistence::StartupSettings;

pub use types::{
    AppSettings, DEFAULT_PROFILE_NAME, EditorSettings, InvalidServerUrl, MAX_PROFILES,
    MAX_WINDOW_TRANSPARENCY, MarkdownPreviewMode, MarkdownSettings, ProfileId, RecentFiles,
    ServerProfile, Settings, SynchronizationSettings, TabColorStyle, ThemeFile, ThemeInfo, Themes,
    TitleBarStyle, new_profile_id, normalize_server_url,
};
pub use writer::SettingsWriter;

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
