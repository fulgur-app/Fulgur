//! Structural guards over the translation files and the keys the code uses.
//!
//! Tests never call `set_locale`: the locale is a process-wide global and tests run
//! in parallel. A test that needs a language passes `locale = "xx"` to `t!`.

use super::plural::plural_rule;
use super::{DEFAULT_LOCALE, PSEUDO_LOCALE, PluralCategory, SUPPORTED_LOCALES};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Flattened keys and texts of every locale file, keyed by locale code.
type LocaleFiles = BTreeMap<String, BTreeMap<String, String>>;

/// File format marker of a locale file, loaded like a key but never one.
const FORMAT_VERSION_KEY: &str = "_version";

/// Translation macros whose first argument is a key.
const KEY_MACROS: [&str; 2] = ["ts", "t"];

/// Translation macro whose first argument is a plural group key.
const PLURAL_MACRO: &str = "tp";

/// Source paths, relative to `src/fulgur`, that guard 5 does not scan.
///
/// The `i18n` module names each language in that language ("Français"), and a
/// language's own name is never translated.
const UNSCANNED_UI_PATHS: [&str; 1] = ["i18n"];

/// Calls whose leading string literal would be user interface text.
const UI_TEXT_CALLS: [&str; 24] = [
    ".label(",
    "push_theme_error(",
    "new_field(",
    "status_bar_right_item_factory(",
    ".ok_text(",
    ".cancel_text(",
    ".tooltip_with_action(",
    "field_label(",
    "prompt: Some(",
    ".description(",
    ".accessibility_label(",
    ".aria_label(",
    "SettingPage::new(",
    "SettingItem::new(",
    ".title(",
    ".placeholder(",
    ".tooltip(",
    ".child(",
    ".menu(",
    ".menu_with_disabled(",
    ".submenu(",
    "PopupMenuItem::new(",
    "MenuItem::action(",
    "name: ",
];

/// Calls also used for element ids and test fixtures, whose literal is user
/// interface text only when it reads as a sentence (see `reads_as_sentence`):
/// notification and error messages.
const UI_SENTENCE_CALLS: [&str; 2] = ["SharedString::from(", "SharedString::from(format!("];

/// Calls taking an element id literal first, then an argument that would be user
/// interface text: the button factories, whose second argument is the tooltip.
const UI_TEXT_SECOND_ARGUMENT_CALLS: [&str; 1] = ["button_factory("];

/// Notification constructors taking the notification type, then the message: a
/// literal or `format!` literal there is user interface text when it reads as a
/// sentence (see `reads_as_sentence`).
const UI_MESSAGE_AFTER_TYPE_CALLS: [&str; 2] = [
    "AppNotification::background(",
    "AppNotification::foreground(",
];

/// Reads the literal a checked call receives, from the source right after its `(`.
type Extract = fn(&str) -> Option<&str>;

/// Literals allowed in those calls: brand names and file format names, never translated.
const ALLOWED_UI_LITERALS: [&str; 3] = ["Fulgur", "MD", "CSV"];

/// Directory, relative to `src/fulgur`, whose string constants are checked.
const CHECKED_CONSTANTS_DIR: &str = "ui";

/// Constants of `CHECKED_CONSTANTS_DIR` that look like text but are never translated:
/// an encoding name, the stored form of an untitled tab's title, and key contexts.
const ALLOWED_TEXT_CONSTANTS: [&str; 8] = [
    "UTF_8",
    "UNTITLED",
    "KEY_CONTEXT_INPUT",
    "KEY_CONTEXT_REMOTE_URL_COMBO",
    "KEY_CONTEXT_PATH_BROWSER",
    "SCOPED_BINDING_PREDICATE",
    "REMOTE_URL_COMBO_BINDING_PREDICATE",
    "PATH_BROWSER_BINDING_PREDICATE",
];

/// Keys the code passes to the translation macros.
#[derive(Default)]
struct UsedKeys {
    /// Keys read as one text, with the file and line of a use
    plain: BTreeMap<String, String>,
    /// Plural group keys, with the file and line of a use
    plural: BTreeMap<String, String>,
}

