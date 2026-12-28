use crate::fulgur::settings::{
    AppSettings, EditorSettings, RecentFiles, ServerProfile, Settings, TitleBarStyle,
};
use crate::fulgur::utils::portable::PortableLayout;
use std::path::PathBuf;
use tempfile::TempDir;

#[test]
fn recent_files_new_creates_empty_list_with_correct_max() {
    let recent_files = RecentFiles::new(5);
    assert_eq!(recent_files.get_files().len(), 0);
    assert_eq!(recent_files.max_files, 5);
}

#[test]
fn recent_files_new_with_zero_max() {
    let recent_files = RecentFiles::new(0);
    assert_eq!(recent_files.get_files().len(), 0);
    assert_eq!(recent_files.max_files, 0);
}

#[test]
fn recent_files_new_with_large_max() {
    let recent_files = RecentFiles::new(1000);
    assert_eq!(recent_files.get_files().len(), 0);
    assert_eq!(recent_files.max_files, 1000);
}

#[test]
fn recent_files_add_file_below_max() {
    let mut recent_files = RecentFiles::new(5);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");

    recent_files.add_file(file1.clone());
    assert_eq!(recent_files.get_files().len(), 1);
    assert_eq!(recent_files.get_files()[0], file1);

    recent_files.add_file(file2.clone());
    assert_eq!(recent_files.get_files().len(), 2);
    assert_eq!(recent_files.get_files()[1], file2);
}

#[test]
fn recent_files_add_file_at_max_evicts_oldest() {
    let mut recent_files = RecentFiles::new(3);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");
    let file3 = PathBuf::from("/path/to/file3.txt");
    let file4 = PathBuf::from("/path/to/file4.txt");

    recent_files.add_file(file1.clone());
    recent_files.add_file(file2.clone());
    recent_files.add_file(file3.clone());
    assert_eq!(recent_files.get_files().len(), 3);

    // Adding 4th file should evict file1
    recent_files.add_file(file4.clone());
    assert_eq!(recent_files.get_files().len(), 3);
    assert!(!recent_files.get_files().contains(&file1));
    assert_eq!(recent_files.get_files()[0], file2);
    assert_eq!(recent_files.get_files()[1], file3);
    assert_eq!(recent_files.get_files()[2], file4);
}

#[test]
fn recent_files_lru_eviction_behavior() {
    let mut recent_files = RecentFiles::new(3);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");
    let file3 = PathBuf::from("/path/to/file3.txt");
    let file4 = PathBuf::from("/path/to/file4.txt");
    let file5 = PathBuf::from("/path/to/file5.txt");

    recent_files.add_file(file1.clone());
    recent_files.add_file(file2.clone());
    recent_files.add_file(file3.clone());
    recent_files.add_file(file4.clone());
    recent_files.add_file(file5.clone());

    // Should keep most recently added files (file3, file4, file5)
    assert_eq!(recent_files.get_files().len(), 3);
    assert_eq!(recent_files.get_files()[0], file3);
    assert_eq!(recent_files.get_files()[1], file4);
    assert_eq!(recent_files.get_files()[2], file5);
    assert!(!recent_files.get_files().contains(&file1));
    assert!(!recent_files.get_files().contains(&file2));
}

#[test]
fn recent_files_remove_existing_file() {
    let mut recent_files = RecentFiles::new(5);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");
    let file3 = PathBuf::from("/path/to/file3.txt");

    recent_files.add_file(file1.clone());
    recent_files.add_file(file2.clone());
    recent_files.add_file(file3.clone());
    assert_eq!(recent_files.get_files().len(), 3);

    recent_files.remove_file(&file2);
    assert_eq!(recent_files.get_files().len(), 2);
    assert!(!recent_files.get_files().contains(&file2));
    assert_eq!(recent_files.get_files()[0], file1);
    assert_eq!(recent_files.get_files()[1], file3);
}

#[test]
fn recent_files_remove_non_existing_file() {
    let mut recent_files = RecentFiles::new(5);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");
    let non_existing = PathBuf::from("/path/to/nonexisting.txt");

    recent_files.add_file(file1.clone());
    recent_files.add_file(file2.clone());
    assert_eq!(recent_files.get_files().len(), 2);

    // Should not change anything
    recent_files.remove_file(&non_existing);
    assert_eq!(recent_files.get_files().len(), 2);
    assert_eq!(recent_files.get_files()[0], file1);
    assert_eq!(recent_files.get_files()[1], file2);
}

#[test]
fn recent_files_remove_from_empty_list() {
    let mut recent_files = RecentFiles::new(5);
    let file1 = PathBuf::from("/path/to/file1.txt");

    // Should not panic
    recent_files.remove_file(&file1);
    assert_eq!(recent_files.get_files().len(), 0);
}

