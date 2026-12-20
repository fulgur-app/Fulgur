/// Digit grouping of a locale, taken from its CLDR `latn` number symbols.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DigitGrouping {
    /// Text inserted between groups of three digits
    separator: &'static str,
    /// Fewest digits the leading group needs before any grouping applies
    /// (CLDR `minimumGroupingDigits`): 2 keeps `1234` whole in Spanish and Polish
    minimum_grouping_digits: usize,
}

/// Size of every digit group in the supported locales.
const GROUP_SIZE: usize = 3;

/// Digit grouping of a locale, looked up by its language subtag.
///
/// ### Arguments
/// - `locale`: A locale code such as `fr` or `pt-BR`
///
/// ### Returns
/// - `DigitGrouping`: The locale's separator and minimum grouping digits, the
///   English ones for a language without data
fn digit_grouping(locale: &str) -> DigitGrouping {
    let (separator, minimum_grouping_digits) = match locale.split('-').next().unwrap_or_default() {
        "de" | "it" | "pt" | "ro" => (".", 1),
        "es" => (".", 2),
        "fr" => ("\u{202F}", 1),
        "pl" => ("\u{00A0}", 2),
        _ => (",", 1),
    };
    DigitGrouping {
        separator,
        minimum_grouping_digits,
    }
}

/// Format a count with the digit grouping of a locale.
///
/// ### Arguments
/// - `locale`: The locale the count is shown in
/// - `count`: The number to format
///
/// ### Returns
/// - `String`: The count with its thousands grouped (`12,345` in English,
///   `12.345` in German, `12 345` with a narrow no-break space in French)
#[must_use]
pub fn format_count(locale: &str, count: usize) -> String {
    let digits = count.to_string();
    let grouping = digit_grouping(locale);
    if digits.len() < GROUP_SIZE + grouping.minimum_grouping_digits {
        return digits;
    }
    let leading_group_len = match digits.len() % GROUP_SIZE {
        0 => GROUP_SIZE,
        remainder => remainder,
    };
    let (leading_group, rest) = digits.split_at(leading_group_len);
    let mut formatted = String::with_capacity(digits.len() * 2);
    formatted.push_str(leading_group);
    for group in rest.as_bytes().chunks(GROUP_SIZE) {
        formatted.push_str(grouping.separator);
        formatted.extend(group.iter().map(|&digit| char::from(digit)));
    }
    formatted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_numbers_below_a_thousand_whole() {
        for locale in ["en", "fr", "de", "es", "pl", "ja"] {
            assert_eq!(format_count(locale, 0), "0");
            assert_eq!(format_count(locale, 7), "7");
            assert_eq!(format_count(locale, 999), "999");
        }
    }

    #[test]
    fn groups_thousands_with_the_locale_separator() {
        assert_eq!(format_count("en", 1_234), "1,234");
        assert_eq!(format_count("en-XA", 1_234_567), "1,234,567");
        assert_eq!(format_count("ja", 100_000), "100,000");
        assert_eq!(format_count("zh-CN", 12_345), "12,345");
        assert_eq!(format_count("de", 1_234_567), "1.234.567");
        assert_eq!(format_count("it", 1_000), "1.000");
        assert_eq!(format_count("pt-BR", 98_765), "98.765");
        assert_eq!(format_count("ro", 123_456), "123.456");
        assert_eq!(format_count("fr", 1_234_567), "1\u{202F}234\u{202F}567");
    }

    #[test]
    fn spanish_and_polish_group_only_from_five_digits() {
        assert_eq!(format_count("es", 1_234), "1234");
        assert_eq!(format_count("es", 12_345), "12.345");
        assert_eq!(format_count("pl", 9_999), "9999");
        assert_eq!(format_count("pl", 1_234_567), "1\u{00A0}234\u{00A0}567");
    }

    #[test]
    fn falls_back_to_english_grouping_for_unknown_languages() {
        assert_eq!(format_count("xx", 1_234), "1,234");
    }
}
