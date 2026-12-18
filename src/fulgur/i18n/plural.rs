/// CLDR plural category of a count, also the sub-key a plural translation uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    /// Singular forms (`1 match`, and `0 correspondance` in French)
    One,
    /// Small counts in Slavic and Romanian rules (`2 pliki`, `2 fișiere`)
    Few,
    /// Larger counts in Slavic rules (`5 plików`)
    Many,
    /// Every other count
    Other,
}

impl PluralCategory {
    /// Every category, in CLDR order. A plural entry defines only the ones its
    /// language's rule gives (`one` and `other` in English).
    pub const ALL: [Self; 4] = [Self::One, Self::Few, Self::Many, Self::Other];

    /// Name of the sub-key holding this category's text.
    ///
    /// ### Returns
    /// - `&'static str`: `"one"`, `"few"`, `"many"` or `"other"`
    #[must_use]
    pub fn key_suffix(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }
}

/// Plural rule of a language: maps a count to its category.
pub(crate) type PluralRule = fn(usize) -> PluralCategory;

/// CLDR integer rule shared by English, German, Spanish and Italian: `one` for exactly 1.
///
/// ### Arguments
/// - `count`: The number being described
///
/// ### Returns
/// - `PluralCategory`: `One` for 1, `Other` otherwise
fn one_if_exactly_one(count: usize) -> PluralCategory {
    if count == 1 {
        PluralCategory::One
    } else {
        PluralCategory::Other
    }
}

/// CLDR integer rule shared by French and Portuguese: `one` for 0 and 1.
///
/// ### Arguments
/// - `count`: The number being described
///
/// ### Returns
/// - `PluralCategory`: `One` for 0 and 1, `Other` otherwise
fn one_if_zero_or_one(count: usize) -> PluralCategory {
    if count <= 1 {
        PluralCategory::One
    } else {
        PluralCategory::Other
    }
}

/// CLDR integer rule for languages without plural forms (Japanese, Chinese).
///
/// ### Arguments
/// - `_count`: The number being described, which never changes the text
///
/// ### Returns
/// - `PluralCategory`: Always `Other`
fn always_other(_count: usize) -> PluralCategory {
    PluralCategory::Other
}

/// CLDR integer rule for Polish.
///
/// ### Arguments
/// - `count`: The number being described
///
/// ### Returns
/// - `PluralCategory`: `One` for 1, `Few` when the last digit is 2 to 4 but the
///   last two are not 12 to 14 (`22 pliki`), `Many` otherwise (`5 plików`, `12 plików`)
fn polish(count: usize) -> PluralCategory {
    let (last_digit, last_two_digits) = (count % 10, count % 100);
    if count == 1 {
        PluralCategory::One
    } else if (2..=4).contains(&last_digit) && !(12..=14).contains(&last_two_digits) {
        PluralCategory::Few
    } else {
        PluralCategory::Many
    }
}

/// CLDR integer rule for Romanian.
///
/// ### Arguments
/// - `count`: The number being described
///
/// ### Returns
/// - `PluralCategory`: `One` for 1, `Few` for 0 and when the last two digits are
///   1 to 19 (`2 fișiere`, `101 fișiere`), `Other` otherwise (`20 de fișiere`)
fn romanian(count: usize) -> PluralCategory {
    if count == 1 {
        PluralCategory::One
    } else if count == 0 || (1..=19).contains(&(count % 100)) {
        PluralCategory::Few
    } else {
        PluralCategory::Other
    }
}

/// Plural rule of a locale, looked up by its language subtag.
///
/// ### Description
/// Only integer counts are covered. The CLDR `many` category of French, Spanish,
/// Italian and Portuguese applies to compact large numbers (`1 M`), which Fulgur
/// never shows.
///
/// ### Arguments
/// - `locale`: A locale code such as `fr` or `fr-CA`
///
/// ### Returns
/// - `Some(PluralRule)`: The rule for the locale's language
/// - `None`: Fulgur has no rule for that language yet
pub(crate) fn plural_rule(locale: &str) -> Option<PluralRule> {
    match locale.split('-').next().unwrap_or_default() {
        "en" | "de" | "es" | "it" => Some(one_if_exactly_one),
        "fr" | "pt" => Some(one_if_zero_or_one),
        "ja" | "zh" => Some(always_other),
        "pl" => Some(polish),
        "ro" => Some(romanian),
        _ => None,
    }
}

/// Plural category of a count in a locale.
///
/// ### Arguments
/// - `locale`: The locale the text is shown in
/// - `count`: The number being described
///
/// ### Returns
/// - `PluralCategory`: The category the locale's rule gives, the English one for a
///   language without a rule
#[must_use]
pub fn plural_category(locale: &str, count: usize) -> PluralCategory {
    plural_rule(locale).unwrap_or(one_if_exactly_one)(count)
}

/// Full translation key of a plural entry for a count.
///
/// ### Arguments
/// - `base`: The plural entry's key (`search.match_count`)
/// - `locale`: The locale the text is shown in
/// - `count`: The number being described
///
/// ### Returns
/// - `String`: The key of the category's text (`search.match_count.other`)
#[must_use]
pub fn plural_key(base: &str, locale: &str, count: usize) -> String {
    format!("{base}.{}", plural_category(locale, count).key_suffix())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_german_spanish_italian_use_one_only_for_one() {
        for locale in ["en", "de", "es", "it", "en-GB"] {
            assert_eq!(plural_category(locale, 0), PluralCategory::Other);
            assert_eq!(plural_category(locale, 1), PluralCategory::One);
            assert_eq!(plural_category(locale, 2), PluralCategory::Other);
        }
    }

    #[test]
    fn french_and_portuguese_use_one_for_zero_and_one() {
        for locale in ["fr", "fr-CA", "pt-BR"] {
            assert_eq!(plural_category(locale, 0), PluralCategory::One);
            assert_eq!(plural_category(locale, 1), PluralCategory::One);
            assert_eq!(plural_category(locale, 2), PluralCategory::Other);
        }
    }

    #[test]
    fn japanese_and_chinese_always_use_other() {
        for locale in ["ja", "zh-CN"] {
            for count in [0, 1, 2, 5] {
                assert_eq!(plural_category(locale, count), PluralCategory::Other);
            }
        }
    }

    #[test]
    fn polish_uses_few_for_two_to_four_outside_the_teens() {
        let category = |count| plural_category("pl", count);
        assert_eq!(category(1), PluralCategory::One);
        for count in [2, 3, 4, 22, 104] {
            assert_eq!(category(count), PluralCategory::Few, "{count}");
        }
        for count in [0, 5, 11, 12, 14, 21, 25, 112] {
            assert_eq!(category(count), PluralCategory::Many, "{count}");
        }
    }

    #[test]
    fn romanian_uses_few_for_zero_and_up_to_nineteen() {
        let category = |count| plural_category("ro", count);
        assert_eq!(category(1), PluralCategory::One);
        for count in [0, 2, 19, 101, 119] {
            assert_eq!(category(count), PluralCategory::Few, "{count}");
        }
        for count in [20, 25, 100, 120] {
            assert_eq!(category(count), PluralCategory::Other, "{count}");
        }
    }

    #[test]
    fn plural_key_appends_the_category() {
        assert_eq!(
            plural_key("search.match_count", "en", 1),
            "search.match_count.one"
        );
        assert_eq!(
            plural_key("search.match_count", "en", 7),
            "search.match_count.other"
        );
    }
}