#[test]
fn recent_files_clear_removes_all_files() {
    let mut recent_files = RecentFiles::new(5);
    let file1 = PathBuf::from("/path/to/file1.txt");
    let file2 = PathBuf::from("/path/to/file2.txt");
    let file3 = PathBuf::from("/path/to/file3.txt");

    recent_files.add_file(file1);
    recent_files.add_file(file2);
    recent_files.add_file(file3);
    assert_eq!(recent_files.get_files().len(), 3);

    recent_files.clear();
    assert_eq!(recent_files.get_files().len(), 0);
}

#[test]
fn recent_files_clear_empty_list() {
    let mut recent_files = RecentFiles::new(5);
    assert_eq!(recent_files.get_files().len(), 0);

    // Should not panic
    recent_files.clear();
    assert_eq!(recent_files.get_files().len(), 0);
}

#[test]
fn settings_load_without_persist_unsaved_buffers_field_defaults_to_enabled() {
    // Settings files written before the option existed must keep the old behavior.
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Default Light",
            "synchronization_settings": {
                "is_synchronization_activated": false,
                "profiles": []
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert!(
        settings.app_settings.persist_unsaved_buffers,
        "persist_unsaved_buffers must default to true when missing from the settings file"
    );
    assert!(Settings::new().app_settings.persist_unsaved_buffers);
}

#[test]
fn settings_load_without_is_deduplication_field_defaults_it_to_true() {
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Catppuccin Frappe",
            "synchronization_settings": {
                "is_synchronization_activated": true,
                "profiles": [
                    {
                        "id": "abc-123",
                        "name": "Fulgurant",
                        "is_active": true,
                        "server_url": "http://localhost:3000",
                        "email": "test@example.com",
                        "public_key": "age1abc123"
                    }
                ]
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(settings.app_settings.theme, "Catppuccin Frappe");
    assert!(
        settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated
    );
    let profiles = &settings.app_settings.synchronization_settings.profiles;
    assert_eq!(profiles.len(), 1);
    let profile = &profiles[0];
    assert_eq!(profile.name, "Fulgurant");
    assert!(profile.is_active);
    assert!(
        profile.is_deduplication,
        "is_deduplication should default to true when missing from the profile JSON"
    );
    assert_eq!(
        profile.server_url,
        Some("http://localhost:3000".to_string())
    );
    assert_eq!(profile.email, Some("test@example.com".to_string()));
    assert_eq!(profile.public_key, Some("age1abc123".to_string()));
}

#[test]
fn settings_load_with_new_profiles_shape() {
    // New shape with explicit profiles array round-trips without migration.
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Default Light",
            "synchronization_settings": {
                "is_synchronization_activated": true,
                "profiles": [
                    {
                        "id": "abc-123",
                        "name": "Home",
                        "is_active": true,
                        "server_url": "https://home.example",
                        "email": "me@home.example",
                        "public_key": "age1home",
                        "is_deduplication": false
                    },
                    {
                        "id": "def-456",
                        "name": "Work",
                        "is_active": false,
                        "server_url": null,
                        "email": null,
                        "is_deduplication": true
                    }
                ]
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    let profiles = &settings.app_settings.synchronization_settings.profiles;
    assert_eq!(profiles.len(), 2);
    assert_eq!(profiles[0].id, "abc-123");
    assert_eq!(profiles[0].name, "Home");
    assert!(profiles[0].is_active);
    assert!(!profiles[0].is_deduplication);
    assert_eq!(profiles[1].id, "def-456");
    assert_eq!(profiles[1].name, "Work");
    assert!(!profiles[1].is_active);
    assert!(profiles[1].is_deduplication);
}

#[test]
fn settings_saved_before_pairing_controls_default_to_enabled() {
    // Settings files written before the pairing controls existed have neither
    // key, so both must fall back to enabled rather than failing to deserialize.
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Default Light",
            "synchronization_settings": {
                "is_synchronization_activated": false
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert!(settings.editor_settings.auto_close_pairs);
    assert!(settings.editor_settings.smart_indent);
}

#[test]
fn editor_settings_saved_before_cursor_blink_keep_the_caret_blinking() {
    let json = r#"{ "show_line_numbers": true, "soft_wrap": false, "smart_indent": true }"#;
    let editor_settings: EditorSettings = serde_json::from_str(json).unwrap();
    assert!(editor_settings.cursor_blink);
}

#[test]
fn editor_settings_round_trip_a_disabled_cursor_blink() {
    let editor_settings = EditorSettings {
        cursor_blink: false,
        ..EditorSettings::new()
    };
    let json = serde_json::to_string(&editor_settings).unwrap();
    let restored: EditorSettings = serde_json::from_str(&json).unwrap();
    assert!(!restored.cursor_blink);
}

#[test]
fn settings_load_without_profiles_array_yields_empty_profiles() {
    // A `synchronization_settings` object with no `profiles` key produces an
    // empty profiles list rather than failing to deserialize.
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Default Light",
            "synchronization_settings": {
                "is_synchronization_activated": false
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert!(
        settings
            .app_settings
            .synchronization_settings
            .profiles
            .is_empty(),
        "a missing profiles array should produce empty profiles"
    );
    assert!(
        !settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated
    );
}

#[test]
fn validate_clamps_font_size_below_minimum() {
    let mut settings = Settings::new();
    settings.editor_settings.font_size = 2.0;
    settings.validate();
    assert!((settings.editor_settings.font_size - 6.0_f32).abs() < f32::EPSILON);
}

#[test]
fn validate_clamps_font_size_above_maximum() {
    let mut settings = Settings::new();
    settings.editor_settings.font_size = 200.0;
    settings.validate();
    assert!((settings.editor_settings.font_size - 72.0_f32).abs() < f32::EPSILON);
}

#[test]
fn validate_leaves_font_size_unchanged_when_valid() {
    let mut settings = Settings::new();
    settings.editor_settings.font_size = 16.0;
    settings.validate();
    assert!((settings.editor_settings.font_size - 16.0_f32).abs() < f32::EPSILON);
}

#[test]
fn validate_replaces_non_finite_font_size_with_default() {
    let mut settings = Settings::new();
    settings.editor_settings.font_size = f32::NAN;
    settings.validate();
    assert!((settings.editor_settings.font_size - 14.0_f32).abs() < f32::EPSILON);
}

#[test]
fn validate_clamps_tab_size_zero_to_minimum() {
    let mut settings = Settings::new();
    settings.editor_settings.tab_size = 0;
    settings.validate();
    assert_eq!(settings.editor_settings.tab_size, 1);
}

#[test]
fn validate_clamps_tab_size_above_maximum() {
    let mut settings = Settings::new();
    settings.editor_settings.tab_size = 100;
    settings.validate();
    assert_eq!(settings.editor_settings.tab_size, 16);
}

#[test]
fn validate_leaves_tab_size_unchanged_when_valid() {
    let mut settings = Settings::new();
    settings.editor_settings.tab_size = 4;
    settings.validate();
    assert_eq!(settings.editor_settings.tab_size, 4);
}

#[test]
fn validate_clamps_max_recent_files_above_maximum() {
    let mut settings = Settings::new();
    settings.recent_files.max_files = 500;
    settings.validate();
    assert_eq!(settings.recent_files.max_files, 100);
}

#[test]
fn validate_leaves_max_recent_files_unchanged_when_within_range() {
    let mut settings = Settings::new();
    settings.recent_files.max_files = 10;
    settings.validate();
    assert_eq!(settings.recent_files.max_files, 10);
}

/// Helper: insert a single profile into the settings and return a mutable reference.
fn push_profile(settings: &mut Settings) -> &mut ServerProfile {
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(ServerProfile::new("Fulgurant"));
    &mut settings.app_settings.synchronization_settings.profiles[0]
}

#[test]
fn validate_clears_malformed_server_url() {
    let mut settings = Settings::new();
    push_profile(&mut settings).server_url = Some("not a url".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].server_url,
        None
    );
}

#[test]
fn validate_keeps_valid_server_url() {
    let mut settings = Settings::new();
    push_profile(&mut settings).server_url = Some("https://sync.example.com".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].server_url,
        Some("https://sync.example.com".to_string())
    );
}

#[test]
fn validate_clears_non_http_server_url() {
    let mut settings = Settings::new();
    push_profile(&mut settings).server_url = Some("example.com:3000".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].server_url,
        None
    );
}

#[test]
fn validate_strips_trailing_slashes_from_server_url() {
    let mut settings = Settings::new();
    push_profile(&mut settings).server_url = Some("https://sync.example.com/".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].server_url,
        Some("https://sync.example.com".to_string())
    );
}

#[test]
fn validate_keeps_none_server_url_unchanged() {
    let mut settings = Settings::new();
    push_profile(&mut settings).server_url = None;
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].server_url,
        None
    );
}

