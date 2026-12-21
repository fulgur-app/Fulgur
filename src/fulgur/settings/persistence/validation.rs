use crate::fulgur::settings::{MAX_PROFILES, Settings, normalize_server_url};

const FONT_SIZE_MIN: f32 = 6.0;
const FONT_SIZE_MAX: f32 = 72.0;
const TAB_SIZE_MIN: usize = 1;
const TAB_SIZE_MAX: usize = 16;
const MAX_RECENT_FILES_MAX: usize = 100;

impl Settings {
    /// Clamp numeric fields into safe ranges and discard malformed optional strings
    pub fn validate(&mut self) {
        let es = &mut self.editor_settings;
        if es.font_size < FONT_SIZE_MIN || es.font_size > FONT_SIZE_MAX || !es.font_size.is_finite()
        {
            log::warn!(
                "font_size {} is out of range [{}, {}], clamping",
                es.font_size,
                FONT_SIZE_MIN,
                FONT_SIZE_MAX
            );
            es.font_size = es.font_size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
            if !es.font_size.is_finite() {
                es.font_size = 14.0;
            }
        }
        if es.tab_size < TAB_SIZE_MIN || es.tab_size > TAB_SIZE_MAX {
            log::warn!(
                "tab_size {} is out of range [{}, {}], clamping",
                es.tab_size,
                TAB_SIZE_MIN,
                TAB_SIZE_MAX
            );
            es.tab_size = es.tab_size.clamp(TAB_SIZE_MIN, TAB_SIZE_MAX);
        }

        if self.recent_files.max_files > MAX_RECENT_FILES_MAX {
            log::warn!(
                "max_recent_files {} exceeds maximum {}, clamping",
                self.recent_files.max_files,
                MAX_RECENT_FILES_MAX
            );
            self.recent_files.max_files = MAX_RECENT_FILES_MAX;
        }

        let ui_language = &mut self.app_settings.ui_language;
        if ui_language
            .as_deref()
            .is_some_and(|code| code.trim().is_empty())
        {
            log::warn!("Empty ui_language, following the system language");
            *ui_language = None;
        }
        if let Some(code) = ui_language.as_deref()
            && !crate::fulgur::i18n::is_supported_locale(code)
        {
            log::warn!("Unsupported ui_language '{code}', following the system language");
        }

        let default_folder = &mut self.app_settings.default_folder;
        if default_folder
            .as_deref()
            .is_some_and(|folder| folder.as_os_str().is_empty())
        {
            log::warn!("Empty default_folder, Save As starts in the working directory");
            *default_folder = None;
        }

        let sync = &mut self.app_settings.synchronization_settings;
        if sync.profiles.len() > MAX_PROFILES {
            log::warn!(
                "synchronization_settings.profiles count {} exceeds maximum {}, truncating",
                sync.profiles.len(),
                MAX_PROFILES
            );
            sync.profiles.truncate(MAX_PROFILES);
        }
        for profile in &mut sync.profiles {
            if let Some(url_str) = profile.server_url.take() {
                profile.server_url = match normalize_server_url(&url_str) {
                    Ok(normalized) => Some(normalized),
                    Err(e) => {
                        log::warn!(
                            "Invalid server_url for profile '{}', clearing: {url_str} ({e})",
                            profile.name
                        );
                        None
                    }
                };
            }
            if let Some(ref email) = profile.email.clone()
                && !is_valid_email(email.trim())
            {
                log::warn!(
                    "Invalid email for profile '{}', clearing: {}",
                    profile.name,
                    email
                );
                profile.email = None;
            }
        }
    }
}

/// Check whether a string is a plausibly-valid email address.
///
/// ### Arguments
/// - `email`: The candidate email address (already trimmed by the caller).
///
/// ### Returns
/// - `true`: The address passes the structural checks.
/// - `false`: The address is empty, malformed, or contains whitespace.
fn is_valid_email(email: &str) -> bool {
    if email.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.contains('@') {
        return false;
    }
    let mut labels = domain.split('.');
    labels.clone().count() >= 2 && labels.all(|label| !label.is_empty())
}

#[cfg(test)]
mod tests {
    use super::is_valid_email;

    #[test]
    fn accepts_well_formed_addresses() {
        assert!(is_valid_email("user@example.com"));
        assert!(is_valid_email("first.last@sub.example.co.uk"));
        assert!(is_valid_email("a@b.io"));
    }

    #[test]
    fn rejects_malformed_addresses() {
        assert!(!is_valid_email(""));
        assert!(!is_valid_email("plainaddress"));
        assert!(!is_valid_email("@example.com"));
        assert!(!is_valid_email("user@"));
        assert!(!is_valid_email("user@.com"));
        assert!(!is_valid_email("user@exam."));
        assert!(!is_valid_email("user@example"));
        assert!(!is_valid_email("user@exam ple.com"));
        assert!(!is_valid_email("us er@example.com"));
        assert!(!is_valid_email("user@@example.com"));
        assert!(!is_valid_email("user@host@example.com"));
    }
}
