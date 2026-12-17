use crate::fulgur::{
    Fulgur,
    i18n::ts,
    settings::MAX_PROFILES,
    sync::synchronization::{SynchronizationStatus, set_sync_server_connection_status},
    utils::crypto_helper,
};
use gpui_kit::component::{
    ActiveTheme, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    notification::NotificationType,
    setting::SettingItem,
    switch::Switch,
    v_flex,
};
use gpui_kit::{
    App, Entity, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div,
};

/// Render the inline error banner shown when key initialization failed.
///
/// ### Returns
/// - `SettingItem`: The banner element wrapped as a `SettingItem`.
pub(super) fn render_sync_error_banner() -> SettingItem {
    SettingItem::render(move |_options, _window, cx| {
        let shared = cx.global::<crate::fulgur::shared_state::SharedAppState>();
        if let Some(error_msg) = shared.sync_error.as_ref() {
            v_flex()
                .w_full()
                .p_3()
                .mb_2()
                .bg(cx.theme().muted)
                .border_1()
                .border_color(cx.theme().border)
                .rounded(gpui_kit::px(4.0))
                .child(
                    div()
                        .text_color(cx.theme().foreground)
                        .text_size(gpui_kit::px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(error_msg.clone()),
                )
                .into_any_element()
        } else {
            div().into_any_element()
        }
    })
}

/// Render the master "Activate sharing" switch.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
///
/// ### Returns
/// - `SettingItem`: The master switch row.
pub(super) fn render_master_switch(entity: &Entity<Fulgur>) -> SettingItem {
    let entity = entity.clone();
    SettingItem::render(move |_options, _window, cx| {
        let is_activated = entity
            .read(cx)
            .settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated;
        h_flex()
            .w_full()
            .justify_between()
            .items_start()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .max_w_3_5()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .child(ts!("settings.app.sync.master_switch.title")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(ts!("settings.app.sync.master_switch.description")),
                    ),
            )
            .child(
                Switch::new("activate-sync-master-switch")
                    .checked(is_activated)
                    .on_click({
                        let entity = entity.clone();
                        move |val: &bool, window: &mut Window, cx: &mut App| {
                            handle_master_toggle(&entity, *val, window, cx);
                        }
                    }),
            )
            .into_any_element()
    })
}

/// Apply a master switch toggle and propagate the side effects.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
/// - `value`: The new master switch value.
/// - `window`: The window showing the key failure notification.
/// - `cx`: The application context.
fn handle_master_toggle(entity: &Entity<Fulgur>, value: bool, window: &mut Window, cx: &mut App) {
    let (active_profile_ids, key_failures) = entity.update(cx, |this, cx| {
        this.settings
            .app_settings
            .synchronization_settings
            .is_synchronization_activated = value;
        let key_failures = if value {
            crypto_helper::ensure_active_profile_keypairs(&mut this.settings)
        } else {
            Vec::new()
        };
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
        let ids: Vec<String> = this
            .settings
            .app_settings
            .synchronization_settings
            .profiles
            .iter()
            .filter(|p| p.is_active)
            .map(|p| p.id.clone())
            .collect();
        for profile_id in &ids {
            if !value {
                this.stop_sse_connection_for(profile_id, cx);
            } else if key_failures
                .iter()
                .any(|failure| &failure.profile_id == profile_id)
            {
                set_sync_server_connection_status(
                    &Fulgur::shared_state(cx)
                        .sync_state_for(profile_id)
                        .connection_status,
                    SynchronizationStatus::Disconnected,
                );
            } else {
                this.restart_sse_connection_for(profile_id, cx);
            }
        }
        (ids, key_failures)
    });
    if !key_failures.is_empty() {
        window.push_notification(
            (
                NotificationType::Error,
                SharedString::from(crypto_helper::describe_key_failures(&key_failures)),
            ),
            cx,
        );
    }
    log::debug!(
        "Master switch toggled to {value}; refreshed SSE for {} active profile(s), {} skipped for key failures",
        active_profile_ids.len(),
        key_failures.len()
    );
}

/// Render the right-aligned "Add server" button.
///
/// ### Arguments
/// - `entity`: The Fulgur entity.
///
/// ### Returns
/// - `SettingItem`: The button row.
pub(super) fn render_add_server_button(entity: &Entity<Fulgur>) -> SettingItem {
    let entity = entity.clone();
    SettingItem::render(move |_options, _window, _cx| {
        let entity = entity.clone();
        h_flex()
            .w_full()
            .justify_end()
            .mt_2()
            .child(
                Button::new("add-server-profile")
                    .child(ts!("settings.app.sync.add_instance"))
                    .small()
                    .primary()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        let already_at_cap = entity
                            .read(cx)
                            .settings
                            .app_settings
                            .synchronization_settings
                            .profiles
                            .len()
                            >= MAX_PROFILES;
                        if already_at_cap {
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
                        entity.update(cx, |this, cx| {
                            this.open_edit_profile_sheet(None, window, cx);
                        });
                    }),
            )
            .into_any_element()
    })
}