#[test]
fn validate_clears_email_without_at_sign() {
    let mut settings = Settings::new();
    push_profile(&mut settings).email = Some("notanemail".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].email,
        None
    );
}

#[test]
fn validate_clears_email_with_at_at_start() {
    let mut settings = Settings::new();
    push_profile(&mut settings).email = Some("@nodomain".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].email,
        None
    );
}

#[test]
fn validate_clears_email_missing_tld() {
    let mut settings = Settings::new();
    push_profile(&mut settings).email = Some("user@nodot".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].email,
        None
    );
}

#[test]
fn validate_keeps_valid_email() {
    let mut settings = Settings::new();
    push_profile(&mut settings).email = Some("user@example.com".to_string());
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].email,
        Some("user@example.com".to_string())
    );
}

#[test]
fn validate_keeps_none_email_unchanged() {
    let mut settings = Settings::new();
    push_profile(&mut settings).email = None;
    settings.validate();
    assert_eq!(
        settings.app_settings.synchronization_settings.profiles[0].email,
        None
    );
}

#[test]
fn validate_truncates_profiles_above_max() {
    use crate::fulgur::settings::MAX_PROFILES;
    let mut settings = Settings::new();
    for i in 0..(MAX_PROFILES + 5) {
        settings
            .app_settings
            .synchronization_settings
            .profiles
            .push(ServerProfile::new(format!("Profile{i}")));
    }
    settings.validate();
    assert_eq!(
        settings
            .app_settings
            .synchronization_settings
            .profiles
            .len(),
        MAX_PROFILES,
        "validate must truncate profile vector to the maximum allowed"
    );
}

