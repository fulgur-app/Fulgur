//! Command-line quoting for the arguments carried by jump list items.

/// Join logical arguments into a single Windows command-line string
///
/// ### Arguments
/// - `args`: The logical arguments, in order
///
/// ### Returns
/// - `String`: The space-separated, quoted command-line string
pub(super) fn join_windows_args(args: &[&str]) -> String {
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

#[cfg(test)]
mod tests {
    use super::{join_windows_args, quote_windows_arg};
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
}
