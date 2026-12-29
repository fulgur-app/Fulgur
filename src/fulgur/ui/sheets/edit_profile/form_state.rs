use crate::fulgur::settings::{ProfileId, ServerProfile, normalize_server_url};
use crate::fulgur::sync::access_token::DeviceKeySource;
use crate::fulgur::utils::crypto_helper::{
    load_device_api_key_from_keychain, save_device_api_key_to_keychain,
};
use gpui_kit::component::input::InputState;
use gpui_kit::{App, Entity};
use parking_lot::Mutex;
use std::sync::Arc;
use zeroize::Zeroizing;

/// Rollback state for a keychain write made by a Save that did not complete.
pub(super) enum KeyRollback {
    NoWrite,
    Written(Option<Zeroizing<String>>),
}

/// Form state shared between the sheet body, the Test connection button, and the Save handler.
pub(super) struct ProfileFormState {
    pub(super) profile_id: ProfileId, //Identifier of the profile being edited (or freshly minted for Add mode)
    pub(super) is_new: bool,          //True when this sheet is creating a new profile
    pub(super) name_input: Entity<InputState>,
    pub(super) server_url_input: Entity<InputState>,
    pub(super) email_input: Entity<InputState>,
    pub(super) device_key_input: Entity<InputState>,
    pub(super) is_active: Arc<Mutex<bool>>, //Per-profile activation flag held in a shared mutex
    pub(super) is_deduplication: Arc<Mutex<bool>>,
    pub(super) remove_device_key: Arc<Mutex<bool>>, //Whether saving should delete the stored device key when no new one is typed
    pub(super) device_key_rollback: Arc<Mutex<KeyRollback>>, //Snapshot of the device key replaced by a failed Save so Cancel can restore the keychain
    pub(super) own_key_fingerprint: Option<String>, //Fingerprint of this device's encryption public key, shown so other devices can verify it
}

/// Build a profile draft from the current form values.
///
/// ### Arguments
/// - `state`: The shared form state.
/// - `existing_public_key`: Existing public key to carry over for Edit mode;
///   `None` for Add mode (key generation happens later if needed).
/// - `cx`: The application context (used to read input values).
///
/// ### Returns
/// - `ServerProfile`: A profile struct populated from the form, its server URL
///   normalized by `normalize_server_url` when it passes validation.
pub(super) fn build_profile_from_form(
    state: &ProfileFormState,
    existing_public_key: Option<String>,
    cx: &App,
) -> ServerProfile {
    let name = state.name_input.read(cx).value().trim().to_string();
    let server_url = optional_text(&state.server_url_input.read(cx).value())
        .map(|url| normalize_server_url(&url).unwrap_or(url));
    let email = optional_text(&state.email_input.read(cx).value());
    ServerProfile {
        id: state.profile_id.clone(),
        name,
        is_active: *state.is_active.lock(),
        server_url,
        email,
        public_key: existing_public_key,
        is_deduplication: *state.is_deduplication.lock(),
    }
}

/// Convert an input value into the optional string used by `ServerProfile`.
///
/// ### Arguments
/// - `value`: The trimmed/untrimmed input string.
///
/// ### Returns
/// - `Some(String)`: The trimmed value when non-empty.
/// - `None`: When the trimmed value is empty.
pub(super) fn optional_text(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// What the form asks to do with the device key stored in the keychain.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) enum DeviceKeyEdit {
    Keep,
    Remove,
    Set(String),
}

/// Read what the form asks to do with the stored device key.
///
/// ### Arguments
/// - `state`: The shared form state.
/// - `cx`: The application context.
///
/// ### Returns
/// - `DeviceKeyEdit::Set(value)`: The user typed a new key, returned trimmed.
/// - `DeviceKeyEdit::Remove`: No key is typed and the user asked to remove the stored one.
/// - `DeviceKeyEdit::Keep`: No key is typed and the stored one must stay.
pub(super) fn read_device_key_edit(state: &ProfileFormState, cx: &App) -> DeviceKeyEdit {
    match optional_text(&state.device_key_input.read(cx).value()) {
        Some(key) => DeviceKeyEdit::Set(key),
        None if *state.remove_device_key.lock() => DeviceKeyEdit::Remove,
        None => DeviceKeyEdit::Keep,
    }
}

