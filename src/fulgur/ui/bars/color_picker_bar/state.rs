use gpui_kit::component::{
    color_picker::{ColorPickerEvent, ColorPickerState},
    input::{EditorState, InputEvent, InputState},
};
use gpui_kit::{
    App, AppContext, Context, Entity, EntityInputHandler, EventEmitter, Focusable, Hsla,
    SharedString, Subscription, WeakEntity, Window,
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

/// The color picker bar of one editor tab, rendered as its own entity
pub(crate) struct ColorPickerBar {
    pub(super) editor: WeakEntity<EditorState>,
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

/// The plain-data state of a color picker bar, carried when its tab moves to another window
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPickerBarSnapshot {
    pub visible: bool,
    pub color: Hsla,
}

impl ColorPickerBar {
    /// Create a new color picker bar view owning the picker and its three text inputs
    ///
    /// ### Arguments
    /// - `editor`: Weak handle to the content of the tab owning the bar
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    ///
    /// ### Returns
    /// - `ColorPickerBar`: The new color picker bar view initialized to white
    pub(crate) fn new(
        editor: WeakEntity<EditorState>,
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
                    this.commit_color(*color, None, window, cx);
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
            editor,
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
        if self.show_color_picker {
            self.close(cx);
        } else {
            self.show_color_picker = true;
            cx.notify();
        }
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

    /// Whether one of the bar's text inputs has the keyboard focus
    ///
    /// ### Arguments
    /// - `window`: The window showing the bar
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the user is typing a color
    pub(super) fn has_input_focus(&self, window: &Window, cx: &App) -> bool {
        ColorInput::ALL
            .iter()
            .any(|target| target.input(self).focus_handle(cx).is_focused(window))
    }

    /// Capture the state worth keeping when the tab moves to another window
    ///
    /// ### Returns
    /// - `ColorPickerBarSnapshot`: The visibility and the committed color
    pub(crate) fn snapshot(&self) -> ColorPickerBarSnapshot {
        ColorPickerBarSnapshot {
            visible: self.show_color_picker,
            color: self.color,
        }
    }

    /// Restore a captured state without moving the focus
    ///
    /// ### Arguments
    /// - `snapshot`: The state captured in the source window
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    pub(crate) fn restore(
        &mut self,
        snapshot: ColorPickerBarSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_color_picker = snapshot.visible;
        self.color_picker_state.update(cx, |state, cx| {
            state.set_value(snapshot.color, window, cx);
        });
        self.commit_color(snapshot.color, None, window, cx);
        cx.notify();
    }

    /// Commit a color and show it in the text inputs
    ///
    /// ### Arguments
    /// - `color`: The color to commit
    /// - `source`: The input the color was typed in, whose text is left as typed
    /// - `window`: The window context
    /// - `cx`: The color picker bar context
    fn commit_color(
        &mut self,
        color: Hsla,
        source: Option<ColorInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.color = color;
        for target in ColorInput::ALL {
            if Some(target) == source {
                continue;
            }
            let formatted = target.format(color);
            target.input(self).update(cx, |state, cx| {
                state.set_value(formatted, window, cx);
            });
        }
    }

    /// Insert a value at the cursor position in the bar's editor, replacing the current selection if any.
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
        if let Some(content) = self
            .editor
            .upgrade()
            .filter(|content| content.read(cx).is_editable())
        {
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
        if sync_siblings {
            self.commit_color(color, Some(source), window, cx);
        }
    }
}
