mod dock_menu;
mod lifecycle;
mod mount;
mod render;
pub mod system_menus;

pub use lifecycle::{open_registered_window, startup_window_failure_message};
pub use mount::{fulgur_window_options, mount_fulgur_window};

use crate::fulgur::{Fulgur, sync::ssh::url::RemoteSpec};
use gpui_kit::{
    AnyWindowHandle, App, BorrowAppContext, Entity, EntityId, Global, WeakEntity, WindowId,
};
use indexmap::IndexMap;
use std::collections::HashMap;
use std::path::Path;
use system_menus::{WindowMenuTab, WindowMenuTabs};

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

/// Window manager tracks all open Fulgur windows and provides cross-window operations
pub struct WindowManager {
    /// All open windows mapped by their `window_id`, in registration order.
    windows: IndexMap<WindowId, WeakEntity<Fulgur>>,
    /// The last focused window for file opening
    last_focused: Option<WindowId>,
    /// Assigned display names (A, B, ..., Z, AA, ...) per window, allocated on registration
    window_names: HashMap<WindowId, String>,
    /// Monotonically increasing counter used to assign unique names; never resets or reuses
    next_name_index: usize,
    /// Menu-relevant tab snapshots published per window, consumed by the system menu observers
    window_menu_tabs: HashMap<WindowId, Vec<WindowMenuTab>>,
}

/// Convert a zero-based index to an alphabetic window name (A, B, ..., Z, AA, AB, ...).
///
/// This follows the same scheme as spreadsheet column labels:
/// 0 → "A", 25 → "Z", 26 → "AA", 27 → "AB", …
///
/// ### Arguments
/// - `index`: The zero-based index to convert
///
/// ### Returns
/// - `String`: The alphabetic name corresponding to the index
fn index_to_name(mut index: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(
            0,
            (b'A' + u8::try_from(index % 26).expect("index % 26 is always < 26")) as char,
        );
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    name
}

impl Global for WindowManager {}

impl WindowManager {
    /// Create a new window manager
    ///
    /// ### Returns
    /// - `WindowManager`: A new window manager instance
    #[must_use]
    pub fn new() -> Self {
        Self {
            windows: IndexMap::new(),
            last_focused: None,
            window_names: HashMap::new(),
            next_name_index: 0,
            window_menu_tabs: HashMap::new(),
        }
    }

    /// Register a new window
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to register
    /// - `entity`: The entity of the window to register
    pub fn register(&mut self, window_id: WindowId, entity: WeakEntity<Fulgur>) {
        log::debug!("Registering window {window_id:?}");
        self.windows.insert(window_id, entity);
        self.last_focused = Some(window_id);
        let name = index_to_name(self.next_name_index);
        self.next_name_index += 1;
        self.window_names.insert(window_id, name);
    }

    /// Unregister a window when it closes
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to unregister
    pub fn unregister(&mut self, window_id: WindowId) {
        log::debug!("Unregistering window {window_id:?}");
        self.windows.shift_remove(&window_id);
        self.window_names.remove(&window_id);
        self.window_menu_tabs.remove(&window_id);

        // Update last_focused if this was the focused window
        if self.last_focused == Some(window_id) {
            self.last_focused = self.windows.keys().next().copied();
        }
    }

    /// Update last focused window
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to focus
    pub fn set_focused(&mut self, window_id: WindowId) {
        if self.windows.contains_key(&window_id) {
            self.last_focused = Some(window_id);
        }
    }

    /// Get the last focused window
    ///
    /// ### Returns
    /// - `Some(WindowId)`: The ID of the last focused window,
    /// - `None`: If no window is focused
    #[must_use]
    pub fn get_last_focused(&self) -> Option<WindowId> {
        self.last_focused
    }

    /// Get count of open windows
    ///
    /// ### Returns
    /// - `usize`: The number of open windows
    #[must_use]
    pub fn window_count(&self) -> usize {
        self.windows
            .values()
            .filter(|weak| weak.upgrade().is_some())
            .count()
    }

