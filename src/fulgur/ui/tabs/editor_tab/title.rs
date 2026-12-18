//! The title of an editor tab, kept apart from its wording so that a default
//! title follows the active language instead of the one it was created in.

use crate::fulgur::i18n::ts;
use crate::fulgur::ui::components_utils::UNTITLED;
use gpui_kit::SharedString;

/// The title of an editor tab
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabTitle {
    /// A default title, worded at display time, optionally numbered
    Untitled(Option<u64>),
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
    ///   (`"Untitled"` or `"Untitled <number>"`), `Named` otherwise
    pub fn from_persisted(stored: &str) -> Self {
        if stored == UNTITLED {
            return Self::Untitled(None);
        }
        stored
            .strip_prefix(UNTITLED)
            .and_then(|rest| rest.strip_prefix(' '))
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
            .map_or_else(
                || Self::named(stored.to_string()),
                |n| Self::Untitled(Some(n)),
            )
    }

    /// The language-independent form written to the session database
    ///
    /// ### Returns
    /// - `String`: The canonical English default title, or the name verbatim
    pub fn persisted(&self) -> String {
        match self {
            Self::Untitled(None) => UNTITLED.to_string(),
            Self::Untitled(Some(number)) => format!("{UNTITLED} {number}"),
            Self::Named(name) => name.to_string(),
        }
    }

    /// The title as shown to the user, in the active language
    ///
    /// ### Returns
    /// - `SharedString`: The translated default title, or the name verbatim
    pub fn display(&self) -> SharedString {
        match self {
            Self::Untitled(None) => ts!("tab.untitled"),
            Self::Untitled(Some(number)) => ts!("tab.untitled_numbered", number = number),
            Self::Named(name) => name.clone(),
        }
    }

    /// Whether this is a default title
    ///
    /// ### Returns
    /// - `bool`: `true` for `Untitled`, `false` for `Named`
    pub fn is_untitled(&self) -> bool {
        matches!(self, Self::Untitled(_))
    }

    /// The name of a named title
    ///
    /// ### Returns
    /// - `Some(&SharedString)`: The name of a `Named` title
    /// - `None`: For a default title
    pub fn name(&self) -> Option<&SharedString> {
        match self {
            Self::Named(name) => Some(name),
            Self::Untitled(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TabTitle;

    #[test]
    fn canonical_default_titles_round_trip_as_untitled() {
        for title in [TabTitle::Untitled(None), TabTitle::Untitled(Some(12))] {
            assert_eq!(TabTitle::from_persisted(&title.persisted()), title);
        }
        assert_eq!(
            TabTitle::from_persisted("Untitled 3"),
            TabTitle::Untitled(Some(3))
        );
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
            TabTitle::Untitled(Some(4)).display().as_ref(),
            rust_i18n::t!("tab.untitled_numbered", locale = "en", number = 4)
        );
        assert_eq!(TabTitle::named("todo.txt").display(), "todo.txt");
    }
}