#[test]
fn synchronization_settings_find_profile_returns_match() {
    let mut settings = Settings::new();
    let profile = ServerProfile::new("Server A");
    let id = profile.id.clone();
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(profile);
    let found = settings
        .app_settings
        .synchronization_settings
        .find_profile(&id);
    assert!(
        found.is_some(),
        "lookup by id must find the inserted profile"
    );
    let missing = settings
        .app_settings
        .synchronization_settings
        .find_profile("does-not-exist");
    assert!(missing.is_none(), "unknown id must return None");
}

#[test]
fn synchronization_settings_find_profile_mut_allows_mutation() {
    let mut settings = Settings::new();
    let profile = ServerProfile::new("Original");
    let id = profile.id.clone();
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(profile);
    let found = settings
        .app_settings
        .synchronization_settings
        .find_profile_mut(&id)
        .expect("profile should be present");
    found.name = "Renamed".into();
    let stored = settings
        .app_settings
        .synchronization_settings
        .find_profile(&id)
        .expect("profile should still be present after mutation");
    assert_eq!(stored.name, "Renamed");
}

#[test]
fn synchronization_settings_name_collides_is_case_insensitive_and_trimmed() {
    let mut settings = Settings::new();
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(ServerProfile::new("Fulgurant"));
    assert!(
        settings
            .app_settings
            .synchronization_settings
            .name_collides("  fulgurant  ", None),
        "case-insensitive comparison must match after trimming"
    );
    assert!(
        !settings
            .app_settings
            .synchronization_settings
            .name_collides("home", None),
        "different name must not collide"
    );
}

#[test]
fn synchronization_settings_name_collides_excludes_self() {
    let mut settings = Settings::new();
    let profile = ServerProfile::new("Office");
    let id = profile.id.clone();
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(profile);
    assert!(
        !settings
            .app_settings
            .synchronization_settings
            .name_collides("Office", Some(&id)),
        "exclude_id must skip the profile being edited"
    );
    assert!(
        settings
            .app_settings
            .synchronization_settings
            .name_collides("Office", Some("other-id")),
        "non-matching exclude_id must still detect the collision"
    );
}

#[test]
fn load_from_path_does_not_rewrite_new_shape_settings() {
    // Sanity check: the migration-rewrite path must not touch settings files
    // that are already in the new `profiles` shape.
    use crate::fulgur::settings::ServerProfile;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = Settings::new();
    settings
        .app_settings
        .synchronization_settings
        .profiles
        .push(ServerProfile::new("Already Migrated"));
    settings.save_to_path(&path).unwrap();
    let backup_path = crate::fulgur::utils::atomic_write::backup_path_for(&path);
    assert!(
        !backup_path.exists(),
        "no backup expected before any rewrite occurs"
    );

    let _loaded = Settings::load_from_path(&path).unwrap();
    assert!(
        !backup_path.exists(),
        "loading new-shape settings must not trigger a rewrite (which would create a backup)"
    );
}

#[test]
fn save_to_path_creates_backup_of_previous_file() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let backup = dir.path().join("settings.json.bak");

    let mut settings = Settings::new();
    settings.editor_settings.font_size = 16.0;
    settings.save_to_path(&path).unwrap();
    assert!(!backup.exists(), "no backup before second save");

    settings.editor_settings.font_size = 20.0;
    settings.save_to_path(&path).unwrap();
    assert!(backup.exists(), "backup created on second save");

    let backup_settings = Settings::load_from_path(&backup).unwrap();
    assert!((backup_settings.editor_settings.font_size - 16.0_f32).abs() < f32::EPSILON);
}

#[test]
fn load_from_path_recovers_settings_from_backup_when_primary_is_corrupted() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let backup = dir.path().join("settings.json.bak");

    let mut settings = Settings::new();
    settings.editor_settings.font_size = 18.0;
    Settings::save_to_path(&settings, &backup).unwrap();

    std::fs::write(&path, b"not valid json").unwrap();

    let recovered = Settings::load_from_path(&path).unwrap();
    assert!((recovered.editor_settings.font_size - 18.0_f32).abs() < f32::EPSILON);
}

#[test]
fn load_from_path_returns_error_when_both_primary_and_backup_are_corrupted() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let backup = dir.path().join("settings.json.bak");

    std::fs::write(&path, b"bad primary").unwrap();
    std::fs::write(&backup, b"bad backup").unwrap();

    let result = Settings::load_from_path(&path);
    assert!(result.is_err());
}

/// List the files an unusable settings file was moved aside to.
///
/// ### Arguments
/// - `dir`: The directory holding `settings.json`
///
/// ### Returns
/// - `Vec<PathBuf>`: Every `settings.json.corrupt-*` file in `dir`
fn files_kept_aside(dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("settings.json.corrupt-"))
        })
        .collect()
}

