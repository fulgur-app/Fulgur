use super::form_state::{
    ProfileFormState, apply_device_key_edit, build_profile_from_form, discard_device_key_rollback,
    optional_text, read_device_key_source, rollback_device_key,
};
use super::validation::{should_warn_for_http_url, validate_form, validate_url};
use crate::fulgur::Fulgur;
use crate::fulgur::i18n::ts;
use crate::fulgur::sync::synchronization::perform_ping_with_progress;
use gpui_kit::component::{
    WindowExt, button::ButtonVariant, dialog::DialogButtonProps, notification::NotificationType,
    v_flex,
};
use gpui_kit::{App, Entity, ParentElement, SharedString, Styled, Window, div, px};
use std::rc::Rc;
use std::sync::Arc;

/// Handle the Test connection button.
///
/// ### Arguments
/// - `entity`: The Fulgur entity (used to look up the existing public key).
/// - `state`: The shared form state.
/// - `window`: The window to attach the progress notification to.
/// - `cx`: The application context.
pub(super) fn handle_test_connection(
    entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
) {
    handle_test_connection_internal(entity, state, window, cx, true);
}

/// Test the connection, asking first when the URL would send credentials over plain HTTP.
///
/// The form's values are tested as typed and never saved: the keychain and the
/// profile's live token cache stay untouched until Save.
///
/// ### Arguments
/// - `entity`: The Fulgur entity (used to look up the existing public key).
/// - `state`: The shared form state.
/// - `window`: The window to attach the progress notification or confirmation to.
/// - `cx`: The application context.
/// - `warn_on_http`: Whether to show an HTTP confirmation before contacting the server.
fn handle_test_connection_internal(
    entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
    warn_on_http: bool,
) {
    let url_raw = state.server_url_input.read(cx).value().trim().to_string();
    let Some(server_url) = optional_text(&url_raw) else {
        window.push_notification(
            (
                NotificationType::Error,
                SharedString::from("Enter a server URL to test the connection."),
            ),
            cx,
        );
        return;
    };
    if let Err(msg) = validate_url(&server_url) {
        window.push_notification((NotificationType::Error, msg), cx);
        return;
    }
    if warn_on_http && should_warn_for_http_url(&server_url) {
        let entity = entity.clone();
        let state = Arc::clone(state);
        confirm_insecure_http(
            server_url,
            ts!("sheet.edit_profile.insecure_http.test_question"),
            move |window, cx| handle_test_connection_internal(&entity, &state, window, cx, false),
            window,
            cx,
        );
        return;
    }
    let existing_public_key = entity
        .read(cx)
        .settings
        .app_settings
        .synchronization_settings
        .find_profile(&state.profile_id)
        .and_then(|p| p.public_key.clone());
    let profile = build_profile_from_form(state, existing_public_key, cx);
    let device_key = read_device_key_source(state, cx);
    let display_name = if profile.name.is_empty() {
        server_url
    } else {
        profile.name.clone()
    };
    perform_ping_with_progress(profile, device_key, display_name, window, cx);
}

/// Handle the Save button.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
/// - `state`: The shared form state.
/// - `window`: The window to attach notifications to.
/// - `cx`: The application context.
pub(super) fn handle_save(
    entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
) {
    handle_save_internal(entity, state, window, cx, true);
}

/// Handle profile persistence for the Save button, with optional HTTP warning.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
/// - `state`: The shared form state.
/// - `window`: The window to attach notifications/modals to.
/// - `cx`: The application context.
/// - `warn_on_http`: Whether to show an HTTP confirmation before saving.
fn handle_save_internal(
    entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
    warn_on_http: bool,
) {
    if let Err(message) = validate_form(state, entity, cx) {
        window.push_notification((NotificationType::Error, message), cx);
        return;
    }
    let server_url_value = state.server_url_input.read(cx).value().trim().to_string();
    if warn_on_http && should_warn_for_http_url(&server_url_value) {
        let entity = entity.clone();
        let state = Arc::clone(state);
        confirm_insecure_http(
            server_url_value,
            ts!("sheet.edit_profile.insecure_http.save_question"),
            move |window, cx| handle_save_internal(&entity, &state, window, cx, false),
            window,
            cx,
        );
        return;
    }
    if let Err(e) = apply_device_key_edit(state, cx) {
        log::error!("Failed to save device API key: {e}");
        window.push_notification(
            (
                NotificationType::Error,
                SharedString::from(format!("Failed to save device key: {e}")),
            ),
            cx,
        );
        return;
    }
    let existing_public_key = entity
        .read(cx)
        .settings
        .app_settings
        .synchronization_settings
        .find_profile(&state.profile_id)
        .and_then(|p| p.public_key.clone());
    let profile = build_profile_from_form(state, existing_public_key, cx);
    let profile_id = profile.id.clone();
    let is_active = profile.is_active;
    let is_new = state.is_new;
    let result = entity.update(cx, |this, cx| {
        if is_new {
            this.add_profile(profile, cx).map(|()| true)
        } else {
            this.update_profile(
                &profile_id,
                |existing| {
                    existing.name.clone_from(&profile.name);
                    existing.is_active = profile.is_active;
                    existing.server_url.clone_from(&profile.server_url);
                    existing.email.clone_from(&profile.email);
                    existing.is_deduplication = profile.is_deduplication;
                },
                cx,
            )
        }
    });
    match result {
        Ok(true) => {
            discard_device_key_rollback(state);
            // Clear the cached JWT so the next call uses the latest key/email.
            cx.global::<crate::fulgur::shared_state::SharedAppState>()
                .sync_state_for(&profile_id)
                .token_state
                .clear_token();
            entity.update(cx, |this, cx| {
                if is_active {
                    this.restart_sse_connection_for_with_progress(&profile_id, window, cx);
                } else {
                    this.stop_sse_connection_for(&profile_id, cx);
                }
            });
            window.close_sheet(cx);
        }
        Ok(false) => {
            log::warn!(
                "Profile '{profile_id}' could not be updated (no longer in settings); closing sheet"
            );
            window.close_sheet(cx);
        }
        Err(e) => {
            log::error!("Failed to save profile: {e}");
            window.push_notification(
                (
                    NotificationType::Error,
                    SharedString::from(format!("Failed to save profile: {e}")),
                ),
                cx,
            );
        }
    }
}

