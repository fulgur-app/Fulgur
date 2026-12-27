use crate::fulgur::{
    Fulgur,
    i18n::ts,
    settings::{AppSettings, MAX_WINDOW_TRANSPARENCY},
};
use gpui_kit::component::{
    ActiveTheme, h_flex,
    setting::{SettingField, SettingItem},
    slider::{Slider, SliderEvent, SliderState},
};
use gpui_kit::{
    App, AppContext, Entity, IntoElement, ParentElement, SharedString, Styled, Subscription,
    Window, div,
};

/// Percentage points between two positions of a slider
const TRANSPARENCY_STEP: f32 = 5.0;

/// Part of a frosted window whose transparency the user can choose
#[derive(Clone, Copy)]
pub(super) enum TransparencyTarget {
    /// The title bar, the tab bar, the toolbars and the status bar
    Window,
    /// The tab content, the dialogs and the sheets
    Content,
}

impl TransparencyTarget {
    /// Get the key keeping the slider state across renders
    ///
    /// ### Returns
    /// - `&'static str`: A key unique to the target
    fn key(self) -> &'static str {
        match self {
            Self::Window => "window-transparency",
            Self::Content => "content-transparency",
        }
    }

    /// Get the title of the setting row
    ///
    /// ### Returns
    /// - `SharedString`: The localized title
    fn title(self) -> SharedString {
        match self {
            Self::Window => ts!("settings.app.general.window_transparency.title"),
            Self::Content => ts!("settings.app.general.content_transparency.title"),
        }
    }

    /// Get the description of the setting row
    ///
    /// ### Returns
    /// - `SharedString`: The localized description
    fn description(self) -> SharedString {
        match self {
            Self::Window => ts!("settings.app.general.window_transparency.description"),
            Self::Content => ts!("settings.app.general.content_transparency.description"),
        }
    }

    /// Read the transparency of the target
    ///
    /// ### Arguments
    /// - `settings`: The application settings
    ///
    /// ### Returns
    /// - `u8`: A valid percentage
    fn read(self, settings: &AppSettings) -> u8 {
        match self {
            Self::Window => settings.clamped_window_transparency(),
            Self::Content => settings.clamped_content_transparency(),
        }
    }

    /// Change the transparency of the target
    ///
    /// ### Arguments
    /// - `settings`: The application settings to change
    /// - `transparency`: The new percentage
    fn write(self, settings: &mut AppSettings, transparency: u8) {
        match self {
            Self::Window => settings.window_transparency = transparency,
            Self::Content => settings.content_transparency = transparency,
        }
    }
}

/// Slider of a transparency row, kept across renders of the settings page
struct TransparencySlider {
    slider: Entity<SliderState>,
    _subscription: Subscription,
}

/// Build the setting row choosing how much of the desktop a part of frosted windows lets through.
///
/// ### Arguments
/// - `target`: The part of the window the row is about
/// - `entity`: The Fulgur entity holding the settings
/// - `window_blur`: Whether windows are frosted, without which the row is disabled
///
/// ### Returns
/// - `SettingItem`: The row showing the slider and its current percentage
pub(super) fn transparency_item(
    target: TransparencyTarget,
    entity: &Entity<Fulgur>,
    window_blur: bool,
) -> SettingItem {
    let entity = entity.clone();
    SettingItem::new(
        target.title(),
        SettingField::render(move |options, window, cx: &mut App| {
            render_transparency_slider(target, &entity, options.is_disabled(), window, cx)
        }),
    )
    .description(target.description())
    .disabled(!window_blur)
}

/// Render a transparency slider followed by the percentage it stands on.
///
/// ### Arguments
/// - `target`: The part of the window the slider is about
/// - `entity`: The Fulgur entity, read for the current transparency and updated on change
/// - `disabled`: Whether the slider ignores input
/// - `window`: The window showing the settings
/// - `cx`: The application context
///
/// ### Returns
/// - `impl IntoElement`: The slider and its percentage
fn render_transparency_slider(
    target: TransparencyTarget,
    entity: &Entity<Fulgur>,
    disabled: bool,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let transparency = target.read(&entity.read(cx).settings.app_settings);
    let current = f32::from(transparency);
    let state = window.use_keyed_state(target.key(), cx, |_, cx| {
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
                SliderEvent::Change(value) => {
                    preview_transparency(target, &entity, value.end(), cx);
                }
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
                    .accessibility_label(target.title()),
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
/// - `target`: The part of the window to change
/// - `entity`: The Fulgur entity to update
/// - `value`: The slider position, a percentage
/// - `cx`: The application context
fn preview_transparency(
    target: TransparencyTarget,
    entity: &Entity<Fulgur>,
    value: f32,
    cx: &mut App,
) {
    let transparency = slider_value_to_percentage(value);
    entity.update(cx, |this, cx| {
        // A drag reports every pointer move, most of which stay on the same step.
        if target.read(&this.settings.app_settings) != transparency {
            target.write(&mut this.settings.app_settings, transparency);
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
