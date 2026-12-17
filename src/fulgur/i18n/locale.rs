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

/// Settings list entry of the pseudo-locale, offered in debug builds only.
static PSEUDO_LOCALE_INFO: LocaleInfo = LocaleInfo {
    code: PSEUDO_LOCALE,
    native_name: "Pseudo (en-XA)",
};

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

/// List the languages the settings dropdown offers.
///
/// ### Returns
/// - `impl Iterator<Item = &'static LocaleInfo>`: `SUPPORTED_LOCALES` in order, then
///   the pseudo-locale in a debug build
pub fn selectable_locales() -> impl Iterator<Item = &'static LocaleInfo> {
    SUPPORTED_LOCALES
        .iter()
        .chain(cfg!(debug_assertions).then_some(&PSEUDO_LOCALE_INFO))
}

/// Find the name a language is listed under in the settings.
///
/// ### Arguments
/// - `code`: A locale code, compared without regard to case
///
/// ### Returns
/// - `Some(&'static str)`: The endonym of a selectable locale (`"English"`)
/// - `None`: No selectable locale has this exact code
#[must_use]
pub fn locale_native_name(code: &str) -> Option<&'static str> {
    selectable_locales()
        .find(|info| info.code.eq_ignore_ascii_case(code))
        .map(|info| info.native_name)
}

/// Tell whether a language tag resolves to a locale Fulgur can display.
///
/// ### Arguments
/// - `tag`: A language tag, such as a `ui_language` setting value
///
/// ### Returns
/// - `bool`: `true` when the tag or one of its prefixes is supported (`en-GB` is)
#[must_use]
pub fn is_supported_locale(tag: &str) -> bool {
    match_supported(tag).is_some()
}

/// Read the operating system's preferred languages, in order.
///
/// ### Returns
/// - `Vec<String>`: The OS language tags, possibly empty
fn os_locales() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// Choose the locale the operating system's languages lead to.
///
/// ### Returns
/// - `&'static str`: The locale "System" stands for in the settings
#[must_use]
pub fn system_locale() -> &'static str {
    resolve_locale(&[], &os_locales())
}

/// Choose the locale for a `ui_language` setting value.
///
/// ### Description
/// Unlike `init_locale`, ignores `FULGUR_LOCALE`: a language picked in the
/// settings while the app runs wins over the override given at launch.
///
/// ### Arguments
/// - `preference`: The setting value, `None` to follow the OS
///
/// ### Returns
/// - `&'static str`: The supported locale to activate
#[must_use]
pub fn locale_for_preference(preference: Option<&str>) -> &'static str {
    let explicit: Vec<&str> = preference.into_iter().collect();
    resolve_locale(&explicit, &os_locales())
}

/// Get the active locale code.
///
/// ### Returns
/// - `String`: The code last passed to `apply_locale`, `"en"` before any
#[must_use]
pub fn active_locale() -> String {
    rust_i18n::locale().to_string()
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
/// ### Description
/// `FULGUR_LOCALE` comes first, then the setting, then the OS languages. An
/// unsupported setting is reported by `Settings::validate`, so only an unsupported
/// override is reported here.
///
/// ### Arguments
/// - `preference`: The language chosen in the settings, `None` to follow the OS
pub fn init_locale(preference: Option<&str>) {
    let env_override = std::env::var(LOCALE_ENV_VAR).ok();
    if let Some(tag) = env_override.as_deref()
        && !is_supported_locale(tag)
    {
        log::warn!("Unsupported {LOCALE_ENV_VAR} language '{tag}', ignoring it");
    }
    let explicit: Vec<&str> = env_override
        .as_deref()
        .into_iter()
        .chain(preference)
        .collect();
    apply_locale(resolve_locale(&explicit, &os_locales()));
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
    fn selectable_locales_add_the_pseudo_locale_in_debug_builds_only() {
        let codes: Vec<&str> = selectable_locales().map(|info| info.code).collect();
        let mut expected: Vec<&str> = SUPPORTED_LOCALES.iter().map(|info| info.code).collect();
        if cfg!(debug_assertions) {
            expected.push(PSEUDO_LOCALE);
        }
        assert_eq!(codes, expected);
    }

    #[test]
    fn native_name_needs_an_exact_selectable_code() {
        assert_eq!(locale_native_name("EN"), Some("English"));
        assert_eq!(locale_native_name("en-GB"), None);
        assert!(is_supported_locale("en-GB"));
        assert!(!is_supported_locale("xx"));
    }

    #[test]
    fn unsupported_language_never_matches_by_prefix_of_another() {
        assert_eq!(match_supported("eo"), None);
        assert_eq!(match_supported("enx"), None);
    }
}
