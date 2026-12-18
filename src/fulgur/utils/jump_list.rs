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

use crate::fulgur::{i18n::ts, ui::menus::DockMenuTab, utils::portable};
use std::{collections::HashSet, path::PathBuf};
use windows::{
    Win32::{
        Foundation::{E_ACCESSDENIED, PROPERTYKEY},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemAlloc, CoUninitialize, StructuredStorage::PROPVARIANT,
            },
            Variant::{VARENUM, VT_LPWSTR},
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            SetCurrentProcessExplicitAppUserModelID, ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR},
};

/// `PKEY_Title`: {F29F85E0-4FF9-1068-AB91-08002B27B3D9}, PID 2
/// Sets the visible label of a jump-list item.
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

/// Buffer size, in UTF-16 units, used to read a removed destination's
/// arguments; matches the maximum Windows command-line length
const MAX_ARGUMENTS_LEN: usize = 32_768;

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
fn try_update_jump_list(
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

/// Create an `IShellLinkW` that launches the given executable
///
/// Quotes the logical arguments with [`join_windows_args`] and delegates to
/// [`make_shell_link_raw`].
///
/// ### Arguments
/// - `exe_hstr`: Wide-string path to the executable to launch
/// - `args`: Logical arguments passed to the executable (empty slice for none);
///   each one is quoted with [`join_windows_args`] so paths containing spaces
///   reach the new process as a single argument
/// - `description`: Tooltip text shown when hovering over the item
/// - `title`: Visible label displayed in the jump list
///
/// ### Errors
/// Returns the failing COM call's error.
///
/// ### Returns
/// - `Ok(IShellLinkW)`: The configured shell link ready to be added to the jump list
/// - `Err(e)`: A COM call failed
fn make_shell_link(
    exe_hstr: &HSTRING,
    args: &[&str],
    description: &str,
    title: &str,
) -> windows::core::Result<IShellLinkW> {
    make_shell_link_raw(exe_hstr, &join_windows_args(args), description, title)
}

/// Create an `IShellLinkW` from an already quoted argument string
///
/// Sets the path, optional arguments, tooltip description, and visible
/// jump-list label (via `IPropertyStore` / `PKEY_Title`).
///
/// ### Arguments
/// - `exe_hstr`: Wide-string path to the executable to launch
/// - `arguments`: The command-line argument string, built by [`join_windows_args`]
///   (empty for none)
/// - `description`: Tooltip text shown when hovering over the item
/// - `title`: Visible label displayed in the jump list
///
/// ### Errors
/// Returns the failing COM call's error.
///
/// ### Returns
/// - `Ok(IShellLinkW)`: The configured shell link ready to be added to the jump list
/// - `Err(e)`: A COM call failed
fn make_shell_link_raw(
    exe_hstr: &HSTRING,
    arguments: &str,
    description: &str,
    title: &str,
) -> windows::core::Result<IShellLinkW> {
    // SAFETY: the class id is a valid constant and no outer object is aggregated.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
    // SAFETY: `exe_hstr` is a NUL-terminated wide string that outlives the call.
    unsafe { link.SetPath(PCWSTR(exe_hstr.as_ptr())) }?;
    if !arguments.is_empty() {
        let args_hstr = HSTRING::from(arguments);
        // SAFETY: `args_hstr` is a NUL-terminated wide string that outlives the call.
        unsafe { link.SetArguments(PCWSTR(args_hstr.as_ptr())) }?;
    }
    if !description.is_empty() {
        let desc_hstr = HSTRING::from(description);
        // SAFETY: `desc_hstr` is a NUL-terminated wide string that outlives the call.
        unsafe { link.SetDescription(PCWSTR(desc_hstr.as_ptr())) }?;
    }
    let prop_store: IPropertyStore = link.cast()?;
    let pv = propvariant_from_str(title);
    // SAFETY: the key and `pv` are valid for the duration of the call; the store copies both.
    let set_result = unsafe { prop_store.SetValue(&PKEY_TITLE, &pv) };
    // SAFETY: `Commit` has no pointer arguments.
    let _ = unsafe { prop_store.Commit() };
    set_result?;
    Ok(link)
}

/// Join logical arguments into a single Windows command-line string
///
/// ### Arguments
/// - `args`: The logical arguments, in order
///
/// ### Returns
/// - `String`: The space-separated, quoted command-line string
fn join_windows_args(args: &[&str]) -> String {
    args.iter()
        .map(|arg| quote_windows_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Quote a single argument following the Windows command-line parsing rules
///
/// ### Arguments
/// - `arg`: The logical argument to quote
///
/// ### Returns
/// - `String`: The argument encoded for a Windows command line
fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\u{0B}', '"']) {
        return arg.to_string();
    }
    let mut quoted = String::with_capacity(arg.len() + 2);
    quoted.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(c);
                backslashes = 0;
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');
    quoted
}

/// Allocate a `VT_LPWSTR` `PROPVARIANT` from a Rust `&str`
///
/// Copies the string into `CoTaskMem`-owned wide-string memory, which the
/// returned value releases through `PropVariantClear` when it is dropped.
///
/// ### Arguments
/// - `s`: The string to encode as a wide `PROPVARIANT`
///
/// ### Returns
/// - `PROPVARIANT`: A `VT_LPWSTR` variant owning a `CoTaskMem` allocation,
///   or a zeroed default if the allocation failed
fn propvariant_from_str(s: &str) -> PROPVARIANT {
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    // SAFETY: `CoTaskMemAlloc` accepts any size and returns null on failure.
    let ptr = unsafe { CoTaskMemAlloc(byte_len) }.cast::<u16>();
    let mut pv = PROPVARIANT::default();
    if !ptr.is_null() {
        // SAFETY: `ptr` is a fresh, suitably aligned allocation of `byte_len` bytes,
        // which is exactly `wide.len()` units, so it cannot overlap `wide`.
        unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len()) };
        // SAFETY: the default variant is zeroed, so the struct arm of the union is
        // initialized. The tag matches the pointer, whose ownership moves to `pv`.
        // Rust 2024: explicit `*` is required to deref through ManuallyDrop union
        // fields instead of relying on auto-deref (which is no longer applied).
        unsafe {
            (*pv.Anonymous.Anonymous).vt = VARENUM(VT_LPWSTR.0);
            (*pv.Anonymous.Anonymous).Anonymous.pwszVal = PWSTR(ptr);
        }
    }
    pv
}

