//! Creation of the COM shell links shown as jump list items.

use super::args::join_windows_args;
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemAlloc,
                StructuredStorage::PROPVARIANT,
            },
            Variant::{VARENUM, VT_LPWSTR},
        },
        UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, ShellLink},
    },
    core::{GUID, HSTRING, Interface, PCWSTR, PWSTR},
};

/// `PKEY_Title`: {F29F85E0-4FF9-1068-AB91-08002B27B3D9}, PID 2
/// Sets the visible label of a jump-list item.
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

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
pub(super) fn make_shell_link(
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
pub(super) fn make_shell_link_raw(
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
