/// CLDR plural category of a count, also the sub-key a plural translation uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    /// Singular forms (`1 match`, and `0 correspondance` in French)
    One,
    /// Every other count
    Other,
}

impl PluralCategory {
    /// Every category, the sub-keys an English plural entry must define.
    pub const ALL: [Self; 2] = [Self::One, Self::Other];

    /// Name of the sub-key holding this category's text.
    ///
    /// ### Returns
    /// - `&'static str`: `"one"` or `"other"`
    #[must_use]
    pub fn key_suffix(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Other => "other",
        }
    }
}

/// Plural rule of a language: maps a count to its category.
pub(crate) type PluralRule = fn(usize) -> PluralCategory;

/// CLDR integer rule shared by English, German and Spanish: `one` for exactly 1.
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

/// CLDR integer rule for French: `one` for 0 and 1.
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

/// Plural rule of a locale, looked up by its language subtag.
///
/// ### Description
/// Only integer counts are covered. The CLDR `many` category of French and
/// Spanish applies to compact large numbers (`1 M`), which Fulgur never shows.
///
/// ### Arguments
/// - `locale`: A locale code such as `fr` or `fr-CA`
///
/// ### Returns
/// - `Some(PluralRule)`: The rule for the locale's language
/// - `None`: Fulgur has no rule for that language yet
pub(crate) fn plural_rule(locale: &str) -> Option<PluralRule> {
    match locale.split('-').next().unwrap_or_default() {
        "en" | "de" | "es" => Some(one_if_exactly_one),
        "fr" => Some(one_if_zero_or_one),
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
    fn english_german_spanish_use_one_only_for_one() {
        for locale in ["en", "de", "es", "en-GB"] {
            assert_eq!(plural_category(locale, 0), PluralCategory::Other);
            assert_eq!(plural_category(locale, 1), PluralCategory::One);
            assert_eq!(plural_category(locale, 2), PluralCategory::Other);
        }
    }

    #[test]
    fn french_uses_one_for_zero_and_one() {
        for locale in ["fr", "fr-CA"] {
            assert_eq!(plural_category(locale, 0), PluralCategory::One);
            assert_eq!(plural_category(locale, 1), PluralCategory::One);
            assert_eq!(plural_category(locale, 2), PluralCategory::Other);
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