/// Read the device key a connection test authenticates with, without saving it.
///
/// ### Arguments
/// - `state`: The shared form state.
/// - `cx`: The application context.
///
/// ### Returns
/// - `DeviceKeySource::Unsaved(key)`: The user typed a key, tested as typed.
/// - `DeviceKeySource::Removed`: The user asked to remove the stored key.
/// - `DeviceKeySource::Stored`: The stored key stays in use.
pub(super) fn read_device_key_source(state: &ProfileFormState, cx: &App) -> DeviceKeySource {
    match read_device_key_edit(state, cx) {
        DeviceKeyEdit::Keep => DeviceKeySource::Stored,
        DeviceKeyEdit::Remove => DeviceKeySource::Removed,
        DeviceKeyEdit::Set(key) => DeviceKeySource::Unsaved(Zeroizing::new(key)),
    }
}

/// Apply the form's device key choice to the keychain.
///
/// ### Arguments
/// - `state`: The shared form state.
/// - `cx`: The application context.
///
/// ### Errors
/// - Returns the underlying keychain error if the previous key cannot be read or the
///   write fails.
///
/// ### Returns
/// - `Ok(())`: The keychain matches the form's choice.
/// - `Err(anyhow::Error)`: The keychain operation failed.
pub(super) fn apply_device_key_edit(state: &ProfileFormState, cx: &App) -> anyhow::Result<()> {
    let new_key = match read_device_key_edit(state, cx) {
        DeviceKeyEdit::Keep => return rollback_device_key(state),
        DeviceKeyEdit::Remove => None,
        DeviceKeyEdit::Set(key) => Some(key),
    };
    snapshot_device_key_for_rollback(state)?;
    save_device_api_key_to_keychain(&state.profile_id, new_key.as_deref())
}

/// Snapshot the existing keychain device key for rollback, once per sheet session.
///
/// ### Arguments
/// - `state`: The shared form state holding the rollback slot.
///
/// ### Errors
/// - Returns the underlying keychain error if the existing key cannot be read.
///
/// ### Returns
/// - `Ok(())`: The rollback slot holds the key stored before the first write.
/// - `Err(anyhow::Error)`: The existing key could not be read; the slot is unchanged.
fn snapshot_device_key_for_rollback(state: &ProfileFormState) -> anyhow::Result<()> {
    let mut rollback = state.device_key_rollback.lock();
    if matches!(*rollback, KeyRollback::NoWrite) {
        *rollback = KeyRollback::Written(load_device_api_key_from_keychain(&state.profile_id)?);
    }
    Ok(())
}

/// Restore the keychain device key to its pre-Save snapshot, then clear the snapshot so a
/// second dismissal path cannot replay it.
///
/// ### Arguments
/// - `state`: The shared form state holding the rollback slot.
///
/// ### Errors
/// - Returns the underlying keychain error if restoring the previous key fails.
///
/// ### Returns
/// - `Ok(())`: Either nothing needed rolling back, or the previous key was restored.
/// - `Err(anyhow::Error)`: The keychain restore write failed.
pub(super) fn rollback_device_key(state: &ProfileFormState) -> anyhow::Result<()> {
    let mut rollback = state.device_key_rollback.lock();
    if let KeyRollback::Written(previous) = &*rollback {
        save_device_api_key_to_keychain(
            &state.profile_id,
            previous.as_ref().map(|key| key.as_str()),
        )?;
    }
    *rollback = KeyRollback::NoWrite;
    Ok(())
}

/// Drop the pre-Save snapshot once the keychain state has been committed (Save) or
/// removed (Delete), so a later sheet dismissal leaves the keychain untouched.
///
/// ### Arguments
/// - `state`: The shared form state holding the rollback slot.
pub(super) fn discard_device_key_rollback(state: &ProfileFormState) {
    *state.device_key_rollback.lock() = KeyRollback::NoWrite;
}

#[cfg(test)]
mod tests {
    use super::optional_text;

    #[test]
    fn optional_text_returns_none_for_empty() {
        assert_eq!(optional_text(""), None);
    }

    #[test]
    fn optional_text_returns_none_for_whitespace() {
        assert_eq!(optional_text("   \t\n"), None);
    }

