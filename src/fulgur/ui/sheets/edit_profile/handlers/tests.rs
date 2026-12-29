use super::{
    confirm_delete_profile, handle_cancel, handle_dismiss, handle_save, handle_test_connection,
};
use crate::fulgur::Fulgur;
use crate::fulgur::settings::ServerProfile;
use crate::fulgur::shared_state::SharedAppState;
use crate::fulgur::sync::access_token::get_valid_token;
use crate::fulgur::ui::sheets::edit_profile::form_state::{
    ProfileFormState, apply_device_key_edit, gpui_tests::make_form_state,
};
use crate::fulgur::utils::crypto_helper::{
    load_device_api_key_from_keychain, save_device_api_key_to_keychain,
    set_device_api_key_unreadable,
};
use crate::test_support::{
    dispatch_dialog_action, has_active_dialog, open_rendered_window, setup_test_globals_with,
};
use gpui_kit::base::actions::{Cancel, Confirm};
use gpui_kit::component::WindowExt;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, Entity, TestAppContext, VisualTestContext, Window};
use std::sync::Arc;
use std::time::Duration;

const TYPED_KEY: &str = "typed-key";
const ORIGINAL_KEY: &str = "original-key";
const LIVE_TOKEN: &str = "live-token";
/// An HTTPS URL nothing listens on, so a ping started by a test fails fast offline.
const UNREACHABLE_URL: &str = "https://127.0.0.1:9";

/// Seed settings with an optional profile, then open a rendered `Fulgur` window.
///
/// ### Arguments
/// - `existing`: The profile to register before the window opens, if any.
/// - `cx`: The test application context.
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The Fulgur entity and its visual test context.
fn open_window_with_profile(
    existing: Option<ServerProfile>,
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, VisualTestContext) {
    setup_test_globals_with(cx, |settings| {
        settings
            .app_settings
            .synchronization_settings
            .profiles
            .extend(existing);
    });
    let (fulgur, _handle, visual_cx) = open_rendered_window(cx);
    (fulgur, visual_cx)
}

/// Build an inactive profile with a fixed id, so a test owns its keychain entry.
///
/// ### Arguments
/// - `profile_id`: The id to assign.
/// - `name`: The profile name.
///
/// ### Returns
/// - `ServerProfile`: The profile, with activation off so saving never opens a connection.
fn inactive_profile(profile_id: &str, name: &str) -> ServerProfile {
    let mut profile = ServerProfile::new(name);
    profile.id = profile_id.to_string();
    profile
}

/// Build the shared form state the sheet hands to its handlers, with `TYPED_KEY` typed in.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window hosting the form.
/// - `profile_id`: The id of the profile being edited or created.
/// - `is_new`: Whether the form creates a new profile.
/// - `name`: The server name typed in the form.
/// - `url`: The server URL typed in the form.
///
/// ### Returns
/// - `Arc<ProfileFormState>`: The form state for an inactive profile.
fn open_form(
    visual_cx: &mut VisualTestContext,
    profile_id: &str,
    is_new: bool,
    name: &str,
    url: &str,
) -> Arc<ProfileFormState> {
    visual_cx.update(|window, cx| {
        Arc::new(make_form_state(
            profile_id, is_new, name, url, "", TYPED_KEY, false, false, window, cx,
        ))
    })
}

/// Write the typed device key the way a Save does before its settings update fails.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window hosting the form.
/// - `state`: The form state whose device key is written.
fn write_key_as_failed_save(visual_cx: &mut VisualTestContext, state: &ProfileFormState) {
    visual_cx.update(|_window, cx| {
        apply_device_key_edit(state, cx).expect("failed-save write");
    });
}

/// Read the device key currently stored for a profile.
///
/// ### Arguments
/// - `profile_id`: The profile whose key is read.
///
/// ### Returns
/// - `Some(String)`: The stored key.
/// - `None`: No key is stored.
fn stored_key(profile_id: &str) -> Option<String> {
    load_device_api_key_from_keychain(profile_id)
        .expect("read keychain")
        .map(|key| key.as_str().to_owned())
}

/// Look up a profile in the window's settings.
///
/// ### Arguments
/// - `fulgur`: The Fulgur entity owning the settings.
/// - `visual_cx`: The visual test context of its window.
/// - `profile_id`: The id to look up.
///
/// ### Returns
/// - `Some(ServerProfile)`: The registered profile.
/// - `None`: No profile with that id is registered.
fn find_profile(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    profile_id: &str,
) -> Option<ServerProfile> {
    visual_cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .settings
            .app_settings
            .synchronization_settings
            .find_profile(profile_id)
            .cloned()
    })
}

