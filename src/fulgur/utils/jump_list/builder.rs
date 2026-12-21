//! Fills the jump list with its tasks and categories, then commits it.

use super::{
    args::join_windows_args,
    shell_link::{make_shell_link, make_shell_link_raw},
};
use crate::fulgur::{i18n::ts, ui::menus::DockMenuTab, utils::portable};
use std::{collections::HashSet, path::PathBuf};
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
        },
    },
    core::{HSTRING, Interface, PCWSTR},
};

/// Buffer size, in UTF-16 units, used to read a removed destination's
/// arguments; matches the maximum Windows command-line length
const MAX_ARGUMENTS_LEN: usize = 32_768;

/// A jump-list destination to append to a custom category
struct Destination {
    /// The command-line arguments that identify and launch the destination
    arguments: String,
    /// The visible label and tooltip of the destination
    name: String,
}

impl Destination {
    /// Create a destination that reopens a file
    ///
    /// ### Arguments
    /// - `path`: The file to reopen
    /// - `name`: The visible label
    ///
    /// ### Returns
    /// - `Destination`: The destination with its quoted argument string
    fn for_file(path: &std::path::Path, name: &str) -> Self {
        Self {
            arguments: join_windows_args(&[path.to_string_lossy().as_ref()]),
            name: name.to_string(),
        }
    }
}

/// Drop the destinations the user removed from the jump list
///
/// ### Description
/// Windows rejects `AppendCategory` when a category contains a destination
/// that `BeginList` reported as removed. All Fulgur destinations share the
/// same executable path, so their argument string is their identity.
///
/// ### Arguments
/// - `destinations`: The candidate destinations, in display order
/// - `removed`: The argument strings of the destinations the user removed
///
/// ### Returns
/// - `Vec<Destination>`: The destinations to show, in their original order
fn filter_removed(destinations: Vec<Destination>, removed: &HashSet<String>) -> Vec<Destination> {
    destinations
        .into_iter()
        .filter(|d| !removed.contains(&d.arguments))
        .collect()
}

/// Build and commit the jump list via the Windows COM API
///
/// Creates the `ICustomDestinationList`, starts a list build, fills it with
/// [`build_list`] and commits it. On any failure after `BeginList` the build
/// is explicitly aborted so no half-built list stays pending.
///
/// ### Arguments
/// - `windows_data`: Tab lists for every open window; only file-backed tabs are shown
/// - `recent_files`: Ordered list of recently opened file paths
///
/// ### Errors
/// Returns the failing COM call's error.
///
/// ### Returns
/// - `Ok(())`: The jump list was built and committed successfully
/// - `Err(e)`: A COM call failed; the caller logs the error and continues
pub(super) fn try_update_jump_list(
    windows_data: &[Vec<DockMenuTab>],
    recent_files: &[PathBuf],
) -> windows::core::Result<()> {
    // SAFETY: the class id is a valid constant and no outer object is aggregated.
    let dest_list: ICustomDestinationList =
        unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER) }?;
    // Associate this jump list with the app's taskbar button.
    let app_id = HSTRING::from(portable::app_user_model_id());
    // SAFETY: `app_id` is a NUL-terminated wide string that outlives the call.
    unsafe { dest_list.SetAppID(PCWSTR(app_id.as_ptr())) }?;
    let mut max_slots: u32 = 0;
    // SAFETY: `max_slots` is a valid out-pointer for the duration of the call.
    let removed: IObjectArray = unsafe { dest_list.BeginList(&mut max_slots) }?;
    let result = build_list(&dest_list, &removed, windows_data, recent_files).and_then(|()| {
        // SAFETY: `CommitList` has no pointer arguments.
        unsafe { dest_list.CommitList() }
    });
    if result.is_err()
        // SAFETY: `AbortList` has no pointer arguments.
        && let Err(e) = unsafe { dest_list.AbortList() }
    {
        log::debug!("Failed to abort jump list build: {e}");
    }
    result
}

