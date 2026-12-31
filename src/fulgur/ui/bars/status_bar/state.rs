use crate::fulgur::Fulgur;
use gpui_kit::{EventEmitter, WeakEntity};

/// The status bar at the bottom of the window, rendered as its own entity
pub(crate) struct StatusBar {
    pub(super) fulgur: WeakEntity<Fulgur>,
}

/// Typed events emitted by the status bar toward the owning `Fulgur` window
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusBarEvent {
    JumpToLine,
    SelectLanguage,
    ToggleMarkdownPreview,
    ToggleMarkdownToolbar,
    ToggleCsvView,
    ToggleLogView,
    ToggleLogFollow,
    OpenShareSheet,
    ToggleColorPicker,
    ToggleLineEnding,
    ToggleWordCount,
    ToggleSoftWrap,
}

impl EventEmitter<StatusBarEvent> for StatusBar {}

impl StatusBar {
    /// Create a new status bar view
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads its state from
    ///
    /// ### Returns
    /// - `StatusBar`: The new status bar view
    pub(crate) fn new(fulgur: WeakEntity<Fulgur>) -> Self {
        Self { fulgur }
    }
}
