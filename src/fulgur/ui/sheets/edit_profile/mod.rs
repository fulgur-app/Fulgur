mod form_state;
mod handlers;
mod render;
mod validation;

use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    settings::{MAX_PROFILES, new_profile_id},
    utils::crypto_helper::public_key_fingerprint,
};
use form_state::{KeyRollback, ProfileFormState};
use gpui_kit::component::{
    Sizable, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    input::InputState,
    notification::NotificationType,
};
use gpui_kit::{AppContext, Context, ParentElement, SharedString, Styled, Window, div, px};
use handlers::{
    confirm_delete_profile, handle_cancel, handle_dismiss, handle_save, handle_test_connection,
};
use parking_lot::Mutex;
use render::render_form_body;
use std::sync::Arc;

impl Fulgur {
    /// Open the Add/Edit Profile sheet.
    ///
    /// ### Arguments
    /// - `profile_id`: The profile to edit, or `None` to add a new one.
    /// - `window`: The window to attach the sheet to.
    /// - `cx`: The Fulgur context.
    pub fn open_edit_profile_sheet(
        &mut self,
        profile_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if profile_id.is_none()
            && self
                .settings
                .app_settings
                .synchronization_settings
                .profiles
                .len()
                >= MAX_PROFILES
        {
            window.push_notification(
                (
                    NotificationType::Error,
                    SharedString::from(format!(
                        "Maximum of {MAX_PROFILES} Fulgurant instances reached."
                    )),
                ),
                cx,
            );
            return;
        }

        let (
            profile_id,
            is_new,
            initial_name,
            initial_active,
            initial_url,
            initial_email,
            initial_dedup,
            own_key_fingerprint,
        ) = match profile_id.and_then(|id| {
            self.settings
                .app_settings
                .synchronization_settings
                .find_profile(id)
                .cloned()
        }) {
            Some(profile) => (
                profile.id,
                false,
                profile.name,
                profile.is_active,
                profile.server_url.unwrap_or_default(),
                profile.email.unwrap_or_default(),
                profile.is_deduplication,
                profile.public_key.as_deref().map(public_key_fingerprint),
            ),
            None => (
                new_profile_id(),
                true,
                String::new(),
                true,
                String::new(),
                String::new(),
                true,
                None,
            ),
        };

        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(ts!("sheet.edit_profile.placeholder.name"))
                .default_value(initial_name)
        });
        let server_url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(ts!("sheet.edit_profile.placeholder.server_url"))
                .default_value(initial_url)
        });
        let email_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(ts!("sheet.edit_profile.placeholder.email"))
                .default_value(initial_email)
        });
        let device_key_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(if is_new {
                    ts!("sheet.edit_profile.placeholder.device_key")
                } else {
                    ts!("sheet.edit_profile.placeholder.keep_key")
                })
        });

        let state = Arc::new(ProfileFormState {
            profile_id,
            is_new,
            name_input,
            server_url_input,
            email_input,
            device_key_input,
            is_active: Arc::new(Mutex::new(initial_active)),
            is_deduplication: Arc::new(Mutex::new(initial_dedup)),
            remove_device_key: Arc::new(Mutex::new(false)),
            device_key_rollback: Arc::new(Mutex::new(KeyRollback::NoWrite)),
            own_key_fingerprint,
        });

        let entity = cx.entity();
        let title = if is_new {
            ts!("sheet.edit_profile.add_title")
        } else {
            ts!("sheet.edit_profile.edit_title")
        };

        window.open_sheet(cx, move |sheet, _window, cx| {
            let state_for_body = Arc::clone(&state);
            let state_for_save = Arc::clone(&state);
            let state_for_begin = Arc::clone(&state);
            let state_for_delete = Arc::clone(&state);
            let state_for_cancel = Arc::clone(&state);
            let state_for_close = Arc::clone(&state);
            let entity_save = entity.clone();
            let entity_begin = entity.clone();
            let entity_delete = entity.clone();
            let entity_cancel = entity.clone();
            sheet
                .title(title.clone())
                .size(px(440.))
                .overlay(true)
                .on_close(move |_, _, _| handle_dismiss(&state_for_close))
                .child(render_form_body(&state_for_body, cx))
                .footer({
                    let mut footer = h_flex().w_full().gap_2().justify_between();
                    if is_new {
                        footer = footer.child(div());
                    } else {
                        let state_for_delete_inner = Arc::clone(&state_for_delete);
                        let entity_delete_inner = entity_delete.clone();
                        footer = footer.child(
                            Button::new("delete-profile")
                                .child(ts!("common.delete"))
                                .small()
                                .danger()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| {
                                    confirm_delete_profile(
                                        &entity_delete_inner,
                                        &state_for_delete_inner,
                                        window,
                                        cx,
                                    );
                                }),
                        );
                    }
                    let state_begin_inner = Arc::clone(&state_for_begin);
                    let entity_begin_inner = entity_begin.clone();
                    let state_save_inner = Arc::clone(&state_for_save);
                    let entity_save_inner = entity_save.clone();
                    let state_cancel_inner = Arc::clone(&state_for_cancel);
                    let entity_cancel_inner = entity_cancel.clone();
                    footer.child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("test-connection-from-sheet")
                                    .child(ts!("sheet.edit_profile.test_connection"))
                                    .small()
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        handle_test_connection(
                                            &entity_begin_inner,
                                            &state_begin_inner,
                                            window,
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("cancel-edit-profile")
                                    .child(ts!("common.cancel"))
                                    .small()
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        handle_cancel(
                                            &entity_cancel_inner,
                                            &state_cancel_inner,
                                            window,
                                            cx,
                                        );
                                    }),
                            )
                            .child(
                                Button::new("save-edit-profile")
                                    .child(ts!("common.save"))
                                    .small()
                                    .primary()
                                    .cursor_pointer()
                                    .on_click(move |_, window, cx| {
                                        handle_save(
                                            &entity_save_inner,
                                            &state_save_inner,
                                            window,
                                            cx,
                                        );
                                    }),
                            ),
                    )
                })
        });
    }
}
