//! Classify Markdown preview link targets so activation can be routed.

use gpui_kit::http_client::Url;
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf, Prefix};

/// URL schemes handed to the system handler without confirmation.
const TRUSTED_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// What a link in the Markdown preview points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownLinkTarget {
    /// A local file that should be opened in an editor tab.
    LocalFile(PathBuf),
    /// A file on a network share (Windows UNC or device path), refused so a
    /// click never reaches out to a remote host.
    NetworkFile(PathBuf),
    /// An `http`, `https` or `mailto` URL, safe for the system handler.
    Web(String),
    /// A URL with any other scheme, which may launch an arbitrary OS or
    /// third-party protocol handler and so needs user confirmation.
    OtherScheme(String),
    /// An in-document anchor, which the preview cannot navigate to.
    Anchor,
}

/// Resolve a Markdown link reference into an actionable target.
///
/// ### Arguments
/// - `reference`: The raw link destination taken from the rendered document.
/// - `base_dir`: The directory of the previewed file, used to resolve relative
///   references. When `None`, only absolute paths resolve to a local file.
///
/// ### Returns
/// - `Some(MarkdownLinkTarget)`: The classified target.
/// - `None`: The reference is empty or names a local path that cannot be
///   resolved without a base directory.
#[must_use]
pub fn resolve_markdown_link(
    reference: &str,
    base_dir: Option<&Path>,
) -> Option<MarkdownLinkTarget> {
    let trimmed = reference.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('#') {
        return Some(MarkdownLinkTarget::Anchor);
    }
    if trimmed.starts_with("//") {
        return Some(MarkdownLinkTarget::Web(format!("https:{trimmed}")));
    }

    match scheme_of(trimmed) {
        Some(scheme) if scheme.eq_ignore_ascii_case("file") => Url::parse(trimmed)
            .ok()?
            .to_file_path()
            .ok()
            .map(classify_file),
        Some(scheme)
            if TRUSTED_SCHEMES
                .iter()
                .any(|trusted| scheme.eq_ignore_ascii_case(trusted)) =>
        {
            Some(MarkdownLinkTarget::Web(trimmed.to_string()))
        }
        Some(_) => Some(MarkdownLinkTarget::OtherScheme(trimmed.to_string())),
        None => resolve_local_path(trimmed, base_dir).map(classify_file),
    }
}

/// Describe where a Markdown preview link leads, for its hover tooltip.
///
/// ### Arguments
/// - `reference`: The raw link destination taken from the rendered document.
/// - `base_dir`: The directory of the previewed file, used to resolve relative
///   references.
///
/// ### Returns
/// - `String`: The URL for web and other-scheme links, the resolved absolute
///   path for a local file, the path with a "not opened" hint for a network
///   share, and the reference as written for an anchor or an unresolvable
///   reference.
#[must_use]
pub fn describe_markdown_link(reference: &str, base_dir: Option<&Path>) -> String {
    match resolve_markdown_link(reference, base_dir) {
        Some(MarkdownLinkTarget::Web(url) | MarkdownLinkTarget::OtherScheme(url)) => url,
        Some(MarkdownLinkTarget::LocalFile(path)) => path.display().to_string(),
        Some(MarkdownLinkTarget::NetworkFile(path)) => {
            format!("{} (network share, not opened)", path.display())
        }
        Some(MarkdownLinkTarget::Anchor) | None => reference.trim().to_string(),
    }
}

/// Classify a resolved filesystem path as local or on a network share.
///
/// ### Arguments
/// - `path`: The resolved path of the link target.
///
/// ### Returns
/// - `MarkdownLinkTarget::NetworkFile`: The path is a Windows UNC or device
///   path.
/// - `MarkdownLinkTarget::LocalFile`: Any other path.
fn classify_file(path: PathBuf) -> MarkdownLinkTarget {
    if is_network_path(&path) {
        MarkdownLinkTarget::NetworkFile(path)
    } else {
        MarkdownLinkTarget::LocalFile(path)
    }
}

/// Tell whether a path names a network share or a device namespace.
///
/// ### Arguments
/// - `path`: The path to inspect.
///
/// ### Returns
/// - `bool`: `true` for `\\server\share`, `\\?\UNC\server\share` and
///   `\\.\device` paths. Always `false` outside Windows, where paths carry no
///   prefix.
fn is_network_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix))
            if matches!(
                prefix.kind(),
                Prefix::UNC(..) | Prefix::VerbatimUNC(..) | Prefix::DeviceNS(..)
            )
    )
}

