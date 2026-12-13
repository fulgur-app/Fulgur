//! Tests for the window side of the command palette.

mod context;
mod dispatch;

use crate::fulgur::{
    Fulgur,
    ui::command_palette::{CommandPaletteEvent, PaletteCommand, PaletteContext},
    ui::tabs::editor_tab::EditorTab,
};
use gpui_kit::{App, Context, Entity, VisualTestContext, Window};

/// Reshape the active editor tab, then snapshot the palette context of its window.
///
/// ### Arguments
/// - `fulgur`: The window state owning the active editor tab
/// - `visual_cx`: The visual test context of that window
/// - `configure`: Applied to the active editor tab before the snapshot is taken
///
/// ### Returns
/// - `PaletteContext`: The context derived from the reshaped window state
pub(super) fn context_with_active_editor(
    fulgur: &Entity<Fulgur>,
    visual_cx: &mut VisualTestContext,
    configure: impl FnOnce(&mut EditorTab),
) -> PaletteContext {
    visual_cx.update(|_window, cx| {
        fulgur.update(cx, |this, cx| {
            this.update_active_editor_tab(cx, |editor, _| configure(editor))
                .expect("the test window should start on an editor tab");
            this.palette_context(cx)
        })
    })
}

/// Run a command as if the user had confirmed it in the palette.
///
/// ### Arguments
/// - `fulgur`: The window state receiving the palette event
/// - `command`: The confirmed command
/// - `window`: The window to run the command in
/// - `cx`: The application context
pub(super) fn run(
    fulgur: &mut Fulgur,
    command: PaletteCommand,
    window: &mut Window,
    cx: &mut Context<Fulgur>,
) {
    fulgur.on_command_palette_event(CommandPaletteEvent::Run(command), window, cx);
}

/// Read the active editor tab's text.
///
/// ### Arguments
/// - `fulgur`: The window state owning the active editor tab
/// - `cx`: The application context
///
/// ### Returns
/// - `String`: The buffer content of the active editor tab
pub(super) fn active_text(fulgur: &Fulgur, cx: &App) -> String {
    fulgur
        .get_active_editor_tab(cx)
        .expect("expected an active editor tab")
        .content
        .read(cx)
        .text()
        .to_string()
}