#[gpui_kit::test]
fn cancel_restores_the_key_replaced_by_a_failed_save(cx: &mut TestAppContext) {
    let id = "handlers-cancel-existing";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Server")), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let state = open_form(&mut visual_cx, id, false, "Server", "");
    write_key_as_failed_save(&mut visual_cx, &state);
    assert_eq!(stored_key(id).as_deref(), Some(TYPED_KEY));

    visual_cx.update(|window, cx| handle_cancel(&fulgur, &state, window, cx));

    assert_eq!(stored_key(id).as_deref(), Some(ORIGINAL_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn save_and_cancel_keep_a_stored_key_that_cannot_be_read(cx: &mut TestAppContext) {
    let id = "handlers-save-unreadable";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Before")), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let state = open_form(&mut visual_cx, id, false, "After", "");
    set_device_api_key_unreadable(id, true);

    visual_cx.update(|window, cx| handle_save(&fulgur, &state, window, cx));
    let name_after_save = find_profile(&fulgur, &mut visual_cx, id).map(|profile| profile.name);
    set_device_api_key_unreadable(id, false);
    let key_after_save = stored_key(id);
    visual_cx.update(|window, cx| handle_cancel(&fulgur, &state, window, cx));

    assert_eq!(name_after_save.as_deref(), Some("Before"));
    assert_eq!(key_after_save.as_deref(), Some(ORIGINAL_KEY));
    assert_eq!(stored_key(id).as_deref(), Some(ORIGINAL_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn cancel_on_a_new_profile_leaves_no_key_behind(cx: &mut TestAppContext) {
    let id = "handlers-cancel-new";
    let (fulgur, mut visual_cx) = open_window_with_profile(None, cx);
    let state = open_form(&mut visual_cx, id, true, "Fresh", "");
    write_key_as_failed_save(&mut visual_cx, &state);

    visual_cx.update(|window, cx| handle_cancel(&fulgur, &state, window, cx));

    assert_eq!(stored_key(id), None);
    assert!(find_profile(&fulgur, &mut visual_cx, id).is_none());
}

#[gpui_kit::test]
fn save_commits_the_profile_and_a_later_dismissal_keeps_the_key(cx: &mut TestAppContext) {
    let id = "handlers-save-new";
    let (fulgur, mut visual_cx) = open_window_with_profile(None, cx);
    let state = open_form(&mut visual_cx, id, true, "Saved", "https://example.com");
    write_key_as_failed_save(&mut visual_cx, &state);

    visual_cx.update(|window, cx| handle_save(&fulgur, &state, window, cx));
    handle_dismiss(&state);

    let profile = find_profile(&fulgur, &mut visual_cx, id).expect("profile saved");
    assert_eq!(profile.name, "Saved");
    assert_eq!(profile.server_url.as_deref(), Some("https://example.com"));
    assert_eq!(stored_key(id).as_deref(), Some(TYPED_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn save_updates_an_existing_profile_in_place(cx: &mut TestAppContext) {
    let id = "handlers-save-existing";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Before")), cx);
    let state = open_form(&mut visual_cx, id, false, "After", "");

    visual_cx.update(|window, cx| handle_save(&fulgur, &state, window, cx));

    let profile = find_profile(&fulgur, &mut visual_cx, id).expect("profile kept");
    assert_eq!(profile.name, "After");
    assert_eq!(stored_key(id).as_deref(), Some(TYPED_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn invalid_save_writes_neither_settings_nor_keychain(cx: &mut TestAppContext) {
    let id = "handlers-save-invalid";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Server")), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let state = open_form(&mut visual_cx, id, false, "   ", "");

    visual_cx.update(|window, cx| handle_save(&fulgur, &state, window, cx));

    let profile = find_profile(&fulgur, &mut visual_cx, id).expect("profile kept");
    assert_eq!(profile.name, "Server");
    assert_eq!(stored_key(id).as_deref(), Some(ORIGINAL_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn http_save_waits_for_confirmation(cx: &mut TestAppContext) {
    let id = "handlers-save-http";
    let (fulgur, mut visual_cx) = open_window_with_profile(None, cx);
    let state = open_form(&mut visual_cx, id, true, "Plain", "http://example.com");

    visual_cx.update(|window, cx| handle_save(&fulgur, &state, window, cx));

    assert!(has_active_dialog(&mut visual_cx));
    assert!(find_profile(&fulgur, &mut visual_cx, id).is_none());
    assert_eq!(stored_key(id), None);

    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });

    assert!(find_profile(&fulgur, &mut visual_cx, id).is_some());
    assert_eq!(stored_key(id).as_deref(), Some(TYPED_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn http_test_connection_writes_no_key_until_confirmed(cx: &mut TestAppContext) {
    let id = "handlers-test-http";
    let (fulgur, mut visual_cx) = open_window_with_profile(None, cx);
    let state = open_form(&mut visual_cx, id, true, "Plain", "http://example.com");

    visual_cx.update(|window, cx| handle_test_connection(&fulgur, &state, window, cx));

    assert!(has_active_dialog(&mut visual_cx));
    assert_eq!(stored_key(id), None);

    dispatch_dialog_action(&mut visual_cx, Cancel);

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(stored_key(id), None);
}

#[gpui_kit::test]
fn test_connection_leaves_the_keychain_and_the_live_token_untouched(cx: &mut TestAppContext) {
    let id = "handlers-test-untouched";
    let profile = inactive_profile(id, "Server");
    let (fulgur, mut visual_cx) = open_window_with_profile(Some(profile.clone()), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let (token_state, http_agent) = visual_cx.update(|_window, cx| {
        let shared = cx.global::<SharedAppState>();
        (
            shared.sync_state_for(id).token_state.clone(),
            Arc::clone(&shared.http_agent),
        )
    });
    token_state.inject_token_for_test(LIVE_TOKEN.to_string(), Duration::from_hours(1));
    let state = open_form(&mut visual_cx, id, false, "Server", UNREACHABLE_URL);

    visual_cx.update(|window, cx| handle_test_connection(&fulgur, &state, window, cx));

    assert!(!has_active_dialog(&mut visual_cx));
    assert_eq!(stored_key(id).as_deref(), Some(ORIGINAL_KEY));
    let live_token = get_valid_token(&profile, &token_state, &http_agent).expect("cached token");
    assert_eq!(live_token, LIVE_TOKEN);
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

#[gpui_kit::test]
fn cancelled_delete_keeps_the_profile(cx: &mut TestAppContext) {
    let id = "handlers-delete-cancel";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Server")), cx);
    let state = open_form(&mut visual_cx, id, false, "Server", "");

    visual_cx.update(|window, cx| confirm_delete_profile(&fulgur, &state, window, cx));
    dispatch_dialog_action(&mut visual_cx, Cancel);

    assert!(!has_active_dialog(&mut visual_cx));
    assert!(find_profile(&fulgur, &mut visual_cx, id).is_some());
}

#[gpui_kit::test]
fn confirmed_delete_removes_the_profile_without_restoring_its_key(cx: &mut TestAppContext) {
    let id = "handlers-delete-confirm";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Server")), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let state = open_form(&mut visual_cx, id, false, "Server", "");
    write_key_as_failed_save(&mut visual_cx, &state);

    visual_cx.update(|window, cx| confirm_delete_profile(&fulgur, &state, window, cx));
    dispatch_dialog_action(&mut visual_cx, Confirm { secondary: false });
    handle_dismiss(&state);

    assert!(find_profile(&fulgur, &mut visual_cx, id).is_none());
    assert_eq!(stored_key(id), None);
}

/// Open a window and show the profile sheet in it.
///
/// ### Arguments
/// - `existing`: The profile to edit, or `None` to open the sheet in Add mode.
/// - `cx`: The test application context.
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The Fulgur entity and its visual test context.
fn open_profile_sheet(
    existing: Option<ServerProfile>,
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, VisualTestContext) {
    let profile_id = existing.as_ref().map(|profile| profile.id.clone());
    let (fulgur, mut visual_cx) = open_window_with_profile(existing, cx);
    visual_cx.update(|window, cx| {
        fulgur.update(cx, |fulgur, cx| {
            fulgur.open_edit_profile_sheet(profile_id.as_deref(), window, cx);
        });
    });
    visual_cx.run_until_parked();
    (fulgur, visual_cx)
}

/// Edit a profile whose key is `ORIGINAL_KEY` through the real sheet, then save it.
///
/// ### Arguments
/// - `profile_id`: The id of the profile, owning its keychain entry.
/// - `edit`: The clicks and typing to perform before Save is clicked.
/// - `cx`: The test application context.
///
/// ### Returns
/// - `Some(String)`: The key stored once the sheet is saved.
/// - `None`: No key is stored once the sheet is saved.
fn key_saved_through_sheet(
    profile_id: &str,
    edit: impl FnOnce(&mut Window, &mut App),
    cx: &mut TestAppContext,
) -> Option<String> {
    save_device_api_key_to_keychain(profile_id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let (_fulgur, mut visual_cx) =
        open_profile_sheet(Some(inactive_profile(profile_id, "Server")), cx);
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        edit(window, cx);
        window.click("save-edit-profile", cx);
    });
    visual_cx.run_until_parked();
    assert!(
        !visual_cx.update(WindowExt::has_active_sheet),
        "saving must close the sheet"
    );
    let stored = stored_key(profile_id);
    save_device_api_key_to_keychain(profile_id, None).expect("clean keychain");
    stored
}

#[gpui_kit::test]
fn key_typed_after_a_plain_click_is_saved_alone(cx: &mut TestAppContext) {
    let stored = key_saved_through_sheet(
        "sheet-key-typed",
        |window, cx| {
            window.click("edit-profile-device-key", cx);
            window.input(TYPED_KEY, cx);
        },
        cx,
    );
    assert_eq!(stored.as_deref(), Some(TYPED_KEY));
}

#[gpui_kit::test]
fn empty_device_key_field_keeps_the_saved_key(cx: &mut TestAppContext) {
    let stored = key_saved_through_sheet("sheet-key-kept", |_window, _cx| {}, cx);
    assert_eq!(stored.as_deref(), Some(ORIGINAL_KEY));
}

#[gpui_kit::test]
fn remove_switch_deletes_the_saved_key(cx: &mut TestAppContext) {
    let stored = key_saved_through_sheet(
        "sheet-key-removed",
        |window, cx| window.click("edit-profile-remove-key", cx),
        cx,
    );
    assert_eq!(stored, None);
}

#[gpui_kit::test]
fn emptying_the_field_after_a_failed_save_saves_the_original_key(cx: &mut TestAppContext) {
    let id = "handlers-save-emptied";
    let (fulgur, mut visual_cx) =
        open_window_with_profile(Some(inactive_profile(id, "Server")), cx);
    save_device_api_key_to_keychain(id, Some(ORIGINAL_KEY)).expect("seed keychain");
    let state = open_form(&mut visual_cx, id, false, "Server", "");
    write_key_as_failed_save(&mut visual_cx, &state);
    assert_eq!(stored_key(id).as_deref(), Some(TYPED_KEY));

    visual_cx.update(|window, cx| {
        state
            .device_key_input
            .update(cx, |input, cx| input.set_value("", window, cx));
        handle_save(&fulgur, &state, window, cx);
    });

    assert_eq!(stored_key(id).as_deref(), Some(ORIGINAL_KEY));
    save_device_api_key_to_keychain(id, None).expect("clean keychain");
}

/// Open the profile sheet and check that its device key starts masked and can be revealed.
///
/// ### Arguments
/// - `existing`: The profile to edit, or `None` to open the sheet in Add mode.
/// - `cx`: The test application context.
fn assert_device_key_is_masked_until_revealed(
    existing: Option<ServerProfile>,
    cx: &mut TestAppContext,
) {
    let (_fulgur, mut visual_cx) = open_profile_sheet(existing, cx);

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toggle-mask").label(),
            Some("Show password"),
            "the device key must start masked"
        );
        window.click("toggle-mask", cx);
    });
    visual_cx.run_until_parked();

    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("toggle-mask").label(),
            Some("Hide password"),
            "the toggle must reveal the device key"
        );
    });
}

#[gpui_kit::test]
fn device_key_is_masked_until_revealed_when_adding_a_profile(cx: &mut TestAppContext) {
    assert_device_key_is_masked_until_revealed(None, cx);
}

#[gpui_kit::test]
fn device_key_is_masked_until_revealed_when_editing_a_profile(cx: &mut TestAppContext) {
    let profile = inactive_profile("masked-device-key", "Masked");
    assert_device_key_is_masked_until_revealed(Some(profile), cx);
}
