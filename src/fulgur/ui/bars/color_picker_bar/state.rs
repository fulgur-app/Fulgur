use crate::fulgur::Fulgur;

use gpui_kit::component::{
    color_picker::{ColorPickerEvent, ColorPickerState},
    input::{EditorState, InputEvent, InputState},
};
use gpui_kit::{
    App, AppContext, Context, Entity, EntityInputHandler, EventEmitter, Hsla, SharedString,
    Subscription, WeakEntity, Window,
};

use super::color::{format_hsla, format_oklch, parse_hex, parse_hsla, parse_oklch};

/// The three color text-input formats handled by the color picker bar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ColorInput {
    Hex,
    Oklch,
    Hsla,
}

impl ColorInput {
    /// All formats, in display order.
    const ALL: [ColorInput; 3] = [ColorInput::Hex, ColorInput::Oklch, ColorInput::Hsla];

    /// Borrow the input state entity backing this format.
    ///
    /// ### Arguments
    /// - `bar`: The color picker bar holding the inputs
    ///
    /// ### Returns
    /// - `&Entity<InputState>`: The input entity for this format
    fn input(self, bar: &ColorPickerBar) -> &Entity<InputState> {
        match self {
            ColorInput::Hex => &bar.hex_input,
            ColorInput::Oklch => &bar.oklch_input,
            ColorInput::Hsla => &bar.hsla_input,
        }
    }

    /// Format a color into the textual representation for this format.
    ///
    /// ### Arguments
    /// - `color`: The color to format
    ///
    /// ### Returns
    /// - `String`: The formatted color string
    fn format(self, color: Hsla) -> String {
        match self {
            ColorInput::Hex => gpui_kit::component::Colorize::to_hex(&color),
            ColorInput::Oklch => format_oklch(color),
            ColorInput::Hsla => format_hsla(color),
        }
    }

    /// Parse a textual color in this format into a color.
    ///
    /// ### Arguments
    /// - `value`: The string to parse
    ///
    /// ### Returns
    /// - `Some(Hsla)`: The parsed color
    /// - `None`: If the string is not valid for this format
    fn parse(self, value: &str) -> Option<Hsla> {
        match self {
            ColorInput::Hex => parse_hex(value),
            ColorInput::Oklch => parse_oklch(value),
            ColorInput::Hsla => parse_hsla(value),
        }
    }
}

/// The color picker bar, rendered as its own entity
pub(crate) struct ColorPickerBar {
    pub(super) fulgur: WeakEntity<Fulgur>,
    pub(super) show_color_picker: bool,
    pub(super) color_picker_state: Entity<ColorPickerState>,
    pub(super) hex_input: Entity<InputState>,
    pub(super) oklch_input: Entity<InputState>,
    pub(super) hsla_input: Entity<InputState>,
    /// The committed color at full precision, which the rounded input texts cannot hold.
    pub(super) color: Hsla,
    _color_picker_subscription: Subscription,
    _hex_input_subscription: Subscription,
    _oklch_input_subscription: Subscription,
    _hsla_input_subscription: Subscription,
}

/// Typed events emitted by the color picker bar toward the owning `Fulgur` window
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorPickerBarEvent {
    Closed,
    ToggleHighlightColors,
}

impl EventEmitter<ColorPickerBarEvent> for ColorPickerBar {}

