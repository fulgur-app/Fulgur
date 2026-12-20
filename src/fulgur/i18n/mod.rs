//! User interface translations.
//!
//! Every user-facing string goes through [`ts!`] (or [`tp!`] when it depends on a
//! count), whose keys live in `locales/en.yml`. The active locale is one
//! process-wide value shared with gpui-component, chosen at startup by
//! [`init_locale`]. Log messages stay in English. Debug builds also accept the
//! `en-XA` pseudo-locale (see `pseudo.rs`).

mod locale;
mod number;
mod plural;
mod pseudo;

#[cfg(test)]
mod tests;

pub use locale::{
    DEFAULT_LOCALE, LOCALE_ENV_VAR, LocaleInfo, PSEUDO_LOCALE, SUPPORTED_LOCALES, active_locale,
    apply_locale, init_locale, is_supported_locale, locale_for_preference, locale_native_name,
    resolve_locale, selectable_locales, system_locale,
};
pub use number::format_count;
pub use plural::{PluralCategory, plural_category, plural_key};
pub use pseudo::{is_pseudo_locale_active, pseudo_localize};

/// Translate a key and fill its placeholders, the shared body of `ts!` and `tp!`.
macro_rules! translate {
    ($key:expr $(, $name:ident = $value:expr)*) => {
        if $crate::fulgur::i18n::is_pseudo_locale_active() {
            $crate::fulgur::i18n::pseudo_localize(
                &rust_i18n::t!($key),
                &[$(stringify!($name)),*],
                &[$(::std::string::ToString::to_string(&$value)),*],
            )
        } else {
            ::gpui_kit::SharedString::from(rust_i18n::t!($key $(, $name = $value)*))
        }
    };
}

/// Translate a key into the active locale, as a `SharedString`.
///
/// Takes a key, then `name = value` arguments that fill the matching `%{name}`
/// placeholders.
///
/// ```ignore
/// ts!("search.no_matches")
/// ts!("search.match_position", current = 2, total = 5)
/// ```
macro_rules! ts {
    ($key:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::fulgur::i18n::translate!($key $(, $name = $value)*)
    };
}

/// Translate a plural key for a count into the active locale, as a `SharedString`.
///
/// The key names a group whose sub-keys are plural categories (`one`, `other`);
/// the active locale's rule picks one. The count also fills the `%{count}`
/// placeholder, grouped by the locale's thousands separator (`12,345`), and extra
/// `name = value` arguments fill the others.
///
/// ```ignore
/// tp!("search.match_count", matches.len())
/// ```
macro_rules! tp {
    ($key:literal, $count:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        let count: usize = $count;
        let locale = rust_i18n::locale();
        let key = $crate::fulgur::i18n::plural_key($key, &locale, count);
        let formatted_count = $crate::fulgur::i18n::format_count(&locale, count);
        $crate::fulgur::i18n::translate!(key.as_str(), count = formatted_count $(, $name = $value)*)
    }};
}

pub(crate) use {tp, translate, ts};
