/// A user interface language Fulgur ships a translation file for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocaleInfo {
    /// BCP 47 code, also the name of the file under `locales/` (`"en"`)
    pub code: &'static str,
    /// Name of the language in itself (`"English"`, `"Français"`), never translated
    pub native_name: &'static str,
}

/// Every language a user can pick, in the order the settings list shows them.
pub const SUPPORTED_LOCALES: &[LocaleInfo] = &[LocaleInfo {
    code: "en",
    native_name: "English",
}];

/// Locale used when neither the user nor the operating system names a supported one.
pub const DEFAULT_LOCALE: &str = "en";

/// The pseudo-locale, accepted in debug builds only and never listed in `SUPPORTED_LOCALES`.
pub const PSEUDO_LOCALE: &str = "en-XA";

/// Environment variable that overrides the language for one launch.
pub const LOCALE_ENV_VAR: &str = "FULGUR_LOCALE";

/// Clean an OS or user language tag into BCP 47 form.
///
/// ### Arguments
/// - `tag`: A tag such as `fr-CA`, `fr_CA.UTF-8` or `de_DE@euro`
///
/// ### Returns
/// - `Some(String)`: The tag with `_` turned into `-` and any encoding or modifier suffix removed
/// - `None`: The tag names no language (empty, `C` or `POSIX`)
fn normalize_tag(tag: &str) -> Option<String> {
    let without_suffix = tag.trim().split(['.', '@']).next().unwrap_or_default();
    if without_suffix.is_empty()
        || without_suffix.eq_ignore_ascii_case("C")
        || without_suffix.eq_ignore_ascii_case("POSIX")
    {
        return None;
    }
    Some(without_suffix.replace('_', "-"))
}

/// Find the supported locale a language tag asks for.
///
/// ### Description
/// Follows RFC 4647 lookup: the whole tag is tried first, then it is shortened one
/// subtag at a time (`fr-CA` then `fr`), so a regional variant falls back to its
/// language before the next preferred language is considered. A debug build also
/// accepts `PSEUDO_LOCALE` as is; a release build shortens it to `en` like any tag.
///
/// ### Arguments
/// - `tag`: A language tag, in any of the forms `normalize_tag` accepts
///
/// ### Returns
/// - `Some(&'static str)`: The code of the matching supported locale
/// - `None`: No supported locale matches the tag or any of its prefixes
fn match_supported(tag: &str) -> Option<&'static str> {
    let normalized = normalize_tag(tag)?;
    if cfg!(debug_assertions) && normalized.eq_ignore_ascii_case(PSEUDO_LOCALE) {
        return Some(PSEUDO_LOCALE);
    }
    let mut candidate = normalized.as_str();
    loop {
        if let Some(info) = SUPPORTED_LOCALES
            .iter()
            .find(|info| info.code.eq_ignore_ascii_case(candidate))
        {
            return Some(info.code);
        }
        candidate = &candidate[..candidate.rfind('-')?];
    }
}

/// Choose the user interface locale.
///
/// ### Arguments
/// - `explicit`: Languages the user asked for, highest priority first (the
///   `FULGUR_LOCALE` override, then the setting); an unsupported one is skipped
/// - `os_locales`: The operating system's preferred languages, in order
///
/// ### Returns
/// - `&'static str`: The first supported match, explicit choices before OS ones, or
///   `DEFAULT_LOCALE` when nothing matches
pub fn resolve_locale(explicit: &[&str], os_locales: &[String]) -> &'static str {
    explicit
        .iter()
        .copied()
        .chain(os_locales.iter().map(String::as_str))
        .find_map(match_supported)
        .unwrap_or(DEFAULT_LOCALE)
}

/// Make a locale the active one for Fulgur and gpui-component.
///
/// ### Description
/// Both crates read the global inside `rust-i18n`, so the first call is enough
/// while they share its version; the second keeps gpui-component in step if they
/// ever diverge.
///
/// ### Arguments
/// - `code`: The locale to activate, normally one returned by `resolve_locale`
pub fn apply_locale(code: &str) {
    rust_i18n::set_locale(code);
    gpui_kit::component::set_locale(code);
    log::info!("User interface language: {code}");
}

/// Pick and activate the startup locale.
///
/// ### Arguments
/// - `preference`: The language chosen in the settings, `None` to follow the OS
pub fn init_locale(preference: Option<&str>) {
    let env_override = std::env::var(LOCALE_ENV_VAR).ok();
    let explicit: Vec<&str> = env_override
        .as_deref()
        .into_iter()
        .chain(preference)
        .collect();
    for unsupported in explicit.iter().filter(|tag| match_supported(tag).is_none()) {
        log::warn!("Unsupported user interface language '{unsupported}', ignoring it");
    }
    let os_locales: Vec<String> = sys_locale::get_locales().collect();
    apply_locale(resolve_locale(&explicit, &os_locales));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(tags: &[&str]) -> Vec<String> {
        tags.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn explicit_supported_choice_wins_over_os() {
        assert_eq!(resolve_locale(&["en"], &os(&["fr-FR"])), "en");
    }

    #[test]
    fn unsupported_explicit_choice_falls_back_to_os() {
        assert_eq!(resolve_locale(&["xx"], &os(&["en-GB"])), "en");
    }

    #[test]
    fn posix_locale_with_encoding_resolves_to_its_language() {
        assert_eq!(resolve_locale(&[], &os(&["en_US.UTF-8"])), "en");
        assert_eq!(resolve_locale(&[], &os(&["en_IE@euro"])), "en");
    }

    #[test]
    fn regional_tag_falls_back_to_its_language() {
        assert_eq!(match_supported("en-Latn-US"), Some("en"));
        assert_eq!(match_supported("EN-us"), Some("en"));
    }

    #[test]
    fn c_and_posix_name_no_language() {
        assert_eq!(normalize_tag("C"), None);
        assert_eq!(normalize_tag("POSIX"), None);
        assert_eq!(normalize_tag("C.UTF-8"), None);
        assert_eq!(normalize_tag(""), None);
    }

    #[test]
    fn nothing_supported_gives_the_default() {
        assert_eq!(resolve_locale(&[], &os(&["C", "ja-JP"])), DEFAULT_LOCALE);
        assert_eq!(resolve_locale(&[], &[]), DEFAULT_LOCALE);
    }

    #[test]
    fn pseudo_locale_is_kept_in_debug_builds_only() {
        let expected = if cfg!(debug_assertions) {
            PSEUDO_LOCALE
        } else {
            "en"
        };
        assert_eq!(resolve_locale(&["en_xa"], &os(&["fr-FR"])), expected);
    }

    #[test]
    fn unsupported_language_never_matches_by_prefix_of_another() {
        assert_eq!(match_supported("eo"), None);
        assert_eq!(match_supported("enx"), None);
    }
}