    /// Register the app-scope observer that unregisters every window as it closes.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn register_window_closed_cleanup(cx: &mut App) {
        cx.on_window_closed(|cx, window_id| {
            Self::unregister_and_notify_remaining(window_id, cx);
        })
        .detach();
    }

    /// Unregister a window and re-render the windows left open so their titles drop or reassign the name suffix.
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to unregister
    /// - `cx`: The application context
    pub(crate) fn unregister_and_notify_remaining(window_id: WindowId, cx: &mut App) {
        let is_registered = cx
            .try_global::<Self>()
            .is_some_and(|manager| manager.windows.contains_key(&window_id));
        if !is_registered {
            return;
        }
        cx.update_global::<Self, _>(|manager, _| manager.unregister(window_id));
        let remaining: Vec<EntityId> = cx
            .global::<Self>()
            .get_all_windows()
            .iter()
            .filter_map(WeakEntity::upgrade)
            .map(|entity| entity.entity_id())
            .collect();
        for entity_id in remaining {
            cx.notify(entity_id);
        }
    }

    /// Return the display name for a window, but only when multiple windows are open.
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window
    ///
    /// ### Returns
    /// - `Some(&str)`: The name (e.g. "A", "B", "AA") when more than one window is open
    /// - `None`: When only one window is open or the ID is unknown
    pub fn get_window_name(&self, window_id: WindowId) -> Option<&str> {
        if self.window_count() <= 1 {
            return None;
        }
        self.window_names
            .get(&window_id)
            .map(std::string::String::as_str)
    }

    /// Get all window entities, in registration order
    ///
    /// ### Returns
    /// - `Vec<WeakEntity<Fulgur>>`: A vector of weak references to all open windows
    #[must_use]
    pub fn get_all_windows(&self) -> Vec<WeakEntity<Fulgur>> {
        self.windows.values().cloned().collect()
    }

    /// Get all window IDs, in registration order
    ///
    /// ### Returns
    /// - `Vec<WindowId>`: A vector of all window IDs
    #[must_use]
    pub fn get_all_window_ids(&self) -> Vec<WindowId> {
        self.windows.keys().copied().collect()
    }

    /// Get a specific window entity by ID
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to get
    ///
    /// ### Returns
    /// - `Option<WeakEntity<Fulgur>>`: The window entity if it exists
    #[must_use]
    pub fn get_window(&self, window_id: WindowId) -> Option<WeakEntity<Fulgur>> {
        self.windows.get(&window_id).cloned()
    }

    /// Resolve an open window to its platform handle and `Fulgur` entity
    ///
    /// ### Arguments
    /// - `window_id`: The ID of the window to resolve
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some((AnyWindowHandle, Entity<Fulgur>))`: The window's handle and its Fulgur entity
    /// - `None`: The window is not registered or is no longer open
    #[must_use]
    pub fn resolve_window(
        window_id: WindowId,
        cx: &App,
    ) -> Option<(AnyWindowHandle, Entity<Fulgur>)> {
        let fulgur = cx.try_global::<Self>()?.get_window(window_id)?.upgrade()?;
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)?;
        Some((handle, fulgur))
    }

    /// Resolve the window that app-level work targets: the last focused window, or any open one
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some((AnyWindowHandle, Entity<Fulgur>))`: The target window and its Fulgur entity
    /// - `None`: No Fulgur window is open
    #[must_use]
    pub fn target_window(cx: &App) -> Option<(AnyWindowHandle, Entity<Fulgur>)> {
        let window_manager = cx.try_global::<Self>()?;
        window_manager
            .get_last_focused()
            .into_iter()
            .chain(window_manager.get_all_window_ids())
            .find_map(|window_id| Self::resolve_window(window_id, cx))
    }

    /// Publish the menu-relevant tab snapshot for one window.
    ///
    /// ### Arguments
    /// - `window_id`: The window whose snapshot is being published
    /// - `tabs`: Menu-relevant snapshot of the window's tabs, in tab order
    ///
    /// ### Returns
    /// - `true`: Snapshot changed and was stored
    /// - `false`: Snapshot unchanged or window is no longer registered
    pub fn publish_window_menu_tabs(
        &mut self,
        window_id: WindowId,
        tabs: Vec<WindowMenuTab>,
    ) -> bool {
        if !self.windows.contains_key(&window_id) {
            return false;
        }
        if self.window_menu_tabs.get(&window_id) == Some(&tabs) {
            return false;
        }
        self.window_menu_tabs.insert(window_id, tabs);
        true
    }

    /// Get the latest published menu tab snapshot for a specific window.
    ///
    /// ### Arguments
    /// - `window_id`: The target window ID
    ///
    /// ### Returns
    /// - `Some(&[WindowMenuTab])`: Last published snapshot for this window
    /// - `None`: Window has not published one yet
    #[must_use]
    pub fn get_window_menu_tabs(&self, window_id: WindowId) -> Option<&[WindowMenuTab]> {
        self.window_menu_tabs.get(&window_id).map(Vec::as_slice)
    }

    /// Get the published menu tab snapshots of all windows, in registration order.
    ///
    /// ### Returns
    /// - `Vec<WindowMenuTabs>`: One snapshot per window that has published one,
    ///   paired with its window id
    #[must_use]
    pub fn ordered_window_menu_tabs(&self) -> Vec<WindowMenuTabs> {
        self.windows
            .keys()
            .filter_map(|window_id| {
                let tabs = self.window_menu_tabs.get(window_id)?;
                Some((*window_id, tabs.clone()))
            })
            .collect()
    }

    /// Find window that has file open
    ///
    /// ### Arguments
    /// - `path`: The path of the file to search for
    /// - `current_window_id`: The current window ID to skip (can't read while already borrowed)
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Option<WindowId>`: The ID of the window that has the file open, if any
    pub fn find_window_with_file(
        &self,
        path: &Path,
        current_window_id: WindowId,
        cx: &App,
    ) -> Option<WindowId> {
        for (window_id, weak_entity) in &self.windows {
            // Skip the current window since it's already borrowed in the render context
            if *window_id == current_window_id {
                continue;
            }

            if let Some(entity) = weak_entity.upgrade() {
                let read = entity.read(cx);
                if read.find_tab_by_path(path, cx).is_some() {
                    return Some(*window_id);
                }
            }
        }
        None
    }

    /// Find another window that has a remote file open
    ///
    /// ### Arguments
    /// - `spec`: The remote location to search for, with its user resolved
    /// - `current_window_id`: The current window ID to skip (can't read while already borrowed)
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(WindowId)`: The ID of a window that has the remote file open
    /// - `None`: No other window has it open
    pub fn find_window_with_remote_spec(
        &self,
        spec: &RemoteSpec,
        current_window_id: WindowId,
        cx: &App,
    ) -> Option<WindowId> {
        self.windows
            .iter()
            .filter(|(window_id, _)| **window_id != current_window_id)
            .find(|(_, weak_entity)| {
                weak_entity.upgrade().is_some_and(|entity| {
                    entity.read(cx).find_tab_by_remote_spec(spec, cx).is_some()
                })
            })
            .map(|(window_id, _)| *window_id)
    }
}

impl Default for WindowManager {
    /// Create a default window manager
    ///
    /// ### Returns
    /// - `WindowManager`: A new window manager instance
    fn default() -> Self {
        Self::new()
    }
}
