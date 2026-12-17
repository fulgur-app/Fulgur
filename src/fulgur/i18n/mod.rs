//! User interface translations.
//!
//! Every user-facing string goes through [`ts!`] (or [`tp!`] when it depends on a
//! count), whose keys live in `locales/en.yml`. The active locale is one
//! process-wide value shared with gpui-component, chosen at startup by
//! [`init_locale`]. Log messages stay in English.

mod locale;
mod plural;

#[cfg(test)]
mod tests;

pub use locale::{
    DEFAULT_LOCALE, LOCALE_ENV_VAR, LocaleInfo, SUPPORTED_LOCALES, apply_locale, init_locale,
    resolve_locale,
};
pub use plural::{PluralCategory, plural_category, plural_key};

/// Translate a key into the active locale, as a `SharedString`.
///
/// Accepts everything `rust_i18n::t!` accepts: a key, then `name = value`
/// arguments that fill the matching `%{name}` placeholders.
///
/// ```ignore
/// ts!("search.no_matches")
/// ts!("search.match_position", current = 2, total = 5)
/// ```
macro_rules! ts {
    ($($all:tt)*) => {
        ::gpui_kit::SharedString::from(rust_i18n::t!($($all)*))
    };
}

/// Translate a plural key for a count into the active locale, as a `SharedString`.
///
/// The key names a group whose sub-keys are plural categories (`one`, `other`);
/// the active locale's rule picks one. The count also fills the `%{count}`
/// placeholder, and extra `name = value` arguments fill the others.
///
/// ```ignore
/// tp!("search.match_count", matches.len())
/// ```
macro_rules! tp {
    ($key:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        let count: usize = $count;
        let key = $crate::fulgur::i18n::plural_key($key, &rust_i18n::locale(), count);
        ::gpui_kit::SharedString::from(
            rust_i18n::t!(key.as_str(), count = count $(, $name = $value)*),
        )
    }};
}

pub(crate) use {tp, ts};