    #[test]
    fn optional_text_trims_surrounding_whitespace() {
        assert_eq!(optional_text("  value  "), Some("value".to_string()));
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
pub(super) mod gpui_tests {
    use super::{
        DeviceKeyEdit, KeyRollback, ProfileFormState, apply_device_key_edit,
        build_profile_from_form, discard_device_key_rollback, read_device_key_edit,
        rollback_device_key, snapshot_device_key_for_rollback,
    };
    use crate::fulgur::utils::crypto_helper::{
        load_device_api_key_from_keychain, save_device_api_key_to_keychain,
    };
    use crate::test_support::open_test_window;
    use gpui_kit::component::input::InputState;
    use gpui_kit::{App, AppContext, TestAppContext, Window, WindowOptions};
    use parking_lot::Mutex;
    use std::sync::Arc;

    /// Build a `ProfileFormState` whose inputs carry the given values, mirroring how the
    /// Add/Edit sheet seeds them, so the form-state assembly can be exercised in isolation.
    ///
    /// ### Arguments
    /// - `profile_id`: The id of the profile the form edits.
    /// - `is_new`: Whether the form creates a new profile.
    /// - `name`: The initial server name.
    /// - `url`: The initial server URL.
    /// - `email`: The initial email address.
    /// - `device_key`: The initial device key field value.
    /// - `is_active`: The initial activation flag.
    /// - `is_deduplication`: The initial deduplication flag.
    /// - `window`: The window owning the input entities.
    /// - `cx`: The application context.
    ///
    /// ### Returns
    /// - `ProfileFormState`: A form state with no pending keychain rollback.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::fulgur::ui::sheets::edit_profile) fn make_form_state(
        profile_id: &str,
        is_new: bool,
        name: &str,
        url: &str,
        email: &str,
        device_key: &str,
        is_active: bool,
        is_deduplication: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> ProfileFormState {
        let name = name.to_string();
        let url = url.to_string();
        let email = email.to_string();
        let device_key = device_key.to_string();
        ProfileFormState {
            profile_id: profile_id.to_string(),
            is_new,
            name_input: cx.new(|cx| InputState::new(window, cx).default_value(name)),
            server_url_input: cx.new(|cx| InputState::new(window, cx).default_value(url)),
            email_input: cx.new(|cx| InputState::new(window, cx).default_value(email)),
            device_key_input: cx.new(|cx| InputState::new(window, cx).default_value(device_key)),
            is_active: Arc::new(Mutex::new(is_active)),
            is_deduplication: Arc::new(Mutex::new(is_deduplication)),
            remove_device_key: Arc::new(Mutex::new(false)),
            device_key_rollback: Arc::new(Mutex::new(KeyRollback::NoWrite)),
            own_key_fingerprint: None,
        }
    }

    #[gpui_kit::test]
    fn build_profile_round_trips_every_field(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        open_test_window(cx, WindowOptions::default(), move |window, cx| {
            let state = make_form_state(
                "profile-1",
                false,
                "My Server",
                "https://example.com",
                "user@example.com",
                "",
                true,
                false,
                window,
                cx,
            );
            let public_key = Some("pubkey".to_string());
            let profile = build_profile_from_form(&state, public_key.clone(), cx);
            assert_eq!(profile.id, "profile-1");
            assert_eq!(profile.name, "My Server");
            assert_eq!(profile.server_url, Some("https://example.com".to_string()));
            assert_eq!(profile.email, Some("user@example.com".to_string()));
            assert_eq!(profile.public_key, public_key);
            assert!(profile.is_active);
            assert!(!profile.is_deduplication);
            cx.new(|_| EmptyView)
        });
    }

    #[gpui_kit::test]
    fn build_profile_normalizes_whitespace_fields(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        open_test_window(cx, WindowOptions::default(), move |window, cx| {
            let state = make_form_state(
                "profile-2",
                true,
                "  Trimmed Name  ",
                "   ",
                "",
                "",
                false,
                true,
                window,
                cx,
            );
            let profile = build_profile_from_form(&state, None, cx);
            assert_eq!(profile.name, "Trimmed Name");
            assert_eq!(profile.server_url, None);
            assert_eq!(profile.email, None);
            assert_eq!(profile.public_key, None);
            cx.new(|_| EmptyView)
        });
    }

    #[gpui_kit::test]
    fn read_device_key_edit_classifies_each_state(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        open_test_window(cx, WindowOptions::default(), move |window, cx| {
            let cases = [
                ("", false, DeviceKeyEdit::Keep),
                ("  ", false, DeviceKeyEdit::Keep),
                ("", true, DeviceKeyEdit::Remove),
                (
                    " secret-key ",
                    false,
                    DeviceKeyEdit::Set("secret-key".to_string()),
                ),
                (
                    "secret-key",
                    true,
                    DeviceKeyEdit::Set("secret-key".to_string()),
                ),
            ];
            for (typed, remove, expected) in cases {
                let state =
                    make_form_state("p", false, "n", "", "", typed, true, false, window, cx);
                *state.remove_device_key.lock() = remove;
                assert_eq!(
                    read_device_key_edit(&state, cx),
                    expected,
                    "typed {typed:?}, remove {remove}"
                );
            }
            cx.new(|_| EmptyView)
        });
    }

    /// Seed the keychain, simulate the write of a Save that failed, then run `finish` and return
    /// what the keychain holds afterwards.
    fn device_key_after_test_write(
        profile_id: &str,
        initial: Option<&str>,
        is_new: bool,
        finish: impl FnOnce(&ProfileFormState) + 'static,
        cx: &mut TestAppContext,
    ) -> Option<String> {
        let profile_id = profile_id.to_string();
        let initial = initial.map(str::to_string);
        let result = Arc::new(Mutex::new(None));
        let result_out = Arc::clone(&result);
        cx.update(gpui_kit::init);
        open_test_window(cx, WindowOptions::default(), move |window, cx| {
            save_device_api_key_to_keychain(&profile_id, initial.as_deref())
                .expect("seed keychain");
            let state = make_form_state(
                &profile_id,
                is_new,
                "n",
                "",
                "",
                "typed-key",
                true,
                false,
                window,
                cx,
            );
            apply_device_key_edit(&state, cx).expect("failed-save write");
            finish(&state);
            *result_out.lock() = load_device_api_key_from_keychain(&profile_id)
                .expect("read keychain")
                .map(|key| key.as_str().to_owned());
            save_device_api_key_to_keychain(&profile_id, None).expect("clean keychain");
            cx.new(|_| EmptyView)
        });
        result.lock().take()
    }

    #[gpui_kit::test]
    fn rollback_restores_the_previous_key_of_an_existing_profile(cx: &mut TestAppContext) {
        let stored = device_key_after_test_write(
            "rollback-existing",
            Some("original-key"),
            false,
            |state| rollback_device_key(state).expect("rollback"),
            cx,
        );
        assert_eq!(stored.as_deref(), Some("original-key"));
    }

    #[gpui_kit::test]
    fn rollback_removes_the_orphan_key_of_a_new_profile(cx: &mut TestAppContext) {
        let stored = device_key_after_test_write(
            "rollback-new",
            None,
            true,
            |state| rollback_device_key(state).expect("rollback"),
            cx,
        );
        assert_eq!(stored, None);
    }

    #[gpui_kit::test]
    fn rollback_runs_once_across_dismissal_paths(cx: &mut TestAppContext) {
        let stored = device_key_after_test_write(
            "rollback-once",
            Some("original-key"),
            false,
            |state| {
                rollback_device_key(state).expect("first rollback");
                save_device_api_key_to_keychain(&state.profile_id, Some("later-key"))
                    .expect("later write");
                rollback_device_key(state).expect("second rollback");
            },
            cx,
        );
        assert_eq!(stored.as_deref(), Some("later-key"));
    }

    #[gpui_kit::test]
    fn snapshot_keeps_the_first_key_across_repeated_tests(cx: &mut TestAppContext) {
        let stored = device_key_after_test_write(
            "rollback-snapshot-once",
            Some("original-key"),
            false,
            |state| {
                snapshot_device_key_for_rollback(state).expect("snapshot");
                rollback_device_key(state).expect("rollback");
            },
            cx,
        );
        assert_eq!(stored.as_deref(), Some("original-key"));
    }

    #[gpui_kit::test]
    fn discarded_rollback_keeps_the_committed_key(cx: &mut TestAppContext) {
        let stored = device_key_after_test_write(
            "rollback-discarded",
            Some("original-key"),
            false,
            |state| {
                discard_device_key_rollback(state);
                rollback_device_key(state).expect("rollback");
            },
            cx,
        );
        assert_eq!(stored.as_deref(), Some("typed-key"));
    }

    struct EmptyView;

    impl gpui_kit::Render for EmptyView {
        fn render(
            &mut self,
            _window: &mut Window,
            _cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }
}