#[test]
fn settings_load_with_missing_required_fields_keeps_present_ones_and_defaults_the_rest() {
    let json = r#"{
        "editor_settings": { "font_size": 18.0 },
        "app_settings": { "theme": "Default Dark" }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    let defaults = Settings::new();
    assert!((settings.editor_settings.font_size - 18.0_f32).abs() < f32::EPSILON);
    assert_eq!(settings.app_settings.theme, "Default Dark");
    assert_eq!(
        settings.editor_settings.tab_size,
        defaults.editor_settings.tab_size
    );
    assert!(
        settings.editor_settings.markdown_settings == defaults.editor_settings.markdown_settings
    );
    assert_eq!(
        settings.app_settings.confirm_exit,
        defaults.app_settings.confirm_exit
    );
    assert!(settings.recent_files == defaults.recent_files);
}

#[test]
fn load_for_startup_treats_a_missing_file_as_a_first_run() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");

    let startup = Settings::load_for_startup_from_path(&path);

    assert!(startup.is_first_run);
    assert!(startup.load_problem.is_none());
    assert!(startup.settings == Settings::new());
}

#[test]
fn load_for_startup_reads_a_valid_file_without_reporting_a_problem() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = Settings::new();
    settings.editor_settings.font_size = 18.0;
    settings.save_to_path(&path).unwrap();

    let startup = Settings::load_for_startup_from_path(&path);

    assert!(!startup.is_first_run);
    assert!(startup.load_problem.is_none());
    assert!(startup.settings == settings);
    assert!(path.exists(), "a valid settings file must stay in place");
}

#[test]
fn load_for_startup_keeps_an_unparsable_file_out_of_later_saves() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let hand_edited = b"{ \"editor_settings\": { \"font_size\": 18.0, } }";
    std::fs::write(&path, hand_edited).unwrap();

    let startup = Settings::load_for_startup_from_path(&path);

    assert!(!startup.is_first_run, "a broken file is not a first run");
    assert!(startup.load_problem.is_some());
    assert!(startup.settings == Settings::new());
    assert!(!path.exists(), "the unusable file must be moved aside");
    let kept = files_kept_aside(dir.path());
    assert_eq!(kept.len(), 1);
    assert_eq!(std::fs::read(&kept[0]).unwrap(), hand_edited);

    startup.settings.save_to_path(&path).unwrap();
    startup.settings.save_to_path(&path).unwrap();
    assert_eq!(
        std::fs::read(&kept[0]).unwrap(),
        hand_edited,
        "saving the defaults must not touch the file kept aside"
    );
}

#[test]
fn load_for_startup_restores_the_backup_and_keeps_both_files() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let backup = dir.path().join("settings.json.bak");
    let mut backed_up = Settings::new();
    backed_up.editor_settings.font_size = 18.0;
    backed_up.save_to_path(&backup).unwrap();
    std::fs::write(&path, b"not valid json").unwrap();

    let startup = Settings::load_for_startup_from_path(&path);

    assert!(!startup.is_first_run);
    assert!(startup.load_problem.is_some());
    assert!(startup.settings == backed_up);
    assert_eq!(
        std::fs::read(&files_kept_aside(dir.path())[0]).unwrap(),
        b"not valid json"
    );

    startup.settings.save_to_path(&path).unwrap();
    assert!(
        Settings::load_from_path(&backup).unwrap() == backed_up,
        "the first save after recovery must leave the good backup alone"
    );
}

#[test]
fn load_for_startup_keeps_restored_settings_across_launches_without_a_save() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    let backup = dir.path().join("settings.json.bak");
    let mut backed_up = Settings::new();
    backed_up.editor_settings.font_size = 18.0;
    backed_up.save_to_path(&backup).unwrap();
    std::fs::write(&path, b"not valid json").unwrap();

    let recovered = Settings::load_for_startup_from_path(&path);
    let relaunched = Settings::load_for_startup_from_path(&path);

    assert!(recovered.settings == backed_up);
    assert!(!relaunched.is_first_run, "a relaunch is not a first run");
    assert!(relaunched.load_problem.is_none());
    assert!(relaunched.settings == backed_up);
    assert!(Settings::load_from_path(&backup).unwrap() == backed_up);
}

#[test]
fn load_for_startup_reports_an_unreadable_file_instead_of_a_first_run() {
    // A directory in place of the file fails to read with an error other than
    // `NotFound` on every platform, without relying on permissions that a root
    // test runner would bypass.
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::create_dir(&path).unwrap();

    let startup = Settings::load_for_startup_from_path(&path);

    assert!(
        !startup.is_first_run,
        "an unreadable file is not a first run"
    );
    assert!(startup.load_problem.is_some());
    assert!(!path.exists(), "the unreadable entry must be moved aside");
    assert_eq!(files_kept_aside(dir.path()).len(), 1);
}