/// Load every file under `locales/` the way the `i18n!` macro does.
///
/// ### Returns
/// - `LocaleFiles`: Each locale's flattened keys and texts, without the format marker
fn load_locale_files() -> LocaleFiles {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/locales");
    let mut files = rust_i18n_support::try_load_locales(dir, |_| false, true)
        .unwrap_or_else(|e| panic!("failed to load the locale files: {e}"));
    for texts in files.values_mut() {
        texts.remove(FORMAT_VERSION_KEY);
    }
    files
}

/// Collect every `.rs` file below a directory.
///
/// ### Arguments
/// - `dir`: The directory to walk
/// - `files`: Receives the paths found
fn collect_rust_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {dir:?}: {e}"));
    for entry in entries {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// Read the string literal opening a macro's arguments.
///
/// ### Arguments
/// - `arguments`: The source text right after the macro's `(`
///
/// ### Returns
/// - `Some(&str)`: The literal's content, when the first argument is a plain literal
/// - `None`: The first argument is an expression (a computed key)
fn leading_string_literal(arguments: &str) -> Option<&str> {
    let rest = arguments.trim_start().strip_prefix('"')?;
    rest.find('"').map(|end| &rest[..end])
}

/// Read the string literal passed as one of a call's arguments.
///
/// ### Arguments
/// - `arguments`: The source text right after the call's `(`
/// - `index`: The zero-based position of the argument to read
///
/// ### Returns
/// - `Some(&str)`: The literal's content, when that argument and every one before
///   it are plain literals
/// - `None`: That argument or one before it is an expression
fn string_literal_argument(arguments: &str, index: usize) -> Option<&str> {
    let mut rest = arguments;
    for _ in 0..index {
        let skipped = leading_string_literal(rest)?;
        let after_literal = &rest.trim_start()[skipped.len() + 2..];
        rest = after_literal.trim_start().strip_prefix(',')?;
    }
    leading_string_literal(rest)
}

/// Read the message literal a notification constructor receives after its type.
///
/// ### Arguments
/// - `arguments`: The source text right after the constructor's `(`
///
/// ### Returns
/// - `Some(&str)`: The literal's content, when the first argument is a plain path
///   or variable and the second a literal or a `format!` literal
/// - `None`: The message is any other expression, such as a translation
fn message_after_type_argument(arguments: &str) -> Option<&str> {
    let (notification_type, message) = arguments.split_once(',')?;
    if notification_type.contains(['(', '"']) {
        return None;
    }
    let message = message.trim_start();
    leading_string_literal(message.strip_prefix("format!(").unwrap_or(message))
}

/// Read the string literal passed as the first or second argument of a call.
///
/// ### Arguments
/// - `arguments`: The source text right after the call's `(`
///
/// ### Returns
/// - `Some(&str)`: The second argument's literal, when the first is a literal too
/// - `None`: Either argument is an expression
fn second_string_literal_argument(arguments: &str) -> Option<&str> {
    string_literal_argument(arguments, 1)
}

/// Blank the comment lines of a source file, keeping its line numbers.
///
/// ### Arguments
/// - `source`: The file's content
///
/// ### Returns
/// - `String`: The content with every comment line emptied
fn without_comment_lines(source: &str) -> String {
    source
        .lines()
        .map(|line| {
            if line.trim_start().starts_with("//") {
                ""
            } else {
                line
            }
        })
        .flat_map(|line| [line, "\n"])
        .collect()
}

/// Find the translation keys used in one source file.
///
/// ### Arguments
/// - `source`: The file's content
/// - `origin`: The file's path, used to report a key's location
/// - `used`: Receives the keys found
fn scan_source(source: &str, origin: &str, used: &mut UsedKeys) {
    let code = without_comment_lines(source);
    let mut search_from = 0;
    while let Some(offset) = code[search_from..].find("!(") {
        let bang = search_from + offset;
        search_from = bang + 2;
        let name_start = code[..bang]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .map_or(0, |i| i + 1);
        let name = &code[name_start..bang];
        let Some(key) = leading_string_literal(&code[bang + 2..]) else {
            continue;
        };
        let line_number = code[..bang].matches('\n').count() + 1;
        let location = format!("{origin}:{line_number}");
        if name == PLURAL_MACRO {
            used.plural.entry(key.to_string()).or_insert(location);
        } else if KEY_MACROS.contains(&name) {
            used.plain.entry(key.to_string()).or_insert(location);
        }
    }
}

/// Find every translation key the crate's sources use.
///
/// ### Returns
/// - `UsedKeys`: The plain and plural keys, each with one location
fn used_keys() -> UsedKeys {
    let mut files = Vec::new();
    collect_rust_files(
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    // This file's samples exercise the scanner with keys that are not real.
    let this_file = Path::new("fulgur").join("i18n").join("tests.rs");
    let mut used = UsedKeys::default();
    for path in files {
        if path.ends_with(&this_file) {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        scan_source(&source, &path.display().to_string(), &mut used);
    }
    used
}

/// Find the user interface text hardcoded in one source file.
///
/// ### Arguments
/// - `source`: The file's content
/// - `origin`: The file's path, used to report a literal's location
///
/// ### Returns
/// - `Vec<String>`: One `origin:line: call"literal"` entry per literal with a
///   letter passed to a `UI_TEXT_CALLS` call, or as the second argument of a
///   `UI_TEXT_SECOND_ARGUMENT_CALLS` call (`call.., "literal"`), plus the
///   sentences passed to a `UI_SENTENCE_CALLS` call or as the message of a
///   `UI_MESSAGE_AFTER_TYPE_CALLS` call, in line order
fn hardcoded_ui_literals(source: &str, origin: &str) -> Vec<String> {
    let code = without_comment_lines(source);
    let first: Extract = leading_string_literal;
    let second: Extract = second_string_literal_argument;
    let after_type: Extract = message_after_type_argument;
    let checked_calls = UI_TEXT_CALLS
        .iter()
        .map(|call| (call, first, false, ""))
        .chain(
            UI_TEXT_SECOND_ARGUMENT_CALLS
                .iter()
                .map(|call| (call, second, false, ".., ")),
        )
        .chain(UI_SENTENCE_CALLS.iter().map(|call| (call, first, true, "")))
        .chain(
            UI_MESSAGE_AFTER_TYPE_CALLS
                .iter()
                .map(|call| (call, after_type, true, ".., ")),
        );
    let mut found = Vec::new();
    for (call, extract, sentences_only, skipped) in checked_calls {
        let mut search_from = 0;
        while let Some(offset) = code[search_from..].find(call) {
            let arguments = search_from + offset + call.len();
            search_from = arguments;
            let Some(literal) = extract(&code[arguments..]) else {
                continue;
            };
            let is_text = if sentences_only {
                reads_as_sentence(literal)
            } else {
                literal.chars().any(char::is_alphabetic)
            };
            if is_text && !ALLOWED_UI_LITERALS.contains(&literal) {
                let line_number = code[..arguments].matches('\n').count() + 1;
                found.push((line_number, format!("{call}{skipped}\"{literal}\"")));
            }
        }
    }
    found.sort();
    found
        .into_iter()
        .map(|(line_number, text)| format!("{origin}:{line_number}: {text}"))
        .collect()
}

/// Find the constants of one source file that hold user interface text.
///
/// ### Arguments
/// - `source`: The file's content
/// - `origin`: The file's path, used to report a constant's location
///
/// ### Returns
/// - `Vec<String>`: One `origin:line: NAME = "literal"` entry per literal of a string
///   `const` or `static`, arrays included, that reads as a sentence or starts with a
///   capital letter, in line order
fn hardcoded_text_constants(source: &str, origin: &str) -> Vec<String> {
    let code = without_comment_lines(source);
    let mut found = Vec::new();
    for keyword in ["const ", "static "] {
        for (start, _) in code.match_indices(keyword) {
            let Some((name, literals)) = string_constant(&code[start + keyword.len()..]) else {
                continue;
            };
            if ALLOWED_TEXT_CONSTANTS.contains(&name) {
                continue;
            }
            let line_number = code[..start].matches('\n').count() + 1;
            for literal in literals {
                let is_text = reads_as_sentence(literal) || literal.starts_with(char::is_uppercase);
                if is_text && !ALLOWED_UI_LITERALS.contains(&literal) {
                    found.push((line_number, format!("{name} = \"{literal}\"")));
                }
            }
        }
    }
    found.sort();
    found
        .into_iter()
        .map(|(line_number, text)| format!("{origin}:{line_number}: {text}"))
        .collect()
}

/// Read the name and string literals of a constant's declaration.
///
/// ### Arguments
/// - `declaration`: The source text right after `const ` or `static `
///
/// ### Returns
/// - `Some((&str, Vec<&str>))`: The constant's name and every literal of its value
/// - `None`: It is not a constant whose type holds a `str`, such as a `const fn`
fn string_constant(declaration: &str) -> Option<(&str, Vec<&str>)> {
    let (name, rest) = declaration.split_once(':')?;
    let is_name = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let (type_name, mut value) = rest.split_once('=')?;
    if !is_name || type_name.contains('{') || !type_name.contains("str") {
        return None;
    }
    let mut literals = Vec::new();
    while let Some(next) = value.find(['"', ';']) {
        if value[next..].starts_with(';') {
            break;
        }
        let content = &value[next + 1..];
        let end = literal_end(content)?;
        literals.push(&content[..end]);
        value = &content[end + 1..];
    }
    Some((name, literals))
}

/// Find the quote closing a string literal, skipping escaped characters.
///
/// ### Arguments
/// - `content`: The source text right after the opening quote
///
/// ### Returns
/// - `Some(usize)`: The byte position of the closing quote
/// - `None`: The literal is never closed
fn literal_end(content: &str) -> Option<usize> {
    let mut escaped = false;
    for (position, character) in content.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some(position),
            _ => {}
        }
    }
    None
}

/// Tell whether a literal reads as a sentence rather than an id or a file name.
///
/// ### Arguments
/// - `literal`: A string or format literal's content
///
/// ### Returns
/// - `true`: Once its `{..}` format arguments are removed, it holds a space and a letter
/// - `false`: It is a single word, or only format arguments and punctuation
fn reads_as_sentence(literal: &str) -> bool {
    let mut text = String::new();
    let mut depth = 0_usize;
    for character in literal.chars() {
        match character {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => text.push(character),
            _ => {}
        }
    }
    text.contains(' ') && text.chars().any(char::is_alphabetic)
}

/// Collect the `%{name}` placeholders of a text.
///
/// ### Arguments
/// - `text`: A translated text
///
/// ### Returns
/// - `BTreeSet<&str>`: The placeholder names it contains
fn placeholders(text: &str) -> BTreeSet<&str> {
    text.split("%{")
        .skip(1)
        .filter_map(|tail| tail.split_once('}').map(|(name, _)| name))
        .collect()
}

/// Three periods standing in for the ellipsis character (`…`) in interface text.
const THREE_PERIODS: &str = "...";

/// List the texts that write an ellipsis as three periods.
///
/// ### Arguments
/// - `files`: Every loaded locale file
///
/// ### Returns
/// - `Vec<String>`: One `locale: 'key'` entry per offending text, empty when none
fn texts_with_three_periods(files: &LocaleFiles) -> Vec<String> {
    files
        .iter()
        .flat_map(|(locale, texts)| {
            texts
                .iter()
                .filter(|(_, text)| text.contains(THREE_PERIODS))
                .map(move |(key, text)| format!("{locale}: '{key}' = {text:?}"))
        })
        .collect()
}

/// The English texts, the source of truth.
///
/// ### Arguments
/// - `files`: Every loaded locale file
///
/// ### Returns
/// - `&BTreeMap<String, String>`: The English keys and texts
fn english(files: &LocaleFiles) -> &BTreeMap<String, String> {
    files
        .get(DEFAULT_LOCALE)
        .unwrap_or_else(|| panic!("locales/{DEFAULT_LOCALE}.yml is missing"))
}

/// Exclusive upper bound of the counts probed for a rule's categories. CLDR integer
/// rules look at no more than the last two digits, so 0 to 199 reaches every case.
const PLURAL_PROBE_LIMIT: usize = 200;

/// The plural categories a locale's rule gives to whole numbers, the sub-keys
/// each of its plural entries must define.
///
/// ### Arguments
/// - `locale`: A supported locale code
///
/// ### Returns
/// - `Vec<PluralCategory>`: The categories, in `PluralCategory::ALL` order
fn plural_categories(locale: &str) -> Vec<PluralCategory> {
    let rule = plural_rule(locale)
        .unwrap_or_else(|| panic!("no plural rule for '{locale}': add one in i18n/plural.rs"));
    PluralCategory::ALL
        .into_iter()
        .filter(|category| (0..PLURAL_PROBE_LIMIT).any(|count| rule(count) == *category))
        .collect()
}

/// The keys a translation defines, each with the English text whose placeholders
/// it must keep.
///
/// ### Arguments
/// - `english`: The English keys and texts
/// - `locale`: The translation's locale code
///
/// ### Returns
/// - `BTreeMap<String, &str>`: Each expected key with its English reference text
fn expected_translation_keys<'a>(
    english: &'a BTreeMap<String, String>,
    locale: &str,
) -> BTreeMap<String, &'a str> {
    let groups = plural_groups(english);
    let mut expected: BTreeMap<String, &str> = english
        .iter()
        .filter(|(key, _)| {
            !key.rsplit_once('.')
                .is_some_and(|(group, _)| groups.contains(group))
        })
        .map(|(key, text)| (key.clone(), text.as_str()))
        .collect();
    for group in &groups {
        for category in plural_categories(locale) {
            let reference = if category == PluralCategory::One {
                PluralCategory::One
            } else {
                PluralCategory::Other
            };
            let english_text = &english[&format!("{group}.{}", reference.key_suffix())];
            expected.insert(
                format!("{group}.{}", category.key_suffix()),
                english_text.as_str(),
            );
        }
    }
    expected
}

