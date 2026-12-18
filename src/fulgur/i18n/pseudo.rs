//! The `en-XA` pseudo-locale, a debug-only accented English.
//!
//! Every string that goes through `ts!`/`tp!` comes out accented, padded by about
//! a third and bracketed (`Settings` becomes `[Šéţţîñĝš ~~~]`), so plain ASCII
//! text reveals a string that was never translated, a missing `]` reveals
//! truncation, and `[...][...]` reveals a sentence glued from fragments.

use super::locale::PSEUDO_LOCALE;
use gpui_kit::SharedString;

const PLAIN_LETTERS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ACCENTED_LETTERS: &str = "áƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇÐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ";

/// Share of the visible text length added as `~` padding, in percent.
const PADDING_PERCENT: usize = 35;

/// Tell whether `ts!`/`tp!` must produce pseudo-localized text.
///
/// ### Returns
/// - `bool`: `true` in a debug build whose active locale is `en-XA`, always `false`
///   in a release build
#[must_use]
pub fn is_pseudo_locale_active() -> bool {
    cfg!(debug_assertions) && *rust_i18n::locale() == *PSEUDO_LOCALE
}

/// Turn an ASCII letter into its accented look-alike.
///
/// ### Arguments
/// - `letter`: Any character
///
/// ### Returns
/// - `char`: The accented letter, or `letter` itself when it is not an ASCII letter
fn accent(letter: char) -> char {
    PLAIN_LETTERS
        .chars()
        .position(|plain| plain == letter)
        .and_then(|index| ACCENTED_LETTERS.chars().nth(index))
        .unwrap_or(letter)
}

/// Pseudo-localize an English template, leaving its placeholders untouched.
///
/// ### Arguments
/// - `template`: The English text, with `%{name}` placeholders not yet filled
///
/// ### Returns
/// - `String`: The accented text, padded with `~` and wrapped in brackets
fn pseudo_template(template: &str) -> String {
    let mut output = String::with_capacity(template.len() * 2 + 2);
    output.push('[');
    let mut visible_len = 0;
    let mut rest = template;
    while !rest.is_empty() {
        if rest.starts_with("%{")
            && let Some(end) = rest.find('}')
        {
            output.push_str(&rest[..=end]);
            rest = &rest[end + 1..];
            continue;
        }
        let mut chars = rest.chars();
        if let Some(character) = chars.next() {
            output.push(accent(character));
            visible_len += 1;
        }
        rest = chars.as_str();
    }
    let padding = (visible_len * PADDING_PERCENT).div_ceil(100);
    if padding > 0 {
        output.push(' ');
        output.extend(std::iter::repeat_n('~', padding));
    }
    output.push(']');
    output
}

/// Pseudo-localize an English template, then fill its placeholders.
///
/// ### Arguments
/// - `template`: The English text, with `%{name}` placeholders not yet filled
/// - `names`: The placeholder names, in the order of `values`
/// - `values`: The text each placeholder receives, inserted without accents
///
/// ### Returns
/// - `SharedString`: The text to display
#[must_use]
pub fn pseudo_localize(template: &str, names: &[&str], values: &[String]) -> SharedString {
    rust_i18n::replace_patterns(&pseudo_template(template), names, values).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plain_letter_has_one_accented_form() {
        assert_eq!(
            PLAIN_LETTERS.chars().count(),
            ACCENTED_LETTERS.chars().count()
        );
        assert!(ACCENTED_LETTERS.chars().all(|letter| !letter.is_ascii()));
    }

    #[test]
    fn text_is_accented_padded_and_bracketed() {
        assert_eq!(pseudo_template("Settings"), "[Šéţţîñĝš ~~~]");
    }

    #[test]
    fn non_letters_are_kept() {
        assert_eq!(pseudo_template("1, 2!"), "[1, 2! ~~]");
    }

    #[test]
    fn empty_text_is_only_brackets() {
        assert_eq!(pseudo_template(""), "[]");
    }

    #[test]
    fn placeholders_are_kept_and_filled_with_plain_values() {
        let text = pseudo_localize(
            "%{current} of %{total}",
            &["current", "total"],
            &["3".to_string(), "file.txt".to_string()],
        );
        assert_eq!(text.as_ref(), "[3 öƒ file.txt ~~]");
    }

    #[test]
    fn unclosed_placeholder_is_treated_as_text() {
        assert_eq!(pseudo_template("%{a"), "[%{á ~~]");
    }
}