/// Append the Tasks section and the custom categories to a list being built
///
/// ### Arguments
/// - `dest_list`: The destination list, between `BeginList` and `CommitList`
/// - `removed`: The destinations `BeginList` reported as removed by the user
/// - `windows_data`: Tab lists for every open window; only file-backed tabs are shown
/// - `recent_files`: Ordered list of recently opened file paths
///
/// ### Errors
/// Returns the failing COM call's error. A category denied by the user's
/// privacy settings (`E_ACCESSDENIED`) is skipped instead, so the Tasks
/// section still gets committed.
///
/// ### Returns
/// - `Ok(())`: Every section that may be shown was appended
/// - `Err(e)`: A COM call failed; the caller aborts the build
fn build_list(
    dest_list: &ICustomDestinationList,
    removed: &IObjectArray,
    windows_data: &[Vec<DockMenuTab>],
    recent_files: &[PathBuf],
) -> windows::core::Result<()> {
    let exe_path = std::env::current_exe().unwrap_or_default();
    let exe_hstr = HSTRING::from(exe_path.to_string_lossy().as_ref());

    // ── Tasks ────────────────────────────────────────────────────────────────
    // "New Tab" and "New Window" launch a fresh Fulgur process with the
    // matching flag; it forwards the request to the running instance.
    // SAFETY: the class id is a valid constant and no outer object is aggregated.
    let tasks: IObjectCollection =
        unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) }?;
    let new_tab = make_shell_link(
        &exe_hstr,
        &["--new-tab"],
        &ts!("menu.system.new_tab_description"),
        &ts!("menu.system.new_tab"),
    )?;
    // SAFETY: `new_tab` is a live COM object; the collection takes its own reference.
    unsafe { tasks.AddObject(&new_tab) }?;
    let new_window = make_shell_link(
        &exe_hstr,
        &["--new-window"],
        &ts!("menu.system.new_window_description"),
        &ts!("menu.file.new_window"),
    )?;
    // SAFETY: `new_window` is a live COM object; the collection takes its own reference.
    unsafe { tasks.AddObject(&new_window) }?;
    let tasks: IObjectArray = tasks.cast()?;
    // SAFETY: `tasks` is a live COM object for the duration of the call.
    unsafe { dest_list.AddUserTasks(&tasks) }?;

    let removed = removed_arguments(removed);

    // ── Recent Files category ────────────────────────────────────────────────
    let recent: Vec<Destination> = recent_files
        .iter()
        .map(|file| {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .map_or_else(|| ts!("tab.untitled").to_string(), ToString::to_string);
            Destination::for_file(file, &name)
        })
        .collect();
    append_category(
        dest_list,
        &exe_hstr,
        &ts!("menu.file.recent_files"),
        &filter_removed(recent, &removed),
    )?;

    // ── Open Tabs category ───────────────────────────────────────────────────
    // Only file-backed tabs can be meaningfully re-opened from a jump list.
    let open_tabs: Vec<Destination> = windows_data
        .iter()
        .flat_map(|w| {
            w.iter().filter_map(|tab| match tab {
                DockMenuTab::File { path, name } => Some(Destination::for_file(path, name)),
                DockMenuTab::Titled { .. } => None,
            })
        })
        .collect();
    append_category(
        dest_list,
        &exe_hstr,
        &ts!("menu.system.open_tabs"),
        &filter_removed(open_tabs, &removed),
    )
}

