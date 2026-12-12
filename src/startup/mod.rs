mod assets;
mod cli;
mod hand_over;
mod open_request;
mod window;

pub(crate) use assets::Assets;
pub(crate) use cli::{is_launcher_flag, is_read_only_requested};
pub(crate) use hand_over::{hand_over_to_running_instance, launch_forward};
pub(crate) use open_request::url_to_path;
pub(crate) use window::{create_window, report_window_creation_failure};

#[cfg(all(test, target_os = "macos"))]
use std::ffi::OsString;

/// Build a command line from string slices.
///
/// ### Arguments
/// - `args`: The arguments, starting with the program name
///
/// ### Returns
/// - `Vec<OsString>`: The owned command line
#[cfg(all(test, target_os = "macos"))]
fn command_line(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}
