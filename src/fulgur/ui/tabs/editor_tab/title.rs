//! The title of an editor tab, kept apart from its wording so that a default
//! title follows the active language instead of the one it was created in.

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::components_utils::UNTITLED;
use gpui_kit::SharedString;

/// The title of an editor tab
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabTitle {
    /// A default title, worded at display time
    Untitled,
    /// A title chosen by the user or taken from a file name
    Named(SharedString),
}

impl TabTitle {
    /// Build a title from a name chosen by the user or taken from a file
    ///
    /// ### Arguments
    /// - `name`: The name to display, kept verbatim
    ///
    /// ### Returns
    /// - `TabTitle`: The `Named` title
    pub fn named(name: impl Into<SharedString>) -> Self {
        Self::Named(name.into())
    }

    /// Read a title back from its persisted form
    ///
    /// ### Arguments
    /// - `stored`: The text written by `persisted`, or a file name received
    ///   from another device
    ///
    /// ### Returns
    /// - `TabTitle`: `Untitled` when `stored` is the canonical default
    ///   (`"Untitled"`, or the `"Untitled <number>"` written by older
    ///   releases), `Named` otherwise
    pub fn from_persisted(stored: &str) -> Self {
        if stored == UNTITLED || is_legacy_numbered_default(stored) {
            Self::Untitled
        } else {
            Self::named(stored.to_string())
        }
    }

    /// The language-independent form written to the session database
    ///
    /// ### Returns
    /// - `String`: The canonical English default title, or the name verbatim
    pub fn persisted(&self) -> String {
        match self {
            Self::Untitled => UNTITLED.to_string(),
            Self::Named(name) => name.to_string(),
        }
    }

    /// The title as shown to the user, in the active language
    ///
    /// ### Returns
    /// - `SharedString`: The translated default title, or the name verbatim
    pub fn display(&self) -> SharedString {
        match self {
            Self::Untitled => ts!("tab.untitled"),
            Self::Named(name) => name.clone(),
        }
    }

    /// Whether this is a default title
    ///
    /// ### Returns
    /// - `bool`: `true` for `Untitled`, `false` for `Named`
    pub fn is_untitled(&self) -> bool {
        matches!(self, Self::Untitled)
    }

    /// The name of a named title
    ///
    /// ### Returns
    /// - `Some(&SharedString)`: The name of a `Named` title
    /// - `None`: For a default title
    pub fn name(&self) -> Option<&SharedString> {
        match self {
            Self::Named(name) => Some(name),
            Self::Untitled => None,
        }
    }
}

/// Whether a stored title is the numbered default title of an older release
///
/// ### Arguments
/// - `stored`: The persisted title
///
/// ### Returns
/// - `bool`: `true` for `"Untitled <digits>"`, `false` otherwise
fn is_legacy_numbered_default(stored: &str) -> bool {
    stored
        .strip_prefix(UNTITLED)
        .and_then(|rest| rest.strip_prefix(' '))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::TabTitle;

    #[test]
    fn default_title_round_trips_as_untitled() {
        assert_eq!(TabTitle::Untitled.persisted(), "Untitled");
        assert_eq!(
            TabTitle::from_persisted(&TabTitle::Untitled.persisted()),
            TabTitle::Untitled
        );
    }

    #[test]
    fn legacy_numbered_default_titles_become_untitled() {
        for stored in ["Untitled 3", "Untitled 12"] {
            assert_eq!(TabTitle::from_persisted(stored), TabTitle::Untitled);
        }
    }

    #[test]
    fn other_titles_stay_named() {
        for stored in [
            "notes.md",
            "Untitled draft",
            "Untitled ",
            "Untitled 3a",
            "Untitled3",
            "",
        ] {
            assert_eq!(TabTitle::from_persisted(stored), TabTitle::named(stored));
        }
    }

    #[test]
    fn display_words_default_titles_and_keeps_names() {
        assert_eq!(
            TabTitle::Untitled.display().as_ref(),
            rust_i18n::t!("tab.untitled", locale = "en")
        );
        assert_eq!(TabTitle::named("todo.txt").display(), "todo.txt");
    }
}
