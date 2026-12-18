use super::form_state::ProfileFormState;
use crate::fulgur::i18n::ts;
use gpui_kit::component::{ActiveTheme, h_flex, input::Input, switch::Switch, v_flex};
use gpui_kit::{
    App, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::FluentBuilder,
};
use std::sync::Arc;

/// Render the body of the edit profile sheet.
///
/// ### Arguments
/// - `state`: The shared form state.
/// - `cx`: The application context (used to read theme tokens).
///
/// ### Returns
/// - `impl IntoElement`: The form body, ready to be attached to the sheet.
pub(super) fn render_form_body(state: &Arc<ProfileFormState>, cx: &App) -> impl IntoElement {
    let active_for_switch = Arc::clone(&state.is_active);
    let dedup_for_switch = Arc::clone(&state.is_deduplication);
    let activate_checked = *state.is_active.lock();
    let dedup_checked = *state.is_deduplication.lock();
    let remove_key_for_switch = Arc::clone(&state.remove_device_key);
    let remove_key_checked = *state.remove_device_key.lock();

    v_flex()
        .gap_4()
        .child(field_label(ts!("sheet.edit_profile.field.name"), cx))
        .child(Input::new(&state.name_input))
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(field_label(ts!("sheet.edit_profile.field.activate"), cx))
                .child(
                    Switch::new("edit-profile-activate")
                        .checked(activate_checked)
                        .on_click(move |val: &bool, _window, _cx| {
                            *active_for_switch.lock() = *val;
                        }),
                ),
        )
        .child(field_label(ts!("sheet.edit_profile.field.server_url"), cx))
        .child(Input::new(&state.server_url_input))
        .child(field_label(ts!("sheet.edit_profile.field.email"), cx))
        .child(Input::new(&state.email_input))
        .child(field_label(ts!("sheet.edit_profile.field.device_key"), cx))
        .child(
            Input::new(&state.device_key_input)
                .id("edit-profile-device-key")
                .mask_toggle(),
        )
        .when(!state.is_new, |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(ts!("sheet.edit_profile.device_key_hint")),
            )
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .items_center()
                    .gap_3()
                    .child(field_label(ts!("sheet.edit_profile.field.remove_key"), cx))
                    .child(
                        Switch::new("edit-profile-remove-key")
                            .checked(remove_key_checked)
                            .on_click(move |val: &bool, _window, _cx| {
                                *remove_key_for_switch.lock() = *val;
                            }),
                    ),
            )
        })
        .when_some(state.own_key_fingerprint.clone(), |el, fingerprint| {
            el.child(field_label(ts!("sheet.edit_profile.field.fingerprint"), cx))
                .child(div().text_sm().font_family("monospace").child(fingerprint))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(ts!("sheet.edit_profile.fingerprint_hint")),
                )
        })
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .items_center()
                .gap_3()
                .child(field_label(
                    ts!("sheet.edit_profile.field.deduplication"),
                    cx,
                ))
                .child(
                    Switch::new("edit-profile-dedup")
                        .checked(dedup_checked)
                        .on_click(move |val: &bool, _window, _cx| {
                            *dedup_for_switch.lock() = *val;
                        }),
                ),
        )
}

/// Render a form field label with a consistent style.
///
/// ### Arguments
/// - `label`: The label text.
/// - `cx`: The application context (used to read theme tokens).
///
/// ### Returns
/// - `impl IntoElement`: The styled label element.
fn field_label(label: SharedString, cx: &App) -> impl IntoElement {
    div()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().foreground)
        .child(label)
}