#[cfg(feature = "gpui-test-support")]
mod gpui_settings_propagation_tests {
    use crate::fulgur::WindowInit;
    use crate::fulgur::settings::SettingsWriter;
    use crate::fulgur::{Fulgur, shared_state::SharedAppState};
    use gpui_kit::{AppContext, BorrowAppContext, Entity, TestAppContext, WindowId, WindowOptions};

    use std::path::PathBuf;

    use crate::test_support::{
        open_test_window_with, register_window_in_global_manager, setup_test_globals,
    };

    /// Open a test window with a mounted `Fulgur` root view.
    ///
    /// ### Arguments
    /// - `cx`: The GPUI test app context used to open the window.
    ///
    /// ### Returns
    /// - `(WindowId, Entity<Fulgur>)`: The opened window ID and owned `Fulgur` entity.
    fn open_window_with_fulgur(cx: &mut TestAppContext) -> (WindowId, Entity<Fulgur>) {
        let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
            let window_id = window.window_handle().window_id();
            let fulgur = Fulgur::new(window, cx, window_id, WindowInit::Empty);
            let root = cx.new(|cx| gpui_kit::component::Root::new(fulgur.clone(), window, cx));
            (root, fulgur)
        });
        (window.window_id(), fulgur)
    }

    #[gpui_kit::test]
    fn test_update_and_propagate_settings_publishes_to_shared_state(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (window_id, fulgur) = open_window_with_fulgur(cx);
        register_window_in_global_manager(cx, window_id, &fulgur);
        cx.update(|cx| {
            fulgur.update(cx, |this, cx| {
                this.settings.app_settings.theme = "Tokyo Night".into();
                this.settings.app_settings.confirm_exit = false;
                this.update_and_propagate_settings(cx)
                    .expect("settings update should succeed");
            });
            let shared_settings = cx.global::<SharedAppState>().settings.clone();
            assert_eq!(shared_settings.app_settings.theme, "Tokyo Night");
            assert!(!shared_settings.app_settings.confirm_exit);
        });
    }

    #[gpui_kit::test]
    fn test_update_and_propagate_settings_publishes_even_when_save_fails(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (_window_id_one, fulgur_one) = open_window_with_fulgur(cx);
        let (_window_id_two, fulgur_two) = open_window_with_fulgur(cx);
        let unwritable_target = tempfile::tempdir().expect("temp dir should be created");
        cx.update(|cx| {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.settings_writer =
                    SettingsWriter::with_path(unwritable_target.path().to_path_buf());
            });
            fulgur_one.update(cx, |this, cx| {
                this.settings.app_settings.theme = "Tokyo Night".into();
                this.settings.editor_settings.show_line_numbers = false;
                assert!(
                    this.update_and_propagate_settings(cx).is_err(),
                    "writing the settings over a directory must fail"
                );
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let shared_settings = &cx.global::<SharedAppState>().settings;
            assert_eq!(shared_settings.app_settings.theme, "Tokyo Night");
            assert!(!shared_settings.editor_settings.show_line_numbers);
            let other_window = fulgur_two.read(cx);
            assert_eq!(other_window.settings.app_settings.theme, "Tokyo Night");
            assert!(!other_window.settings.editor_settings.show_line_numbers);
        });
    }

    #[gpui_kit::test]
    fn test_settings_observer_applies_editor_settings_to_publisher_tabs(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (window_id, fulgur) = open_window_with_fulgur(cx);
        register_window_in_global_manager(cx, window_id, &fulgur);
        let colors_before = cx.update(|cx| {
            fulgur
                .read(cx)
                .get_active_editor_tab(cx)
                .expect("expected initial editor tab")
                .highlight_colors
        });
        cx.update(|cx| {
            fulgur.update(cx, |this, cx| {
                // Toggling highlight_colors swaps the tab's document color
                // provider, which is observable from outside via the tab's own
                // highlight_colors flag. The swap must happen through the
                // publisher's own global observer.
                this.settings.editor_settings.highlight_colors = !colors_before;
                this.update_and_propagate_settings(cx)
                    .expect("settings update should succeed");
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let colors_after = fulgur
                .read(cx)
                .get_active_editor_tab(cx)
                .expect("expected initial editor tab")
                .highlight_colors;
            assert_eq!(
                colors_after, !colors_before,
                "the publishing window's observer must apply editor settings to its own tabs"
            );
        });
    }

    #[gpui_kit::test]
    fn test_settings_observer_applies_shared_settings_to_other_windows(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (_window_id_one, fulgur_one) = open_window_with_fulgur(cx);
        let (_window_id_two, fulgur_two) = open_window_with_fulgur(cx);
        cx.update(|cx| {
            fulgur_one.update(cx, |this, cx| {
                this.settings.app_settings.theme = "Catppuccin Frappe".into();
                this.settings.editor_settings.show_line_numbers = false;
                this.update_and_propagate_settings(cx)
                    .expect("origin window should publish updated settings");
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let target = fulgur_two.read(cx);
            assert_eq!(target.settings.app_settings.theme, "Catppuccin Frappe");
            assert!(!target.settings.editor_settings.show_line_numbers);
        });
    }

    #[gpui_kit::test]
    fn test_recent_files_from_two_windows_survive_a_settings_change(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (_, fulgur_one) = open_window_with_fulgur(cx);
        let (_, fulgur_two) = open_window_with_fulgur(cx);
        let first_file = PathBuf::from("/two-windows/first.txt");
        let second_file = PathBuf::from("/two-windows/second.txt");
        cx.update(|cx| {
            fulgur_one.update(cx, |this, cx| {
                this.record_recent_file(first_file.clone(), cx);
            });
        });
        cx.update(|cx| {
            fulgur_two.update(cx, |this, cx| {
                this.record_recent_file(second_file.clone(), cx);
            });
        });
        cx.run_until_parked();
        let expected = vec![second_file, first_file];
        cx.update(|cx| {
            assert_eq!(
                cx.global::<SharedAppState>().settings.get_recent_files(),
                expected
            );
            assert_eq!(fulgur_one.read(cx).settings.get_recent_files(), expected);
            assert_eq!(fulgur_two.read(cx).settings.get_recent_files(), expected);
        });
        cx.update(|cx| {
            fulgur_two.update(cx, |this, cx| {
                this.settings.app_settings.confirm_exit = false;
                this.update_and_propagate_settings(cx)
                    .expect("settings update should succeed");
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(
                cx.global::<SharedAppState>().settings.get_recent_files(),
                expected,
                "a settings change in one window must not drop files recorded by another"
            );
            assert_eq!(fulgur_one.read(cx).settings.get_recent_files(), expected);
        });
    }

    #[gpui_kit::test]
    fn test_theme_only_global_update_keeps_settings_snapshot_identical(cx: &mut TestAppContext) {
        setup_test_globals(cx);
        let (_, fulgur) = open_window_with_fulgur(cx);
        let before = cx.update(|cx| fulgur.read(cx).settings.clone());
        cx.update(|cx| {
            cx.update_global::<SharedAppState, _>(|shared, _| {
                shared.themes = None;
            });
        });
        cx.run_until_parked();
        cx.update(|cx| {
            let this = fulgur.read(cx);
            assert!(
                this.settings == before,
                "a global update that leaves settings identical should not change the window snapshot"
            );
        });
    }
}

#[test]
fn app_settings_default_to_the_unified_title_bar() {
    let app_settings = AppSettings::new();
    assert_eq!(app_settings.title_bar_style, TitleBarStyle::Unified);
}

#[test]
fn classic_title_bar_does_not_report_the_unified_layout() {
    let mut app_settings = AppSettings::new();
    app_settings.title_bar_style = TitleBarStyle::Classic;
    assert!(
        !app_settings.uses_unified_title_bar(),
        "the classic title bar must never report the unified layout"
    );
}

#[test]
fn unified_title_bar_is_reported_on_every_platform() {
    let mut app_settings = AppSettings::new();
    app_settings.title_bar_style = TitleBarStyle::Unified;
    assert!(
        app_settings.uses_unified_title_bar(),
        "the unified layout is supported on every platform"
    );
}

#[test]
fn settings_load_without_title_bar_style_defaults_to_unified() {
    // Settings files written before the option existed have no `title_bar_style` key.
    let json = r#"{
        "editor_settings": {
            "show_line_numbers": true,
            "show_indent_guides": true,
            "soft_wrap": false,
            "font_size": 14.0,
            "tab_size": 4,
            "markdown_settings": {
                "show_markdown_preview": true,
                "show_markdown_toolbar": false
            },
            "watch_files": true
        },
        "app_settings": {
            "confirm_exit": true,
            "theme": "Default Light",
            "synchronization_settings": {
                "is_synchronization_activated": false
            }
        },
        "recent_files": {
            "files": [],
            "max_files": 10
        }
    }"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(
        settings.app_settings.title_bar_style,
        TitleBarStyle::Unified
    );
}

#[test]
fn window_blur_is_off_by_default_and_survives_a_serde_round_trip() {
    let mut settings = Settings::new();
    assert!(!settings.app_settings.window_blur);
    let mut json = serde_json::to_value(&settings).expect("settings should serialize");
    json["app_settings"]
        .as_object_mut()
        .expect("app settings should be an object")
        .retain(|key, _| !key.starts_with("window_") && key != "content_transparency");
    let older: Settings = serde_json::from_value(json).expect("older settings should load");
    assert!(!older.app_settings.window_blur);
    assert_eq!(older.app_settings.window_transparency, 40);
    assert_eq!(older.app_settings.content_transparency, 20);

    settings.app_settings.window_blur = true;
    settings.app_settings.window_transparency = 35;
    settings.app_settings.content_transparency = 15;
    let json = serde_json::to_string(&settings).expect("settings should serialize");
    let restored: Settings = serde_json::from_str(&json).expect("settings should deserialize");
    assert!(restored.app_settings.window_blur);
    assert_eq!(restored.app_settings.window_transparency, 35);
    assert_eq!(restored.app_settings.content_transparency, 15);
}

#[test]
fn title_bar_style_survives_a_serde_round_trip() {
    let mut settings = Settings::new();
    settings.app_settings.title_bar_style = TitleBarStyle::Classic;
    let json = serde_json::to_string(&settings).unwrap();
    let restored: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(
        restored.app_settings.title_bar_style,
        TitleBarStyle::Classic
    );
}

#[test]
fn ui_language_follows_the_system_when_absent_and_is_not_written() {
    let settings = Settings::new();
    assert_eq!(settings.app_settings.ui_language, None);
    let json = serde_json::to_string(&settings.app_settings).unwrap();
    assert!(!json.contains("ui_language"));
    let restored: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(restored.ui_language, None);
}

#[test]
fn ui_language_survives_a_serde_round_trip() {
    let mut settings = Settings::new();
    settings.app_settings.ui_language = Some("en".to_string());
    let json = serde_json::to_string(&settings).unwrap();
    let restored: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(restored.app_settings.ui_language.as_deref(), Some("en"));
}

#[test]
fn validate_keeps_an_unsupported_ui_language() {
    let mut settings = Settings::new();
    settings.app_settings.ui_language = Some("xx".to_string());
    settings.validate();
    assert_eq!(settings.app_settings.ui_language.as_deref(), Some("xx"));
}

#[test]
fn validate_clears_an_empty_ui_language() {
    let mut settings = Settings::new();
    settings.app_settings.ui_language = Some("  ".to_string());
    settings.validate();
    assert_eq!(settings.app_settings.ui_language, None);
}

#[test]
fn portable_recent_files_are_stored_relative_and_follow_a_moved_drive() {
    let base = std::env::temp_dir();
    let stick = PortableLayout::new(base.join("STICK").join("Fulgur"), base.join("STICK"));
    let moved = PortableLayout::new(base.join("MOVED").join("Fulgur"), base.join("MOVED"));
    let on_stick = base.join("STICK").join("Docs").join("notes.md");
    let elsewhere = base.join("HOME").join("hosts");
    let mut settings = Settings::new();
    settings.add_recent_file(elsewhere.clone());
    settings.add_recent_file(on_stick);

    let json = settings.to_settings_json(Some(&stick)).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
    let restored = Settings::from_settings_json(&json, Some(&moved)).unwrap();

    assert_eq!(
        raw["recent_files"]["files"][1],
        serde_json::json!(PathBuf::from("..").join("Docs").join("notes.md"))
    );
    assert_eq!(
        restored.get_recent_files(),
        [base.join("MOVED").join("Docs").join("notes.md"), elsewhere]
    );
    assert_eq!(
        settings.get_recent_files()[0],
        base.join("STICK").join("Docs").join("notes.md"),
        "persisting must not change the in-memory paths"
    );
}

#[test]
fn settings_json_is_unchanged_outside_portable_mode() {
    let mut settings = Settings::new();
    settings.add_recent_file(PathBuf::from("relative-looking.md"));

    let json = settings.to_settings_json(None).unwrap();

    assert_eq!(json, serde_json::to_string_pretty(&settings).unwrap());
}

#[test]
fn default_folder_is_unset_when_absent_and_is_not_written() {
    let settings = Settings::new();
    assert_eq!(settings.app_settings.default_folder, None);
    let json = serde_json::to_string(&settings.app_settings).unwrap();
    assert!(!json.contains("default_folder"));
    let restored: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(restored.default_folder, None);
}

#[test]
fn default_folder_survives_a_serde_round_trip() {
    let mut settings = Settings::new();
    settings.app_settings.default_folder = Some(PathBuf::from("/documents/notes"));
    let json = serde_json::to_string(&settings).unwrap();
    let restored: Settings = serde_json::from_str(&json).unwrap();
    assert_eq!(
        restored.app_settings.default_folder,
        Some(PathBuf::from("/documents/notes"))
    );
}

#[test]
fn validate_clears_an_empty_default_folder() {
    let mut settings = Settings::new();
    settings.app_settings.default_folder = Some(PathBuf::new());
    settings.validate();
    assert_eq!(settings.app_settings.default_folder, None);
}

#[test]
fn validate_keeps_a_default_folder_that_does_not_exist() {
    let missing = TempDir::new().unwrap().path().join("unmounted");
    let mut settings = Settings::new();
    settings.app_settings.default_folder = Some(missing.clone());
    settings.validate();
    assert_eq!(settings.app_settings.default_folder, Some(missing));
}

#[test]
fn reachable_default_folder_skips_a_folder_that_does_not_exist() {
    let dir = TempDir::new().unwrap();
    let mut settings = Settings::new();
    settings.app_settings.default_folder = Some(dir.path().join("unmounted"));
    assert_eq!(settings.app_settings.reachable_default_folder(), None);
    settings.app_settings.default_folder = Some(dir.path().to_path_buf());
    assert_eq!(
        settings.app_settings.reachable_default_folder(),
        Some(dir.path())
    );
}