impl ColorPickerBar {
    /// Create a new color picker bar view owning the picker and its three text inputs
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads the active editor from
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    ///
    /// ### Returns
    /// - `ColorPickerBar`: The new color picker bar view initialized to white
    pub(crate) fn new(
        fulgur: WeakEntity<Fulgur>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let color_picker_state =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(gpui_kit::white()));
        let initial = gpui_kit::white();
        let hex_input =
            cx.new(|cx| InputState::new(window, cx).default_value(ColorInput::Hex.format(initial)));
        let oklch_input = cx
            .new(|cx| InputState::new(window, cx).default_value(ColorInput::Oklch.format(initial)));
        let hsla_input = cx
            .new(|cx| InputState::new(window, cx).default_value(ColorInput::Hsla.format(initial)));
        let color_picker_subscription = cx.subscribe_in(
            &color_picker_state,
            window,
            |this: &mut Self, _, event: &ColorPickerEvent, window, cx| {
                if let ColorPickerEvent::Change(Some(color)) = event {
                    this.color = *color;
                    for target in ColorInput::ALL {
                        let formatted = target.format(*color);
                        target.input(this).update(cx, |state, cx| {
                            state.set_value(formatted, window, cx);
                        });
                    }
                }
                cx.notify();
            },
        );
        // On Change: update the color picker preview only.
        // On PressEnter / Blur: commit the color and sync the other inputs + the color picker.
        let hex_input_subscription = cx.subscribe_in(
            &hex_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                this.handle_input_event(ColorInput::Hex, event, window, cx);
            },
        );
        let oklch_input_subscription = cx.subscribe_in(
            &oklch_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                this.handle_input_event(ColorInput::Oklch, event, window, cx);
            },
        );
        let hsla_input_subscription = cx.subscribe_in(
            &hsla_input,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                this.handle_input_event(ColorInput::Hsla, event, window, cx);
            },
        );
        Self {
            fulgur,
            show_color_picker: false,
            color_picker_state,
            hex_input,
            oklch_input,
            hsla_input,
            color: initial,
            _color_picker_subscription: color_picker_subscription,
            _hex_input_subscription: hex_input_subscription,
            _oklch_input_subscription: oklch_input_subscription,
            _hsla_input_subscription: hsla_input_subscription,
        }
    }

    /// Whether the color picker bar is currently shown
    ///
    /// ### Returns
    /// - `bool`: True if the bar is visible
    pub(crate) fn is_visible(&self) -> bool {
        self.show_color_picker
    }

    /// Toggle the color picker bar visibility
    ///
    /// ### Arguments
    /// - `cx`: The color picker bar context
    pub(crate) fn toggle(&mut self, cx: &mut Context<Self>) {
        self.show_color_picker = !self.show_color_picker;
        cx.notify();
    }

    /// Hide the color picker bar and tell the owning window to unmount it
    ///
    /// ### Arguments
    /// - `cx`: The color picker bar context
    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        self.show_color_picker = false;
        cx.emit(ColorPickerBarEvent::Closed);
        cx.notify();
    }

    /// Get the active editor's content entity from the owning window, if it accepts user edits
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<EditorState>)`: The active editor tab's editable content
    /// - `None`: If the window is gone, the active tab is not an editor, or its buffer is locked
    fn active_editable_content(&self, cx: &App) -> Option<Entity<EditorState>> {
        self.fulgur.upgrade()?.read(cx).active_editable_content(cx)
    }

    /// Insert a value at the cursor position in the active editor tab, replacing the current selection if any.
    ///
    /// Read-only buffers (log view) are left untouched: the programmatic
    /// insert would bypass the guard the user relies on.
    ///
    /// ### Arguments
    /// - `value`: The string to insert
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    pub(super) fn insert_color_value(
        &mut self,
        value: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(content) = self.active_editable_content(cx) {
            content.update(cx, |input_state, cx| {
                let selection = input_state.selected_text_range(true, window, cx);
                if selection.is_some() {
                    input_state.replace(value, window, cx);
                } else {
                    input_state.insert(value, window, cx);
                }
                cx.notify();
            });
        }
    }

    /// Resolve the color an input stands for.
    ///
    /// ### Arguments
    /// - `source`: The input format to read
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Hsla)`: The committed color if the text is unchanged, the parsed color otherwise
    /// - `None`: If the text is not valid for this format
    fn input_color(&self, source: ColorInput, cx: &App) -> Option<Hsla> {
        let value = source.input(self).read(cx).value();
        if value == source.format(self.color) {
            return Some(self.color);
        }
        source.parse(&value)
    }

    /// Handle a change event from one of the color text inputs.
    ///
    /// ### Arguments
    /// - `source`: The input format that emitted the event
    /// - `event`: The input event to handle
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    fn handle_input_event(
        &mut self,
        source: ColorInput,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(color) = self.input_color(source, cx) else {
            return;
        };
        let sync_siblings = match event {
            InputEvent::Focus => return,
            InputEvent::Change => false,
            InputEvent::PressEnter { .. } => true,
            InputEvent::Blur => color != self.color,
        };
        self.apply_input_color(source, color, sync_siblings, window, cx);
    }

    /// Apply a color parsed from one of the text inputs.
    ///
    /// ### Arguments
    /// - `source`: The input format the color originated from
    /// - `color`: The parsed color to apply
    /// - `sync_siblings`: Whether to commit the color and rewrite the other two inputs
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    fn apply_input_color(
        &mut self,
        source: ColorInput,
        color: Hsla,
        sync_siblings: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color_picker_state.update(cx, |state, cx| {
            state.set_value(color, window, cx);
        });
        if !sync_siblings {
            return;
        }
        self.color = color;
        for target in ColorInput::ALL {
            if target == source {
                continue;
            }
            let formatted = target.format(color);
            target.input(self).update(cx, |state, cx| {
                state.set_value(formatted, window, cx);
            });
        }
    }
}

impl Fulgur {
    /// Dispatch a color picker bar event to the matching window-level handler
    ///
    /// ### Arguments
    /// - `event`: The color picker bar event to handle
    /// - `_window`: The window context
    /// - `cx`: The application context
    pub(crate) fn on_color_picker_bar_event(
        &mut self,
        event: ColorPickerBarEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ColorPickerBarEvent::Closed => cx.notify(),
            ColorPickerBarEvent::ToggleHighlightColors => {
                self.settings.editor_settings.highlight_colors =
                    !self.settings.editor_settings.highlight_colors;
                let _ = self.update_and_propagate_settings(cx);
            }
        }
    }

    /// Toggle the color picker bar visibility.
    ///
    /// ### Arguments
    /// - `_window`: The window context
    /// - `cx`: The application context
    pub fn toggle_color_picker(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.color_picker_bar.update(cx, ColorPickerBar::toggle);
        cx.notify();
    }
}
