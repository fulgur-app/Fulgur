use super::sync::SynchronizationSettings;
use gpui_kit::SharedString;
use gpui_kit::component::scroll::ScrollbarMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Transparency of frosted windows out of the box, a percentage.
const DEFAULT_WINDOW_TRANSPARENCY: u8 = 40;

/// Transparency of the content of frosted windows out of the box, a percentage.
const DEFAULT_CONTENT_TRANSPARENCY: u8 = 20;

/// Highest transparency of frosted windows and of their content, a percentage: the blurred
/// desktop then shows without any tint.
pub const MAX_WINDOW_TRANSPARENCY: u8 = 100;

/// How a tab's color tag is shown in the tab bar.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum TabColorStyle {
    /// Render the tab title in the tag color.
    #[default]
    TextColor,
    /// Render a small colored dot before the tab title.
    Dot,
}

/// How the window title bar and the tab bar are laid out.
///
/// Supported on every platform: macOS keeps room for the traffic lights, Windows and
/// Linux gain a burger menu holding the application menus and the window controls.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default, Debug)]
pub enum TitleBarStyle {
    /// A dedicated title bar row above a separate tab bar row.
    Classic,
    /// A single row holding the window controls, the window badge and the tab bar.
    #[default]
    Unified,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub confirm_exit: bool,
    #[serde(default = "default_debug_mode")]
    pub debug_mode: bool,
    pub theme: SharedString,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scrollbar_show: Option<ScrollbarMode>,
    pub synchronization_settings: SynchronizationSettings,
    /// How a tab's color tag is displayed in the tab bar.
    #[serde(default)]
    pub tab_color_style: TabColorStyle,
    #[serde(default = "default_persist_unsaved_buffers")]
    pub persist_unsaved_buffers: bool,
    /// Whether every restored window opens a new empty tab after its restored tabs.
    #[serde(default)]
    pub new_tab_on_startup: bool,
    /// Whether closing a tab opens a new empty tab, unless the last tab already is one.
    #[serde(default)]
    pub new_tab_on_close: bool,
    /// How the title bar and the tab bar are laid out.
    #[serde(default)]
    pub title_bar_style: TitleBarStyle,
    /// Whether windows let the blurred desktop show through.
    #[serde(default)]
    pub window_blur: bool,
    /// How much of the blurred desktop the bars of frosted windows let through, a percentage.
    /// Read it through `clamped_window_transparency`, since the settings file can hold any value.
    #[serde(default = "default_window_transparency")]
    pub window_transparency: u8,
    /// How much the content, dialogs and sheets of frosted windows let through, a percentage.
    /// Read it through `clamped_content_transparency`, for the same reason.
    #[serde(default = "default_content_transparency")]
    pub content_transparency: u8,
    /// Whether background events also post to the operating system's notification center.
    #[serde(default = "default_system_notifications")]
    pub system_notifications: bool,
    /// User interface language code (`"fr"`), `None` to follow the operating system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_language: Option<String>,
    /// Folder the Save As dialog starts in for tabs not backed by a file yet,
    /// `None` to start in the process working directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_folder: Option<PathBuf>,
}

/// Default value for `debug_mode` setting
///
/// ### Returns
/// - `false`: disable debug mode by default
fn default_debug_mode() -> bool {
    false
}

/// Default value for `system_notifications` setting
///
/// ### Returns
/// - `true`: surface background events in the OS notification center by default
fn default_system_notifications() -> bool {
    true
}

/// Default value for `persist_unsaved_buffers` setting
///
/// ### Returns
/// - `true`: persist unsaved buffer content across restarts by default
fn default_persist_unsaved_buffers() -> bool {
    true
}

/// Default value for `window_transparency` setting
///
/// ### Returns
/// - `u8`: `DEFAULT_WINDOW_TRANSPARENCY`
fn default_window_transparency() -> u8 {
    DEFAULT_WINDOW_TRANSPARENCY
}

/// Default value for `content_transparency` setting
///
/// ### Returns
/// - `u8`: `DEFAULT_CONTENT_TRANSPARENCY`
fn default_content_transparency() -> u8 {
    DEFAULT_CONTENT_TRANSPARENCY
}

impl Default for AppSettings {
    fn default() -> Self {
        Self::new()
    }
}

impl AppSettings {
    /// Create a new app settings instance
    ///
    /// ### Returns
    /// - `AppSettings`: The new app settings instance
    #[must_use]
    pub fn new() -> Self {
        Self {
            confirm_exit: true,
            theme: "Default Light".into(),
            scrollbar_show: None,
            synchronization_settings: SynchronizationSettings::new(),
            debug_mode: false,
            tab_color_style: TabColorStyle::TextColor,
            persist_unsaved_buffers: default_persist_unsaved_buffers(),
            new_tab_on_startup: false,
            new_tab_on_close: false,
            title_bar_style: TitleBarStyle::default(),
            window_blur: false,
            window_transparency: default_window_transparency(),
            content_transparency: default_content_transparency(),
            system_notifications: default_system_notifications(),
            ui_language: None,
            default_folder: None,
        }
    }

    /// Whether the window should render the unified title bar that embeds the tab bar
    ///
    /// ### Returns
    /// - `true` when the title bar and the tab bar share a single row, `false` otherwise
    #[must_use]
    pub fn uses_unified_title_bar(&self) -> bool {
        self.title_bar_style == TitleBarStyle::Unified
    }

    /// The transparency of the bars of frosted windows, kept a valid percentage
    ///
    /// ### Returns
    /// - `u8`: A percentage from 0 to `MAX_WINDOW_TRANSPARENCY`
    #[must_use]
    pub fn clamped_window_transparency(&self) -> u8 {
        self.window_transparency.min(MAX_WINDOW_TRANSPARENCY)
    }

    /// The transparency of the content of frosted windows, kept a valid percentage
    ///
    /// ### Returns
    /// - `u8`: A percentage from 0 to `MAX_WINDOW_TRANSPARENCY`
    #[must_use]
    pub fn clamped_content_transparency(&self) -> u8 {
        self.content_transparency.min(MAX_WINDOW_TRANSPARENCY)
    }

    /// The configured default folder, when it is set and still a directory
    ///
    /// ### Returns
    /// - `Some(&Path)`: The default folder, which exists and is a directory
    /// - `None`: No default folder is set, or it is not a reachable directory
    #[must_use]
    pub fn reachable_default_folder(&self) -> Option<&Path> {
        self.default_folder
            .as_deref()
            .filter(|folder| folder.is_dir())
    }
}