/// Extract the URL scheme of a reference, if it carries one.
///
/// ### Arguments
/// - `reference`: The trimmed link destination.
///
/// ### Returns
/// - `Some(&str)`: The scheme, without the trailing colon.
/// - `None`: The reference has no scheme. A single-letter prefix is rejected
///   so a Windows drive letter is not mistaken for one.
fn scheme_of(reference: &str) -> Option<&str> {
    let colon = reference.find(':')?;
    let scheme = &reference[..colon];
    if scheme.len() < 2 || !scheme.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    scheme
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        .then_some(scheme)
}

/// Resolve a schemeless reference to a filesystem path.
///
/// ### Arguments
/// - `reference`: The trimmed link destination, possibly with a fragment.
/// - `base_dir`: The directory used to resolve a relative reference.
///
/// ### Returns
/// - `Some(PathBuf)`: The resolved path, percent-decoded and normalized.
/// - `None`: The reference is only a fragment, or is relative with no base
///   directory to resolve it against.
pub(crate) fn resolve_local_path(reference: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let target = reference.split('#').next()?.trim();
    if target.is_empty() {
        return None;
    }

    if let Some(base_dir) = base_dir
        && let Ok(base_url) = Url::from_directory_path(base_dir)
        && let Ok(joined) = base_url.join(target)
        && let Ok(path) = joined.to_file_path()
    {
        return Some(path);
    }

    // Absolute references reach this point without a base directory, or as a
    // Windows drive path, which URL parsing reads as a `c:` scheme.
    let decoded = urlencoding::decode(target).unwrap_or(Cow::Borrowed(target));
    let path = Path::new(decoded.as_ref());
    path.is_absolute().then(|| path.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\docs")
        } else {
            PathBuf::from("/docs")
        }
    }

    fn local(reference: &str) -> Option<PathBuf> {
        match resolve_markdown_link(reference, Some(&base())) {
            Some(MarkdownLinkTarget::LocalFile(path)) => Some(path),
            _ => None,
        }
    }

    #[test]
    fn resolves_relative_markdown_file() {
        assert_eq!(local("notes/other.md"), Some(base().join("notes/other.md")));
    }

    #[test]
    fn resolves_parent_relative_reference() {
        let expected = base().parent().unwrap().join("readme.md");
        assert_eq!(local("../readme.md"), Some(expected));
    }

    #[test]
    fn resolves_dot_relative_reference() {
        assert_eq!(local("./other.md"), Some(base().join("other.md")));
    }

    #[test]
    fn percent_decodes_escaped_spaces() {
        assert_eq!(local("my%20notes.md"), Some(base().join("my notes.md")));
    }

    #[test]
    fn percent_decodes_absolute_path_without_base_dir() {
        let reference = base().join("my%20notes.md").to_string_lossy().to_string();
        assert_eq!(
            resolve_markdown_link(&reference, None),
            Some(MarkdownLinkTarget::LocalFile(base().join("my notes.md")))
        );
    }

    #[test]
    fn strips_the_fragment_from_a_local_reference() {
        assert_eq!(local("other.md#section"), Some(base().join("other.md")));
    }

    #[test]
    fn resolves_absolute_path_without_base_dir() {
        let absolute = base().join("other.md");
        let reference = absolute.to_string_lossy().to_string();
        assert_eq!(
            resolve_markdown_link(&reference, None),
            Some(MarkdownLinkTarget::LocalFile(absolute))
        );
    }

    #[test]
    fn resolves_file_url_to_a_local_path() {
        let absolute = base().join("other.md");
        let url = Url::from_file_path(&absolute).unwrap().to_string();
        assert_eq!(
            resolve_markdown_link(&url, None),
            Some(MarkdownLinkTarget::LocalFile(absolute))
        );
    }

    #[test]
    fn classifies_http_links_as_web() {
        assert_eq!(
            resolve_markdown_link("https://example.com/a", Some(&base())),
            Some(MarkdownLinkTarget::Web("https://example.com/a".to_string()))
        );
    }

    #[test]
    fn classifies_mailto_links_as_web() {
        assert_eq!(
            resolve_markdown_link("mailto:someone@example.com", None),
            Some(MarkdownLinkTarget::Web(
                "mailto:someone@example.com".to_string()
            ))
        );
    }

    #[test]
    fn upgrades_protocol_relative_links_to_https() {
        assert_eq!(
            resolve_markdown_link("//example.com/a", None),
            Some(MarkdownLinkTarget::Web("https://example.com/a".to_string()))
        );
    }

    #[test]
    fn classifies_in_document_anchors() {
        assert_eq!(
            resolve_markdown_link("#heading", Some(&base())),
            Some(MarkdownLinkTarget::Anchor)
        );
    }

    #[test]
    fn relative_reference_without_base_dir_is_unresolvable() {
        assert_eq!(resolve_markdown_link("other.md", None), None);
    }

    #[test]
    fn empty_reference_is_unresolvable() {
        assert_eq!(resolve_markdown_link("   ", Some(&base())), None);
    }

    #[test]
    fn single_letter_scheme_is_treated_as_a_drive_letter() {
        // Only meaningful on Windows, but the classification must not send a
        // path to the system browser on any platform.
        assert!(!matches!(
            resolve_markdown_link(r"C:\docs\other.md", None),
            Some(MarkdownLinkTarget::Web(_) | MarkdownLinkTarget::OtherScheme(_))
        ));
    }

    #[test]
    fn trusted_scheme_match_is_case_insensitive() {
        assert_eq!(
            resolve_markdown_link("HTTPS://example.com", None),
            Some(MarkdownLinkTarget::Web("HTTPS://example.com".to_string()))
        );
    }

    #[test]
    fn classifies_protocol_handler_links_as_other_scheme() {
        for reference in [
            "ms-msdt:/id PCWDiagnostic",
            "search-ms:query=x",
            "smb://host/share/file.md",
            "vscode://file/tmp/x",
            "ftp://example.com/file",
            "javascript:alert(1)",
        ] {
            assert_eq!(
                resolve_markdown_link(reference, Some(&base())),
                Some(MarkdownLinkTarget::OtherScheme(reference.to_string())),
                "{reference}"
            );
        }
    }

    #[test]
    fn describes_web_links_by_their_url() {
        assert_eq!(
            describe_markdown_link("//example.com/a", None),
            "https://example.com/a"
        );
    }

    #[test]
    fn describes_other_scheme_links_by_their_url() {
        assert_eq!(
            describe_markdown_link("vscode://file/tmp/x", Some(&base())),
            "vscode://file/tmp/x"
        );
    }

    #[test]
    fn describes_local_links_by_their_resolved_path() {
        assert_eq!(
            describe_markdown_link("notes/other.md", Some(&base())),
            base().join("notes").join("other.md").display().to_string()
        );
    }

    #[test]
    fn describes_anchors_and_unresolvable_links_as_written() {
        assert_eq!(
            describe_markdown_link(" #heading ", Some(&base())),
            "#heading"
        );
        assert_eq!(describe_markdown_link("other.md", None), "other.md");
    }

    #[cfg(windows)]
    #[test]
    fn describes_network_links_as_not_opened() {
        assert_eq!(
            describe_markdown_link(r"\\host\share\x.md", Some(&base())),
            r"\\host\share\x.md (network share, not opened)"
        );
    }

    #[test]
    fn local_paths_are_not_network_paths() {
        assert!(!is_network_path(&base().join("other.md")));
    }

    #[cfg(windows)]
    #[test]
    fn classifies_unc_reference_as_network_file() {
        assert!(matches!(
            resolve_markdown_link(r"\\host\share\x.md", Some(&base())),
            Some(MarkdownLinkTarget::NetworkFile(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn classifies_file_url_with_host_as_network_file() {
        assert!(matches!(
            resolve_markdown_link("file://host/share/x.md", None),
            Some(MarkdownLinkTarget::NetworkFile(_))
        ));
    }

    #[cfg(windows)]
    #[test]
    fn detects_windows_network_and_device_prefixes() {
        assert!(is_network_path(Path::new(r"\\host\share\x.md")));
        assert!(is_network_path(Path::new(r"\\?\UNC\host\share\x.md")));
        assert!(is_network_path(Path::new(r"\\.\pipe\name")));
        assert!(!is_network_path(Path::new(r"\\?\C:\docs\x.md")));
    }
}
