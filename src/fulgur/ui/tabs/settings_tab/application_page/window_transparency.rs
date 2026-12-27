use crate::fulgur::{Fulgur, i18n::ts, settings::MAX_WINDOW_TRANSPARENCY};
use gpui_kit::component::{
    ActiveTheme, h_flex,
    setting::{SettingField, SettingItem},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::{
    App, AppContext, Entity, IntoElement, ParentElement, Styled, Subscription, Window, div,
};

/// Percentage points between two positions of the slider
const TRANSPARENCY_STEP: f32 = 5.0;

/// Slider of the transparency row, kept across renders of the settings page
struct TransparencySlider {
    slider: Entity<SliderState>,
    _subscription: Subscription,
}

/// Build the setting row choosing how much of the desktop frosted windows let through.
///
/// ### Arguments
/// - `entity`: The Fulgur entity holding the settings
/// - `window_blur`: Whether windows are frosted, without which the row is disabled
///
/// ### Returns
/// - `SettingItem`: The row showing the slider and its current percentage
pub(super) fn window_transparency_item(entity: &Entity<Fulgur>, window_blur: bool) -> SettingItem {
    let entity = entity.clone();
    SettingItem::new(
        ts!("settings.app.general.window_transparency.title"),
        SettingField::render(move |options, window, cx: &mut App| {
            render_transparency_slider(&entity, options.is_disabled(), window, cx)
        }),
    )
    .description(ts!("settings.app.general.window_transparency.description"))
    .disabled(!window_blur)
}

/// Render the transparency slider followed by the percentage it stands on.
///
/// ### Arguments
/// - `entity`: The Fulgur entity, read for the current transparency and updated on change
/// - `disabled`: Whether the slider ignores input
/// - `window`: The window showing the settings
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The slider and its percentage
fn render_transparency_slider(
    entity: &Entity<Fulgur>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let transparency = entity
        .read(cx)
        .settings
        .app_settings
        .clamped_window_transparency();
    let current = f32::from(transparency);
    let state = window.use_keyed_state("window-transparency", cx, |_, cx| {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(f32::from(MAX_WINDOW_TRANSPARENCY))
                .step(TRANSPARENCY_STEP)
                .default_value(current)
        });
        let entity = entity.clone();
        let subscription =
            cx.subscribe(&slider, move |_, _, event: &SliderEvent, cx| match event {
                SliderEvent::Change(value) => preview_transparency(&entity, value.end(), cx),
                SliderEvent::Release(_) => save_transparency(&entity, cx),
            });
        TransparencySlider {
            slider,
            _subscription: subscription,
        }
    });
    let slider = state.read(cx).slider.clone();
    // The setting may have been changed from the settings tab of another window.
    if (slider.read(cx).value().end() - current).abs() > f32::EPSILON {
        slider.update(cx, |slider, cx| slider.set_value(current, window, cx));
    }
    h_flex()
        .gap_2()
        .child(
            div().w_32().child(
                Slider::new(&slider)
                    .disabled(disabled)
                    .accessibility_label(ts!("settings.app.general.window_transparency.title")),
            ),
        )
        .child(
            div()
                .w_10()
                .text_sm()
                .text_right()
                .text_color(cx.theme().muted_foreground)
                .child(ts!(
                    "settings.app.general.window_transparency.value",
                    percent = transparency
                )),
        )
}

/// Show a new transparency in every window without writing the settings file.
///
/// ### Arguments
/// - `entity`: The Fulgur entity to update
/// - `value`: The slider position, a percentage
/// - `cx`: The application context
fn preview_transparency(entity: &Entity<Fulgur>, value: f32, cx: &mut App) {
    let transparency = slider_value_to_percentage(value);
    entity.update(cx, |this, cx| {
        // A drag reports every pointer move, most of which stay on the same step.
        if this.settings.app_settings.window_transparency != transparency {
            this.settings.app_settings.window_transparency = transparency;
            this.publish_settings(cx);
        }
    });
}

/// Write the transparency reached at the end of a slider gesture to the settings file.
///
/// ### Arguments
/// - `entity`: The Fulgur entity whose settings are saved
/// - `cx`: The application context
fn save_transparency(entity: &Entity<Fulgur>, cx: &mut App) {
    entity.update(cx, |this, cx| {
        if let Err(e) = this.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    });
}

/// Convert a slider position to a whole percentage.
///
/// ### Arguments
/// - `value`: The slider position, within `0..=MAX_WINDOW_TRANSPARENCY`
///
/// ### Returns
/// - `u8`: The nearest whole percentage
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn slider_value_to_percentage(value: f32) -> u8 {
    value.round() as u8
}