/// Ask for explicit confirmation before sending credentials to an `http://` server URL.
///
/// ### Arguments
/// - `server_url`: The URL shown in the warning.
/// - `question`: The closing question naming the action about to run.
/// - `on_continue`: The action to run when the user confirms.
/// - `window`: The window to attach the alert dialog to.
/// - `cx`: The application context.
fn confirm_insecure_http(
    server_url: String,
    question: SharedString,
    on_continue: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let on_continue = Rc::new(on_continue);
    window.open_alert_dialog(cx, move |modal, _, _| {
        let on_continue = Rc::clone(&on_continue);
        modal
            .title(
                div()
                    .text_size(px(16.))
                    .child(ts!("sheet.edit_profile.insecure_http.title")),
            )
            .keyboard(true)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .cancel_text(ts!("common.cancel"))
                    .cancel_variant(ButtonVariant::Secondary)
                    .ok_text(ts!("common.continue"))
                    .ok_variant(ButtonVariant::Danger),
            )
            .close_button(false)
            .child(
                v_flex()
                    .gap_2()
                    .child(ts!(
                        "sheet.edit_profile.insecure_http.warning",
                        url = server_url
                    ))
                    .child(question.clone()),
            )
            .on_ok(move |_, window, cx| {
                on_continue(window, cx);
                true
            })
            .on_cancel(|_, _, _| true)
    });
}

/// Handle the Cancel button.
///
/// ### Arguments
/// - `_entity`: The Fulgur entity (unused; reserved for future cleanup).
/// - `state`: The shared form state.
/// - `window`: The window the sheet is attached to.
/// - `cx`: The application context.
pub(super) fn handle_cancel(
    _entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
) {
    handle_dismiss(state);
    window.close_sheet(cx);
}

/// Undo the keychain write of a failed Save when the sheet is dismissed without saving.
///
/// ### Arguments
/// - `state`: The shared form state.
pub(super) fn handle_dismiss(state: &ProfileFormState) {
    if let Err(e) = rollback_device_key(state) {
        log::warn!(
            "Failed to roll back device key for profile '{}': {e}",
            state.profile_id
        );
    }
}

/// Open a confirmation dialog before deleting a profile.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
/// - `state`: The shared form state (read for profile id and name).
/// - `window`: The window to attach the dialog to.
/// - `cx`: The application context.
pub(super) fn confirm_delete_profile(
    entity: &Entity<Fulgur>,
    state: &Arc<ProfileFormState>,
    window: &mut Window,
    cx: &mut App,
) {
    let profile_name = state.name_input.read(cx).value().trim().to_string();
    let question = if profile_name.is_empty() {
        ts!("sheet.edit_profile.delete.unnamed")
    } else {
        ts!("sheet.edit_profile.delete.named", name = profile_name)
    };
    let entity_for_confirm = entity.clone();
    let state_for_confirm = Arc::clone(state);
    window.open_alert_dialog(cx, move |modal, _, _| {
        let entity_ok = entity_for_confirm.clone();
        let state_ok = Arc::clone(&state_for_confirm);
        modal
            .title(
                div()
                    .text_size(px(16.))
                    .child(ts!("sheet.edit_profile.delete.title")),
            )
            .keyboard(true)
            .button_props(
                DialogButtonProps::default()
                    .show_cancel(true)
                    .cancel_text(ts!("common.cancel"))
                    .cancel_variant(ButtonVariant::Secondary)
                    .ok_text(ts!("common.delete"))
                    .ok_variant(ButtonVariant::Danger),
            )
            .close_button(false)
            .child(
                v_flex()
                    .gap_2()
                    .child(question.clone())
                    .child(ts!("sheet.edit_profile.delete.warning")),
            )
            .on_ok(move |_, window, cx| {
                let profile_id = state_ok.profile_id.clone();
                let outcome = entity_ok.update(cx, |this, cx| this.delete_profile(&profile_id, cx));
                match outcome {
                    Ok(_) => {
                        discard_device_key_rollback(&state_ok);
                        window.close_sheet(cx);
                    }
                    Err(e) => {
                        log::error!("Failed to delete profile '{profile_id}': {e}");
                        window.push_notification(
                            (
                                NotificationType::Error,
                                SharedString::from(format!("Failed to delete server: {e}")),
                            ),
                            cx,
                        );
                    }
                }
                true
            })
            .on_cancel(|_, _, _| true)
    });
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;