/// Append one custom category to a list being built
///
/// ### Arguments
/// - `dest_list`: The destination list, between `BeginList` and `CommitList`
/// - `exe_hstr`: Wide-string path to the executable the destinations launch
/// - `category`: The visible category name
/// - `destinations`: The destinations to show; nothing is appended when empty
///
/// ### Errors
/// Returns the failing COM call's error, except `E_ACCESSDENIED`: the user's
/// privacy settings disable custom categories, which is logged and skipped.
///
/// ### Returns
/// - `Ok(())`: The category was appended, skipped as empty, or denied
/// - `Err(e)`: A COM call failed
fn append_category(
    dest_list: &ICustomDestinationList,
    exe_hstr: &HSTRING,
    category: &str,
    destinations: &[Destination],
) -> windows::core::Result<()> {
    if destinations.is_empty() {
        return Ok(());
    }
    // SAFETY: the class id is a valid constant and no outer object is aggregated.
    let col: IObjectCollection =
        unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) }?;
    for destination in destinations {
        let link = make_shell_link_raw(
            exe_hstr,
            &destination.arguments,
            &destination.name,
            &destination.name,
        )?;
        // SAFETY: `link` is a live COM object; the collection takes its own reference.
        unsafe { col.AddObject(&link) }?;
    }
    let col: IObjectArray = col.cast()?;
    let cat_name = HSTRING::from(category);
    // SAFETY: `cat_name` is a NUL-terminated wide string and `col` a live COM object;
    // both outlive the call.
    match unsafe { dest_list.AppendCategory(PCWSTR(cat_name.as_ptr()), &col) } {
        Err(e) if e.code() == E_ACCESSDENIED => {
            log::debug!("Jump list category \"{category}\" disabled by privacy settings");
            Ok(())
        }
        other => other,
    }
}

/// Collect the argument strings of the destinations the user removed
///
/// ### Description
/// Items that are not shell links, or whose arguments cannot be read, are
/// skipped: Fulgur only ever adds shell links, so they cannot match anyway.
///
/// ### Arguments
/// - `removed`: The collection returned by `BeginList`
///
/// ### Returns
/// - `HashSet<String>`: The argument strings of the removed shell links
fn removed_arguments(removed: &IObjectArray) -> HashSet<String> {
    // SAFETY: `GetCount` has no caller-supplied pointer arguments.
    let count = unsafe { removed.GetCount() }.unwrap_or(0);
    let mut buffer = vec![0u16; MAX_ARGUMENTS_LEN];
    (0..count)
        .filter_map(|i| {
            // SAFETY: `GetAt` checks the index and returns an owned `IShellLinkW` reference.
            let link: IShellLinkW = unsafe { removed.GetAt(i) }.ok()?;
            buffer.fill(0);
            // SAFETY: `buffer` is writable and its length is passed along with it.
            unsafe { link.GetArguments(&mut buffer) }.ok()?;
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..len]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{Destination, filter_removed, join_windows_args};
    use std::{collections::HashSet, path::PathBuf};

    /// A destination's identity is the quoted argument string its link carries.
    #[test]
    fn test_destination_for_file_uses_quoted_arguments() {
        let path = PathBuf::from(r"C:\Users\Jane Doe\notes.txt");
        let destination = Destination::for_file(&path, "notes.txt");
        assert_eq!(destination.arguments, r#""C:\Users\Jane Doe\notes.txt""#);
        assert_eq!(destination.name, "notes.txt");
    }

    /// Destinations removed by the user are dropped; the rest keep their order.
    #[test]
    fn test_filter_removed_drops_removed_destinations() {
        let destinations = vec![
            Destination::for_file(&PathBuf::from(r"C:\a.txt"), "a.txt"),
            Destination::for_file(&PathBuf::from(r"C:\my docs\b.txt"), "b.txt"),
            Destination::for_file(&PathBuf::from(r"C:\c.txt"), "c.txt"),
        ];
        let removed: HashSet<String> = [join_windows_args(&[r"C:\my docs\b.txt"])].into();
        let kept: Vec<String> = filter_removed(destinations, &removed)
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(kept, ["a.txt", "c.txt"]);
    }

    /// With nothing removed, every destination is kept.
    #[test]
    fn test_filter_removed_keeps_all_when_nothing_removed() {
        let destinations = vec![Destination::for_file(&PathBuf::from(r"C:\a.txt"), "a.txt")];
        assert_eq!(filter_removed(destinations, &HashSet::new()).len(), 1);
    }
}
