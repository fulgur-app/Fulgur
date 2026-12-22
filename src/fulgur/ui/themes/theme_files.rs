use crate::fulgur::settings::ThemeFile;

use anyhow::anyhow;
use gpui_kit::component::ThemeSet;
use rust_embed::RustEmbed;
use std::fs;
use std::path::PathBuf;

// Embed bundled themes into the binary
#[derive(RustEmbed)]
#[folder = "./src/themes"]
#[include = "*.json"]
pub struct BundledThemes;

/// Extract bundled themes to the themes directory if they don't exist
///
/// ### Arguments
/// - `themes_dir`: The themes directory path
///
/// ### Returns
/// - `Ok(())`: Result indicating success
/// - `Err(anyhow::Error)`: Result indicating failure
pub(super) fn extract_bundled_themes(themes_dir: &PathBuf) -> anyhow::Result<()> {
    fs::create_dir_all(themes_dir)?;
    for file in BundledThemes::iter() {
        let file_path = themes_dir.join(file.as_ref());
        if !file_path.exists()
            && let Some(content) = BundledThemes::get(&file)
        {
            fs::write(&file_path, content.data.as_ref())?;
        }
    }
    Ok(())
}

/// Check that JSON content is a theme file that both the theme registry and the settings
/// catalog accept
///
/// ### Arguments
/// - `json`: The content of the theme file
///
/// ### Errors
/// - Returns an error if the content does not parse as a theme set, defines no theme, or lacks
///   the name, author or theme modes the settings catalog needs to list it.
///
/// ### Returns
/// - `Ok(())`: The content is a usable theme file
/// - `Err(anyhow::Error)`: Why the content is not a usable theme file
pub fn validate_theme_json(json: &str) -> anyhow::Result<()> {
    let theme_set = serde_json::from_str::<ThemeSet>(json)
        .map_err(|e| anyhow!("not a theme definition: {e}"))?;
    if theme_set.themes.is_empty() {
        return Err(anyhow!("it defines no theme"));
    }
    serde_json::from_str::<ThemeFile>(json).map_err(|e| anyhow!("missing theme metadata: {e}"))?;
    Ok(())
}

/// Get the path to the themes directory
///
/// ### Returns
/// - `Ok(PathBuf)`: The path to the themes directory
/// - `Err(anyhow::Error)`: If the themes directory path could not be determined
pub fn themes_directory_path() -> anyhow::Result<PathBuf> {
    crate::fulgur::utils::paths::config_subdir("themes")
}

#[cfg(test)]
mod tests {
    use super::{BundledThemes, extract_bundled_themes, validate_theme_json};
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    /// Build a unique temporary directory path for theme-related tests.
    ///
    /// ### Arguments
    /// - `prefix`: A descriptive prefix included in the generated directory name.
    ///
    /// ### Returns
    /// - `PathBuf`: A path under `std::env::temp_dir()` that should be unique per call.
    fn temp_test_dir(prefix: &str) -> PathBuf {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("{}_{}_{}", prefix, std::process::id(), timestamp))
    }

    #[test]
    fn extract_bundled_themes_writes_missing_embedded_files() {
        let themes_dir = temp_test_dir("fulgur_extract_themes");
        extract_bundled_themes(&themes_dir).expect("extracting bundled themes should succeed");
        let bundled_files: Vec<String> = BundledThemes::iter().map(|f| f.to_string()).collect();
        assert!(
            !bundled_files.is_empty(),
            "bundled theme set should include files to extract"
        );
        for file in bundled_files {
            assert!(
                themes_dir.join(file).exists(),
                "missing extracted bundled theme file"
            );
        }
        fs::remove_dir_all(&themes_dir).expect("temporary themes test directory should be removed");
    }

    #[test]
    fn extract_bundled_themes_preserves_existing_file_contents() {
        let themes_dir = temp_test_dir("fulgur_extract_preserve");
        fs::create_dir_all(&themes_dir).expect("temporary themes test directory should be created");
        let existing_file_name = BundledThemes::iter()
            .next()
            .expect("bundled themes should include at least one file")
            .to_string();
        let existing_file_path = themes_dir.join(existing_file_name);
        let sentinel = r#"{"sentinel":"keep-existing-content"}"#;
        fs::write(&existing_file_path, sentinel)
            .expect("existing test theme file should be written");
        extract_bundled_themes(&themes_dir).expect("extracting bundled themes should succeed");
        let after_content = fs::read_to_string(&existing_file_path)
            .expect("existing theme file should remain readable");
        assert_eq!(
            after_content, sentinel,
            "existing file contents must not be overwritten by extraction"
        );
        fs::remove_dir_all(&themes_dir).expect("temporary themes test directory should be removed");
    }

    #[test]
    fn validate_theme_json_accepts_every_bundled_theme() {
        for file in BundledThemes::iter() {
            let content = BundledThemes::get(&file).expect("bundled theme should be embedded");
            let json = std::str::from_utf8(content.data.as_ref())
                .expect("bundled theme should be valid UTF-8");
            assert!(
                validate_theme_json(json).is_ok(),
                "bundled theme {file} should validate"
            );
        }
    }

    #[test]
    fn validate_theme_json_rejects_malformed_json() {
        assert!(validate_theme_json(r#"{"name": "Broken", "#).is_err());
    }

    #[test]
    fn validate_theme_json_rejects_a_file_without_themes() {
        assert!(validate_theme_json("{}").is_err());
        assert!(validate_theme_json(r#"{"name": "Empty", "author": "me", "themes": []}"#).is_err());
    }

    #[test]
    fn validate_theme_json_rejects_a_file_the_settings_catalog_cannot_list() {
        let without_author = r#"{"name": "Anon", "themes": [{"name": "Anon", "mode": "dark"}]}"#;
        assert!(validate_theme_json(without_author).is_err());
    }
}
