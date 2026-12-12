use std::{ffi::OsStr, ffi::OsString};

/// Command-line flag opening every file of the session in read-only mode.
const READ_ONLY_FLAG: &str = "--read-only";

/// Command-line flags Fulgur interprets instead of opening them as files.
const LAUNCHER_FLAGS: [&str; 3] = ["--new-tab", "--new-window", READ_ONLY_FLAG];

/// Whether a command-line argument is a Fulgur flag rather than a file path.
///
/// ### Arguments
/// - `arg`: The command-line argument to classify
///
/// ### Returns
/// - `true`: The argument is a flag and must not be opened as a file
/// - `false`: The argument should be treated as a file path
pub(crate) fn is_launcher_flag(arg: &OsStr) -> bool {
    LAUNCHER_FLAGS.iter().any(|flag| arg == *flag)
}

/// Whether the command line asks for a read-only session.
///
/// ### Arguments
/// - `args`: The full command line, including the program name at index 0
///
/// ### Returns
/// - `true`: The read-only flag is present after the program name
/// - `false`: The read-only flag is absent
pub(crate) fn is_read_only_requested(args: &[OsString]) -> bool {
    args.iter().skip(1).any(|arg| arg == READ_ONLY_FLAG)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::{is_launcher_flag, is_read_only_requested};
    use crate::startup::command_line;
    use crate::startup::hand_over::{LaunchForward, launch_forward};
    use std::{
        ffi::{OsStr, OsString},
        os::unix::ffi::OsStrExt,
    };

    #[test]
    fn test_read_only_flag_is_detected_anywhere_after_the_program_name() {
        assert!(is_read_only_requested(&command_line(&[
            "fulgur",
            "--read-only",
            "a.txt"
        ])));
        assert!(is_read_only_requested(&command_line(&[
            "fulgur",
            "a.txt",
            "--read-only"
        ])));
    }

    #[test]
    fn test_read_only_flag_is_not_detected_when_absent_or_as_the_program_name() {
        assert!(!is_read_only_requested(&command_line(&["fulgur", "a.txt"])));
        assert!(!is_read_only_requested(&command_line(&["--read-only"])));
    }

    #[test]
    fn test_launcher_flags_are_not_file_paths() {
        assert!(is_launcher_flag(OsStr::new("--read-only")));
        assert!(is_launcher_flag(OsStr::new("--new-tab")));
        assert!(is_launcher_flag(OsStr::new("--new-window")));
        assert!(!is_launcher_flag(OsStr::new("a.txt")));
    }

    #[test]
    fn test_non_utf8_arguments_are_file_paths_and_keep_flags_detected() {
        let non_utf8 = OsStr::from_bytes(b"caf\xe9.txt");
        let args = vec![
            OsString::from("fulgur"),
            non_utf8.to_os_string(),
            OsString::from("--read-only"),
        ];

        assert!(!is_launcher_flag(non_utf8));
        assert!(is_read_only_requested(&args));
        assert_eq!(launch_forward("linux", &args, true), LaunchForward::Files);
    }
}