#[test]
fn every_used_key_exists_in_english() {
    let files = load_locale_files();
    let english = english(&files);
    let used = used_keys();
    let mut missing: Vec<String> = used
        .plain
        .iter()
        .filter(|(key, _)| !english.contains_key(*key))
        .map(|(key, location)| format!("{key} ({location})"))
        .collect();
    for (key, location) in &used.plural {
        for category in plural_categories(DEFAULT_LOCALE) {
            let full_key = format!("{key}.{}", category.key_suffix());
            if !english.contains_key(&full_key) {
                missing.push(format!("{full_key} ({location})"));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "keys used in code but absent from locales/en.yml:\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_english_key_is_used() {
    let files = load_locale_files();
    let used = used_keys();
    let orphans: Vec<&String> = english(&files)
        .keys()
        .filter(|key| {
            let plural_group = key
                .rsplit_once('.')
                .filter(|(_, suffix)| {
                    PluralCategory::ALL
                        .iter()
                        .any(|category| category.key_suffix() == *suffix)
                })
                .map(|(group, _)| group);
            !used.plain.contains_key(*key)
                && !plural_group.is_some_and(|group| used.plural.contains_key(group))
        })
        .collect();
    assert!(
        orphans.is_empty(),
        "keys in locales/en.yml that no code uses: {orphans:?}"
    );
}

#[test]
fn translations_match_english_keys_and_placeholders() {
    let files = load_locale_files();
    let english = english(&files);
    let mut problems = Vec::new();
    for (locale, texts) in files.iter().filter(|(locale, _)| *locale != DEFAULT_LOCALE) {
        let expected = expected_translation_keys(english, locale);
        let mut untranslated = expected.len();
        for (key, text) in texts {
            let Some(english_text) = expected.get(key) else {
                problems.push(format!(
                    "{locale}: '{key}' does not exist in English or is not a plural category of {locale}"
                ));
                continue;
            };
            untranslated -= 1;
            if placeholders(text) != placeholders(english_text) {
                problems.push(format!(
                    "{locale}: '{key}' placeholders {:?} differ from English {:?}",
                    placeholders(text),
                    placeholders(english_text)
                ));
            }
        }
        println!("{locale}: {untranslated} key(s) fall back to English");
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn texts_use_the_ellipsis_character() {
    let offending = texts_with_three_periods(&load_locale_files());
    assert!(
        offending.is_empty(),
        "write the ellipsis as a single '…' (U+2026), not three periods:\n{}",
        offending.join("\n")
    );
}

#[test]
fn three_period_scanner_flags_only_three_periods() {
    let texts = BTreeMap::from([
        ("menu.open".to_string(), "Open...".to_string()),
        ("menu.save_as".to_string(), "Save as…".to_string()),
        ("notice.version".to_string(), "Version 1.2.".to_string()),
    ]);
    let files = LocaleFiles::from([("xx".to_string(), texts)]);
    assert_eq!(
        texts_with_three_periods(&files),
        vec!["xx: 'menu.open' = \"Open...\"".to_string()]
    );
}

#[test]
fn supported_locales_match_the_locale_files() {
    let registry: BTreeSet<&str> = SUPPORTED_LOCALES.iter().map(|info| info.code).collect();
    let embedded: Vec<String> = rust_i18n::available_locales!()
        .into_iter()
        .map(std::borrow::Cow::into_owned)
        .collect();
    let embedded: BTreeSet<&str> = embedded.iter().map(String::as_str).collect();
    let files = load_locale_files();
    let on_disk: BTreeSet<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(registry, embedded, "SUPPORTED_LOCALES vs embedded locales");
    assert_eq!(
        registry, on_disk,
        "SUPPORTED_LOCALES vs files under locales/"
    );
}

/// Tell whether a source file only holds tests, whose fixtures are not interface text.
///
/// ### Arguments
/// - `path`: A Rust source file
///
/// ### Returns
/// - `true`: It is a `tests.rs` or `*_tests.rs` file, or lives in a `tests` directory
/// - `false`: It holds production code
fn is_test_file(path: &Path) -> bool {
    let is_test_name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .is_some_and(|stem| stem == "tests" || stem.ends_with("_tests"));
    is_test_name
        || path
            .parent()
            .is_some_and(|dir| dir.components().any(|part| part.as_os_str() == "tests"))
}

/// Drop the inline test module closing a source file.
///
/// ### Arguments
/// - `source`: The file's content
///
/// ### Returns
/// - `&str`: The content before its first top-level module named `tests` or
///   `*_tests`, or all of it
fn without_test_module(source: &str) -> &str {
    let mut start = 0;
    for line in source.split_inclusive('\n') {
        let is_top_level = !line.starts_with(char::is_whitespace);
        let opens_tests = line
            .trim_end()
            .strip_suffix(" {")
            .and_then(|declaration| declaration.rsplit_once("mod "))
            .is_some_and(|(_, name)| name == "tests" || name.ends_with("_tests"));
        if is_top_level && opens_tests {
            return &source[..start];
        }
        start += line.len();
    }
    source
}

#[test]
fn test_modules_are_dropped_whatever_their_prefix() {
    for declaration in [
        "mod tests {",
        "mod gpui_tests {",
        "pub(super) mod gpui_tests {",
    ] {
        let source = format!("fn a() {{}}\n{declaration}\n}}\n");
        assert_eq!(without_test_module(&source), "fn a() {}\n");
    }
    let production = "mod test_helpers {\n    mod tests {\n    }\n}\n";
    assert_eq!(without_test_module(production), production);
}

#[test]
fn ui_has_no_hardcoded_text() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src/fulgur"));
    let unscanned: Vec<PathBuf> = UNSCANNED_UI_PATHS
        .iter()
        .map(|unscanned| {
            let path = unscanned
                .split('/')
                .fold(root.to_path_buf(), |path, part| path.join(part));
            assert!(path.exists(), "unscanned path {unscanned} no longer exists");
            path
        })
        .collect();
    let checked_constants = root.join(CHECKED_CONSTANTS_DIR);
    assert!(
        checked_constants.is_dir(),
        "checked directory {CHECKED_CONSTANTS_DIR} no longer exists"
    );
    let mut files = Vec::new();
    collect_rust_files(root, &mut files);
    files.retain(|path| !unscanned.iter().any(|skipped| path.starts_with(skipped)));
    let found: Vec<String> = files
        .iter()
        .filter(|path| !is_test_file(path))
        .flat_map(|path| {
            let source = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            let code = without_test_module(&source);
            let origin = path.display().to_string();
            let mut found = hardcoded_ui_literals(code, &origin);
            if path.starts_with(&checked_constants) {
                found.extend(hardcoded_text_constants(code, &origin));
            }
            found
        })
        .collect();
    assert!(
        found.is_empty(),
        "user interface text must go through ts! with a key in locales/en.yml:\n{}",
        found.join("\n")
    );
}

#[test]
fn ui_literal_scanner_flags_text_in_ui_calls_only() {
    let found = hardcoded_ui_literals(
        r#"MenuItem::action("Save", SaveFile); MenuItem::action(ts!("a.b"), SaveFile);
           Menu { name: "Fulgur".into() }; div.child("·"); log::info!("Saving");
           // div.label("Commented")
           input.placeholder(
               "Wrapped"
           );
           SettingItem::new("Font", field).description(ts!("c.d")).description("Hint")
           props.ok_text("Open").cancel_text(ts!("e.f")); Options { prompt: Some("Pick".into()) }
           search_bar_button_factory("next", "Next", icon, c); button_factory("x", ts!("g.h"), icon, c);
           button_factory(id, "Computed id", icon, c); new_field("Search", window, cx)
           SharedString::from("row-id"); SharedString::from("Not saved"); SharedString::from(format!("{name} (../{parent})"))
           SharedString::from(format!("item-{id}")); SharedString::from(format!("Failed to open {path}"))
           AppNotification::background(NotificationType::Info, "Share received"); AppNotification::foreground(kind, ts!("i.j"))
           AppNotification::foreground(NotificationType::Error, format!("{name}: Ping failed: {e}")); AppNotification::background(kind, "id")"#,
        "sample.rs",
    );
    assert_eq!(
        found,
        [
            r#"sample.rs:1: MenuItem::action("Save""#,
            r#"sample.rs:4: .placeholder("Wrapped""#,
            r#"sample.rs:7: .description("Hint""#,
            r#"sample.rs:7: SettingItem::new("Font""#,
            r#"sample.rs:8: .ok_text("Open""#,
            r#"sample.rs:8: prompt: Some("Pick""#,
            r#"sample.rs:9: button_factory(.., "Next""#,
            r#"sample.rs:10: new_field("Search""#,
            r#"sample.rs:11: SharedString::from("Not saved""#,
            r#"sample.rs:12: SharedString::from(format!("Failed to open {path}""#,
            r#"sample.rs:13: AppNotification::background(.., "Share received""#,
            r#"sample.rs:14: AppNotification::foreground(.., "{name}: Ping failed: {e}""#,
        ]
    );
}

#[test]
fn constant_scanner_flags_text_constants_only() {
    let found = hardcoded_text_constants(
        r#"const TOOLTIP: &str = "Copy"; const BUTTON_ID: &str = "copy-button";
           pub(super) const EXPIRED: &str =
               "request expired; try \"again\"";
           static LABELS: [&str; 3] = ["ok", "Cancel", "  "];
           // const COMMENTED: &str = "Commented";
           const LIMIT: usize = 3; const fn name(value: &str) -> &str { "Name" }
           const TITLE: &str = "Fulgur"; const UNTITLED: &str = "Untitled";
           fn label() -> &'static str { "Label" }"#,
        "sample.rs",
    );
    assert_eq!(
        found,
        [
            r#"sample.rs:1: TOOLTIP = "Copy""#,
            r#"sample.rs:2: EXPIRED = "request expired; try \"again\"""#,
            r#"sample.rs:4: LABELS = "Cancel""#,
        ]
    );
}

#[test]
fn every_supported_locale_has_a_plural_rule() {
    for info in SUPPORTED_LOCALES {
        assert!(
            plural_rule(info.code).is_some(),
            "no plural rule for '{}': add one in i18n/plural.rs",
            info.code
        );
    }
}

/// Find the plural groups of a locale file.
///
/// ### Arguments
/// - `texts`: One locale's flattened keys and texts
///
/// ### Returns
/// - `BTreeSet<&str>`: The keys holding at least one plural category sub-key
fn plural_groups(texts: &BTreeMap<String, String>) -> BTreeSet<&str> {
    texts
        .keys()
        .filter_map(|key| key.rsplit_once('.'))
        .filter(|(_, suffix)| {
            PluralCategory::ALL
                .iter()
                .any(|category| category.key_suffix() == *suffix)
        })
        .map(|(group, _)| group)
        .collect()
}

#[test]
fn english_plural_groups_define_every_category() {
    let files = load_locale_files();
    let english = english(&files);
    for group in plural_groups(english) {
        for category in plural_categories(DEFAULT_LOCALE) {
            let key = format!("{group}.{}", category.key_suffix());
            assert!(english.contains_key(&key), "plural group lacks '{key}'");
        }
    }
}

/// The plural category comes from the active language's rule even when the text
/// falls back to English, so an untranslated plural would show "0 match" in French.
#[test]
fn translations_define_every_english_plural_group() {
    let files = load_locale_files();
    let english = english(&files);
    let mut missing = Vec::new();
    for (locale, texts) in files.iter().filter(|(locale, _)| *locale != DEFAULT_LOCALE) {
        for group in plural_groups(english) {
            for category in plural_categories(locale) {
                let key = format!("{group}.{}", category.key_suffix());
                if !texts.contains_key(&key) {
                    missing.push(format!("{locale}: '{key}'"));
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "untranslated plural keys:\n{}",
        missing.join("\n")
    );
}

/// Apple's language ID for a supported locale, as `CFBundleLocalizations` lists it.
///
/// ### Arguments
/// - `code`: A `SUPPORTED_LOCALES` code
///
/// ### Returns
/// - `&str`: The code itself, except Simplified Chinese, which Apple names by
///   script (`zh-Hans`) rather than by region
fn apple_language_id(code: &str) -> &str {
    match code {
        "zh-CN" => "zh-Hans",
        other => other,
    }
}

#[test]
fn macos_bundle_declares_the_supported_locales() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/resources/macos/Info.plist");
    let plist = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let (_, after_key) = plist
        .split_once("<key>CFBundleLocalizations</key>")
        .unwrap_or_else(|| panic!("{path} lacks CFBundleLocalizations"));
    let (array, _) = after_key
        .split_once("</array>")
        .unwrap_or_else(|| panic!("{path}: CFBundleLocalizations is not an array"));
    let declared: BTreeSet<&str> = array
        .split("<string>")
        .skip(1)
        .filter_map(|tail| tail.split_once("</string>").map(|(code, _)| code.trim()))
        .collect();
    let registry: BTreeSet<&str> = SUPPORTED_LOCALES
        .iter()
        .map(|info| apple_language_id(info.code))
        .collect();
    assert_eq!(
        declared, registry,
        "CFBundleLocalizations vs SUPPORTED_LOCALES"
    );
}

#[test]
fn scanner_finds_keys_only_in_translation_macros() {
    let mut used = UsedKeys::default();
    scan_source(
        r#"ts!("a.b"); tp!("c.d", n); rust_i18n::t!("e.f", locale = "fr");
           assert!("not.a.key".is_empty()); ts!(computed); format!("{x}");
           /// ts!("doc.example")
           ts!(
               "g.h",
               n = 1
           )"#,
        "sample.rs",
        &mut used,
    );
    assert_eq!(
        used.plain.keys().collect::<Vec<_>>(),
        ["a.b", "e.f", "g.h"],
        "plain keys"
    );
    assert_eq!(
        used.plain["g.h"], "sample.rs:4",
        "location of a wrapped call"
    );
    assert_eq!(
        used.plural.keys().collect::<Vec<_>>(),
        ["c.d"],
        "plural keys"
    );
}

#[test]
fn translation_macros_fill_placeholders_and_pick_plurals() {
    assert_eq!(
        rust_i18n::t!(
            "search.match_position",
            locale = "en",
            current = 2,
            total = 5
        ),
        "2 of 5"
    );
    let one = super::plural_key("search.match_count", "en", 1);
    let many = super::plural_key("search.match_count", "en", 3);
    assert_eq!(
        rust_i18n::t!(one.as_str(), locale = "en", count = 1),
        "1 match"
    );
    assert_eq!(
        rust_i18n::t!(many.as_str(), locale = "en", count = 3),
        "3 matches"
    );
}

#[test]
fn pseudo_locale_reads_the_unfilled_english_template() {
    assert_eq!(
        rust_i18n::t!("search.match_position", locale = PSEUDO_LOCALE),
        "%{current} of %{total}"
    );
    let plural = super::plural_key("search.match_count", PSEUDO_LOCALE, 1);
    assert_eq!(
        rust_i18n::t!(plural.as_str(), locale = PSEUDO_LOCALE),
        "%{count} match"
    );
}

#[test]
fn plural_counts_are_shown_with_grouped_digits() {
    assert_eq!(
        super::tp!("status_bar.word_count", 12_345).as_ref(),
        "12,345 words"
    );
    assert_eq!(super::tp!("status_bar.word_count", 1).as_ref(), "1 word");
}