#[cfg(test)]
mod tests {
    use super::{
        Destination, filter_removed, join_windows_args, quote_windows_arg, update_windows_jump_list,
    };
    use std::{collections::HashSet, path::PathBuf};
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            UI::Shell::CommandLineToArgvW,
        },
        core::{HSTRING, PCWSTR},
    };

    /// Split a command line the way the launched process will, via `CommandLineToArgvW`
    ///
    /// ### Arguments
    /// - `args_line`: The argument string passed to `SetArguments`
    ///
    /// ### Returns
    /// - `Vec<String>`: The parsed arguments, excluding the program name
    fn parse_args(args_line: &str) -> Vec<String> {
        let full = HSTRING::from(format!("fulgur.exe {args_line}"));
        let mut count = 0i32;
        // SAFETY: `full` is NUL-terminated and `count` is a valid out-pointer.
        let argv = unsafe { CommandLineToArgvW(PCWSTR(full.as_ptr()), &mut count) };
        assert!(!argv.is_null(), "CommandLineToArgvW failed");
        let count = usize::try_from(count).expect("non-negative argument count");
        let parsed = (1..count)
            .map(|i| {
                // SAFETY: `argv` holds `count` pointers to NUL-terminated wide strings.
                unsafe { (*argv.add(i)).to_string() }.expect("valid UTF-16 argument")
            })
            .collect();
        // SAFETY: `argv` was allocated by `CommandLineToArgvW` and is not used afterwards.
        let _ = unsafe { LocalFree(Some(HLOCAL(argv.cast()))) };
        parsed
    }

    /// Plain arguments without special characters are left unquoted.
    #[test]
    fn test_quote_windows_arg_plain_unchanged() {
        assert_eq!(quote_windows_arg("--new-tab"), "--new-tab");
        assert_eq!(
            quote_windows_arg(r"C:\Users\user\main.rs"),
            r"C:\Users\user\main.rs"
        );
    }

    /// A path under a spaced directory is wrapped in quotes.
    #[test]
    fn test_quote_windows_arg_spaced_path_is_quoted() {
        assert_eq!(
            quote_windows_arg(r"C:\Users\Jane Doe\notes.txt"),
            r#""C:\Users\Jane Doe\notes.txt""#
        );
    }

    /// Arguments with spaces, Unicode, quotes, and backslashes round-trip intact.
    #[test]
    fn test_join_windows_args_round_trip() {
        let cases: &[&[&str]] = &[
            &[r"C:\Users\Jane Doe\notes.txt"],
            &[r"C:\Users\Jösé Ñandú\文档\笔记 1.md"],
            &[r"C:\path with space\"],
            &[r"C:\trailing\\"],
            &[r#"C:\odd "quoted" name.txt"#],
            &[r#"a\"b"#],
            &["tab\tseparated"],
            &[""],
            &["--new-tab", r"C:\Program Files\x.txt"],
        ];
        for args in cases {
            let line = join_windows_args(args);
            let expected: Vec<String> = args.iter().map(ToString::to_string).collect();
            assert_eq!(parse_args(&line), expected, "command line: {line}");
        }
    }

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
