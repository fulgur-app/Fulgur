use super::actions::handle_share_file;
use super::state::{ProfileFetchState, ShareSheetState};
use crate::fulgur::{
    Fulgur,
    settings::{ProfileId, ServerProfile},
    state::DeviceKeyStatus,
    sync::share::{Device, get_icon},
    ui::icons::CustomIcon,
    utils::crypto_helper::{is_post_quantum_key_upgrade, public_key_fingerprint},
};
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    h_flex,
    spinner::Spinner,
    v_flex,
};
use gpui_kit::{
    App, Div, Element, Entity, FontWeight, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

/// Describe a device's key under its name in the share sheet.
///
/// ### Arguments
/// - `device`: The device to describe.
/// - `key_status`: How its key compares with the pinned one, `None` when the
///   server reported no key.
/// - `cx`: The application context.
///
/// ### Returns
/// - `Div`: The key description line.
fn make_key_line(device: &Device, key_status: Option<&DeviceKeyStatus>, cx: &App) -> Div {
    let line = div().text_xs();
    match (key_status, device.public_key.as_deref()) {
        // TODO(pq-transition): drop this arm (and its import) once the classical
        // bridge ends; see `StoredIdentity` in `crypto_helper/crypto.rs`.
        (Some(DeviceKeyStatus::Changed { pinned_key }), Some(reported_key))
            if is_post_quantum_key_upgrade(pinned_key, reported_key) =>
        {
            line.text_color(cx.theme().warning).child(format!(
                "Key upgraded to post-quantum: trusted {}, server now reports {}. Compare with the fingerprint shown on that device before trusting it.",
                public_key_fingerprint(pinned_key),
                public_key_fingerprint(reported_key)
            ))
        }
        (Some(DeviceKeyStatus::Changed { pinned_key }), Some(reported_key)) => line
            .text_color(cx.theme().danger)
            .child(format!(
                "Key changed: trusted {}, server now reports {}. Compare with the fingerprint shown on that device before trusting it.",
                public_key_fingerprint(pinned_key),
                public_key_fingerprint(reported_key)
            )),
        (Some(_), Some(reported_key)) => line
            .text_color(cx.theme().muted_foreground)
            .child(format!(
                "Key fingerprint: {}",
                public_key_fingerprint(reported_key)
            )),
        _ => line
            .text_color(cx.theme().muted_foreground)
            .child("No public key for this device"),
    }
}

/// Create a single device row in the share sheet.
///
/// ### Arguments
/// - `profile_id`: The id of the profile that owns this device.
/// - `device`: The device to display.
/// - `key_status`: How the device key compares with the pinned one, `None`
///   when the server reported no key.
/// - `is_selected`: Whether the device is currently selected.
/// - `selected_keys`: Shared mutable selection state, keyed by `(profile_id, device_id)`.
/// - `idx`: Stable index used to disambiguate the GPUI element id.
/// - `cx`: The application context.
///
/// ### Returns
/// - `impl Element`: The device row element.
fn make_device_item(
    profile_id: &ProfileId,
    device: &Device,
    key_status: Option<&DeviceKeyStatus>,
    is_selected: bool,
    selected_keys: Arc<Mutex<Vec<(ProfileId, String)>>>,
    idx: usize,
    cx: &App,
) -> impl Element {
    let has_public_key = device.public_key.is_some();
    let is_selectable = matches!(
        key_status,
        Some(DeviceKeyStatus::Unpinned | DeviceKeyStatus::Trusted)
    );
    let changed_key = match key_status {
        Some(DeviceKeyStatus::Changed { .. }) => device.public_key.clone(),
        _ => None,
    };
    let key_line = make_key_line(device, key_status, cx);
    let profile_id = profile_id.clone();
    let device_id = device.id.clone();
    h_flex()
        .id(("share-device-sheet", idx))
        .items_center()
        .justify_between()
        .w_full()
        .p_2()
        .my_2()
        .gap_2()
        .rounded_sm()
        .border_color(cx.theme().border)
        .border_1()
        .when(is_selectable, gpui_kit::Styled::cursor_pointer)
        .when(!has_public_key, |this| this.opacity(0.5))
        .when(changed_key.is_some(), |this| {
            this.border_color(cx.theme().danger)
        })
        .when(is_selectable, |this| {
            this.hover(|hover| hover.bg(cx.theme().muted))
        })
        .when(is_selected && is_selectable, |this| {
            this.bg(cx.theme().accent)
                .text_color(cx.theme().accent_foreground)
        })
        .child(
            v_flex()
                .gap_1()
                .flex_1()
                .child(
                    h_flex()
                        .items_center()
                        .justify_start()
                        .gap_2()
                        .child(get_icon(device))
                        .child(div().child(device.name.clone()))
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Expires: {}", device.expires_at)),
                        ),
                )
                .child(key_line),
        )
        .when(is_selected && is_selectable, |this| {
            this.child(Icon::new(CustomIcon::Zap))
        })
        .when_some(changed_key, |this, reported_key| {
            let profile_id = profile_id.clone();
            let device_id = device_id.clone();
            this.child(
                Button::new(("trust-device-key", idx))
                    .child("Trust new key")
                    .small()
                    .warning()
                    .cursor_pointer()
                    .on_click(move |_, window, cx| {
                        Fulgur::trust_device_key(&profile_id, &device_id, &reported_key, cx);
                        window.refresh();
                    }),
            )
        })
        .when(is_selectable, |this| {
            this.on_click(move |_event, _window, _cx| {
                let mut keys = selected_keys.lock();
                let key = (profile_id.clone(), device_id.clone());
                if let Some(pos) = keys.iter().position(|existing| existing == &key) {
                    keys.remove(pos);
                } else {
                    keys.push(key);
                }
            })
        })
}

