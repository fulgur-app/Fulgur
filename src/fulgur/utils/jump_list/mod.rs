//! Windows taskbar Jump List implementation.
//!
//! Mirrors the macOS dock menu: shows a "Recent Files" category, an "Open Tabs"
//! category for file-backed tabs across all open windows, and a Tasks section
//! with "New Tab" and "New Window" entries that launch a fresh Fulgur instance.
//!
//! The COM helpers are safe functions: calling them on a thread where COM is not
//! initialized makes object creation fail with `CO_E_NOTINITIALIZED`, and the
//! interface types own their reference, so each one is valid while it is borrowed.
#![allow(unsafe_code, reason = "Win32 COM calls build the taskbar Jump List")]

mod args;
mod builder;
mod shell_link;

use crate::fulgur::{ui::menus::DockMenuTab, utils::portable};
use builder::try_update_jump_list;
use std::path::PathBuf;
use windows::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::SetCurrentProcessExplicitAppUserModelID,
    },
    core::{HSTRING, PCWSTR},
};

/// Set the process-wide Application User Model ID
///
/// Must be called once at the very start of `main()`, before any window is
/// created, so that the taskbar button and the jump list share the same AUMID.
/// Without this, `ICustomDestinationList::SetAppID` registers a jump list under
/// an ID that the taskbar button never queries, making the list invisible.
/// A portable build must call it after `portable::enable`, which selects the
/// portable AUMID.
pub fn set_app_user_model_id() {
    let app_id = HSTRING::from(portable::app_user_model_id());
    // SAFETY: `app_id` is a NUL-terminated wide string that outlives the call.
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(app_id.as_ptr())) } {
        log::warn!("Failed to set AppUserModelID: {e}");
    }
}

/// Build and apply the Windows taskbar Jump List
///
/// Initializes COM for the duration of the update (balanced by a matching
/// `CoUninitialize`) and delegates to [`try_update_jump_list`]. Any error
/// is logged and swallowed - a broken jump list must never crash the app.
///
/// ### Arguments
/// - `windows_data`: Tab lists for every open window; only file-backed tabs are shown
/// - `recent_files`: Ordered list of recently opened file paths
pub fn update_windows_jump_list(windows_data: &[Vec<DockMenuTab>], recent_files: &[PathBuf]) {
    let _com = ComGuard::init();
    if let Err(e) = try_update_jump_list(windows_data, recent_files) {
        log::warn!("Failed to update Windows jump list: {e}");
    }
}

/// Keeps COM initialized on the current thread and balances it on drop
struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    /// Initialize COM as a single-threaded apartment on the current thread
    ///
    /// ### Description
    /// COM may already be initialized by GPUI: `S_FALSE` still counts as a
    /// successful call that must be balanced. `RPC_E_CHANGED_MODE` means the
    /// thread already uses another apartment model; COM is usable but this
    /// call did not add a reference, so nothing is released on drop.
    ///
    /// ### Returns
    /// - `ComGuard`: A guard that calls `CoUninitialize` on drop when needed
    fn init() -> Self {
        // SAFETY: the reserved pointer is `None`; a successful call is balanced on drop.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    /// Balance a successful `CoInitializeEx` call
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: balances the successful `CoInitializeEx` call made by `init`.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::update_windows_jump_list;
    use std::path::PathBuf;

    /// Smoke-test: calling with empty data must not panic.
    #[test]
    fn test_update_windows_jump_list_empty_data_does_not_panic() {
        // Will log a warning in headless/CI environments but must never panic.
        update_windows_jump_list(&[], &[]);
    }

    /// Smoke-test: calling with realistic data must not panic.
    #[test]
    fn test_update_windows_jump_list_with_data_does_not_panic() {
        use crate::fulgur::ui::menus::DockMenuTab;
        let tabs = vec![vec![DockMenuTab::File {
            name: gpui_kit::SharedString::from("main.rs"),
            path: PathBuf::from(r"C:\Users\user\project\main.rs"),
        }]];
        let recent = vec![PathBuf::from(r"C:\Users\user\project\main.rs")];
        update_windows_jump_list(&tabs, &recent);
    }
}