/// Build a profile section header used to delimit per-profile device rows.
///
/// ### Arguments
/// - `profile`: The profile to label.
/// - `cx`: The application context (used to read theme tokens).
///
/// ### Returns
/// - `Div`: The styled header element.
fn make_profile_header(profile: &ServerProfile, cx: &App) -> Div {
    let url_label = profile
        .server_url
        .clone()
        .unwrap_or_else(|| "(no URL)".to_string());
    v_flex()
        .gap_0p5()
        .pt_2()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(cx.theme().foreground)
                .child(profile.name.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(url_label),
        )
}

/// Render the placeholder shown while a profile's device list is loading.
///
/// ### Arguments
/// - `cx`: The application context.
///
/// ### Returns
/// - `Div`: The loading placeholder element.
fn make_loading_section(cx: &App) -> Div {
    h_flex()
        .gap_2()
        .items_center()
        .my_2()
        .child(Spinner::new().icon(CustomIcon::LoaderCircle).small())
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("Loading devices..."),
        )
}

/// Render the failure message for a profile whose device fetch errored.
///
/// ### Arguments
/// - `message`: The error description from the worker thread.
/// - `cx`: The application context.
///
/// ### Returns
/// - `Div`: The styled error placeholder.
fn make_error_section(message: &str, cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().danger)
        .my_2()
        .child(format!("Could not reach this profile: {message}"))
}

/// Render the empty-state placeholder when a profile returned zero devices.
///
/// ### Arguments
/// - `cx`: The application context.
///
/// ### Returns
/// - `Div`: The empty-state element.
fn make_empty_section(cx: &App) -> Div {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .my_2()
        .child("No devices available.")
}

/// Build the grouped device list reflecting the current per-profile state.
///
/// Each profile (header + its devices, loading placeholder, or error message)
/// is wrapped in its own `v_flex` so the outer container can apply a wider
/// gap between profile groups than between rows inside a group.
///
/// ### Arguments
/// - `state`: Shared sheet state.
/// - `cx`: The application context.
///
/// ### Returns
/// - `Div`: The grouped list element.
pub(super) fn make_device_list(state: &Arc<ShareSheetState>, cx: &App) -> Div {
    let mut container = v_flex().gap_6();
    let mut row_idx: usize = 0;
    let pins = &Fulgur::shared_state(cx).device_key_pins;
    let map = state.per_profile.read();
    let selected_guard = state.selected.lock();
    let selected_keys: HashSet<(&str, &str)> = selected_guard
        .iter()
        .map(|(profile_id, device_id)| (profile_id.as_str(), device_id.as_str()))
        .collect();
    for profile in &state.profiles {
        let mut group = div().child(make_profile_header(profile, cx));
        match map.get(&profile.id) {
            None | Some(ProfileFetchState::Loading) => {
                group = group.child(make_loading_section(cx));
            }
            Some(ProfileFetchState::Failed(message)) => {
                group = group.child(make_error_section(message, cx));
            }
            Some(ProfileFetchState::Loaded(devices)) => {
                if devices.is_empty() {
                    group = group.child(make_empty_section(cx));
                } else {
                    for device in devices.iter() {
                        let is_selected =
                            selected_keys.contains(&(profile.id.as_str(), device.id.as_str()));
                        let key_status = device
                            .public_key
                            .as_deref()
                            .map(|key| pins.status(&profile.id, &device.id, key));
                        group = group.child(make_device_item(
                            &profile.id,
                            device,
                            key_status.as_ref(),
                            is_selected,
                            state.selected.clone(),
                            row_idx,
                            cx,
                        ));
                        row_idx += 1;
                    }
                }
            }
        }
        container = container.child(group);
    }
    container
}

/// Render the share sheet footer with Cancel and Share buttons.
///
/// ### Arguments
/// - `state`: Shared sheet state.
/// - `entity`: The Fulgur entity.
///
/// ### Returns
/// - `Div`: The footer element.
pub(super) fn render_footer(state: Arc<ShareSheetState>, entity: Entity<Fulgur>) -> Div {
    let state_for_cancel = Arc::clone(&state);
    let entity_for_cancel = entity.clone();
    let state_for_share = state;
    let entity_for_share = entity;
    h_flex()
        .justify_end()
        .w_full()
        .gap_2()
        .child(
            Button::new("cancel-share")
                .child("Cancel")
                .small()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    entity_for_cancel.update(cx, |this, _| {
                        this.release_share_sheet_state(&state_for_cancel);
                    });
                    window.close_sheet(cx);
                }),
        )
        .child(
            Button::new("ok-share")
                .child("Share")
                .small()
                .primary()
                .cursor_pointer()
                .on_click(move |_, window, cx| {
                    handle_share_file(&state_for_share, &entity_for_share, window, cx);
                }),
        )
}
