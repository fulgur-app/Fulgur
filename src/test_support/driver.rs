//! A test driver that operates a `Fulgur` window the way a user does.

use crate::fulgur::Fulgur;
use crate::fulgur::ui::menus::build_default_key_bindings;
use crate::fulgur::ui::tabs::tab::Tab;
use gpui_kit::component::WindowExt;
use gpui_kit::component::input::EditorState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    Action, App, ElementId, Entity, FocusHandle, Focusable, KeyUpEvent, Keystroke,
    VisualTestContext,
};
use std::path::{Path, PathBuf};

/// Bind the application's default key bindings, as `Fulgur::init` does at startup.
///
/// ### Arguments
/// - `cx`: The application context to bind the keys in
pub fn bind_default_keys(cx: &mut App) {
    cx.bind_keys(build_default_key_bindings());
}

/// Press the keystrokes bound to an action in the focused context of a window.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
/// - `action`: The action whose key binding is pressed
///
/// ### Panics
/// - Panics if nothing is focused, or if no key binding reaches `action` from the focused
///   element, so a missing or wrongly scoped binding fails the test.
pub fn press_action_in(visual_cx: &mut VisualTestContext, action: &dyn Action) {
    press_binding(visual_cx, action, None);
}

/// Press and release keys in a window, as a keyboard does.
///
/// A focused button is clicked when the key is released, so a key down alone never presses it.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
/// - `keystrokes`: The space separated keys to press
///
/// ### Panics
/// - Panics if a keystroke cannot be parsed.
pub fn press_keys_in(visual_cx: &mut VisualTestContext, keystrokes: &str) {
    visual_cx.update(TestWindowExt::render_frame);
    visual_cx.run_until_parked();
    for source in keystrokes.split(' ') {
        visual_cx.simulate_keystrokes(source);
        let keystroke = visual_cx
            .update(|_window, cx| Keystroke::parse_with_os(source, cx.platform_info().os))
            .unwrap_or_else(|error| panic!("`{source}` is not a keystroke: {error}"));
        visual_cx.simulate_event(KeyUpEvent { keystroke });
    }
    visual_cx.run_until_parked();
}

/// Resolve the key binding of an action, then dispatch its keystrokes to the focused element.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
/// - `action`: The action whose key binding is pressed
/// - `resolve_from`: The element whose key context resolves the binding, or `None` for the
///   focused element
///
/// ### Panics
/// - Panics if nothing is focused, or if no key binding reaches `action` from that element.
fn press_binding(
    visual_cx: &mut VisualTestContext,
    action: &dyn Action,
    resolve_from: Option<FocusHandle>,
) {
    visual_cx.update(|window, cx| {
        window.render_frame(cx);
        let resolve_from = resolve_from
            .or_else(|| window.focused(cx))
            .unwrap_or_else(|| panic!("nothing is focused to press `{}` in", action.name()));
        let keystrokes: Vec<Keystroke> = window
            .highest_precedence_binding_for_action_in(action, &resolve_from)
            .unwrap_or_else(|| panic!("no key binding reaches `{}` there", action.name()))
            .keystrokes()
            .iter()
            .map(|keystroke| keystroke.inner().clone())
            .collect();
        for keystroke in keystrokes {
            window.dispatch_keystroke(keystroke, cx);
        }
    });
    visual_cx.run_until_parked();
}

/// Drives one `Fulgur` window through input only: key bindings, typed text, clicks on element
/// ids and answers to the native file prompts.
pub struct UiDriver {
    /// The window's `Fulgur` entity, used to read back what the user would see
    pub fulgur: Entity<Fulgur>,
    /// The visual test context of the window, for the rare assertion the driver does not cover
    pub cx: VisualTestContext,
}

impl UiDriver {
    /// Wrap an open `Fulgur` window.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's `Fulgur` entity
    /// - `cx`: The visual test context of the window
    ///
    /// ### Returns
    /// - `UiDriver`: The driver for that window
    #[must_use]
    pub fn new(fulgur: Entity<Fulgur>, cx: VisualTestContext) -> Self {
        Self { fulgur, cx }
    }

    /// Bind the default key bindings, then wrap an open `Fulgur` window.
    ///
    /// ### Arguments
    /// - `fulgur`: The window's `Fulgur` entity
    /// - `cx`: The visual test context of the window
    ///
    /// ### Returns
    /// - `UiDriver`: The driver for that window
    #[must_use]
    pub fn with_default_keys(fulgur: Entity<Fulgur>, mut cx: VisualTestContext) -> Self {
        cx.update(|_window, cx| bind_default_keys(cx));
        Self::new(fulgur, cx)
    }

    /// Press the keystrokes bound to an action in the focused context.
    ///
    /// ### Arguments
    /// - `action`: The action whose key binding is pressed
    ///
    /// ### Panics
    /// - Panics if nothing is focused, or if no key binding reaches `action` from the focused
    ///   element, so a missing or wrongly scoped binding fails the test.
    pub fn press_action(&mut self, action: &dyn Action) {
        press_binding(&mut self.cx, action, None);
    }

    /// Press the keystrokes the active editor binds to an action, wherever the focus is.
    ///
    /// ### Arguments
    /// - `action`: The action whose editor key binding is pressed
    ///
    /// ### Panics
    /// - Panics if the active tab is not an editor tab, or if the editor binds no key to `action`.
    pub fn press_editor_shortcut(&mut self, action: &dyn Action) {
        let editor = self.active_editor();
        let editor_focus = self
            .cx
            .update(|_window, cx| editor.read(cx).focus_handle(cx));
        press_binding(&mut self.cx, action, Some(editor_focus));
    }

    /// Press the keystrokes bound to an action that is registered but not exported by its crate.
    ///
    /// ### Arguments
    /// - `name`: The registered action name, such as `input::AddCursorAbove`
    ///
    /// ### Panics
    /// - Panics if no action is registered under `name`, or as [`UiDriver::press_action`] does.
    pub fn press_action_named(&mut self, name: &str) {
        let action = self.cx.update(|_window, cx| {
            cx.build_action(name, None)
                .unwrap_or_else(|error| panic!("no action is registered as `{name}`: {error}"))
        });
        self.press_action(action.as_ref());
    }

    /// Press keys that are not shortcuts, such as `enter`, `escape` or `tab`.
    ///
    /// ### Arguments
    /// - `keystrokes`: The space separated keys to press
    pub fn press(&mut self, keystrokes: &str) {
        press_keys_in(&mut self.cx, keystrokes);
    }

    /// Type text into the focused element.
    ///
    /// ### Arguments
    /// - `text`: The text to type
    pub fn type_text(&mut self, text: &str) {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        self.cx.run_until_parked();
    }

    /// Click the element rendered with an id.
    ///
    /// ### Arguments
    /// - `id`: The element id, as passed to `.id(..)` or a component's `new(id)`
    pub fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.cx.run_until_parked();
    }

    /// Answer the pending "Save As" prompt with a path.
    ///
    /// ### Arguments
    /// - `path`: The path the user picks
    ///
    /// ### Panics
    /// - Panics if no "Save As" prompt is pending.
    pub fn answer_save_prompt(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.cx.simulate_new_path_selection(|_| Some(path));
        self.cx.run_until_parked();
    }

    /// Answer the pending "Open" prompt with paths.
    ///
    /// ### Arguments
    /// - `paths`: The paths the user picks
    ///
    /// ### Panics
    /// - Panics if no "Open" prompt is pending.
    pub fn answer_open_prompt(&mut self, paths: &[&Path]) {
        let paths: Vec<PathBuf> = paths.iter().map(|path| path.to_path_buf()).collect();
        self.cx.simulate_path_prompt_response(|_| Some(paths));
        self.cx.run_until_parked();
    }

    /// The text of the active editor tab.
    ///
    /// ### Returns
    /// - `String`: The buffer content of the active editor tab
    ///
    /// ### Panics
    /// - Panics if the active tab is not an editor tab.
    pub fn active_text(&mut self) -> String {
        let editor = self.active_editor();
        self.cx
            .update(|_window, cx| editor.read(cx).value().to_string())
    }

    /// The titles of the window's tabs, in display order.
    ///
    /// ### Returns
    /// - `Vec<String>`: One title per tab
    pub fn tab_titles(&mut self) -> Vec<String> {
        let fulgur = self.fulgur.clone();
        self.cx.update(|_window, cx| {
            fulgur
                .read(cx)
                .tabs
                .iter()
                .map(|tab| tab.read(cx).title(cx).to_string())
                .collect()
        })
    }

    /// The position of the active tab.
    ///
    /// ### Returns
    /// - `Some(usize)`: The index of the active tab
    /// - `None`: The window has no active tab
    pub fn active_tab_index(&mut self) -> Option<usize> {
        let fulgur = self.fulgur.clone();
        self.cx
            .update(|_window, cx| fulgur.read(cx).active_tab_index(cx))
    }

    /// Whether the active tab has unsaved changes.
    ///
    /// ### Returns
    /// - `bool`: `true` when the active tab is marked modified
    pub fn active_modified(&mut self) -> bool {
        let fulgur = self.fulgur.clone();
        self.cx
            .update(|_window, cx| fulgur.read(cx).active_tab(cx).is_some_and(Tab::is_modified))
    }

    /// The file path of the active editor tab.
    ///
    /// ### Returns
    /// - `Some(PathBuf)`: The local file the active tab is bound to
    /// - `None`: The active tab is untitled, remote, or not an editor tab
    pub fn active_file_path(&mut self) -> Option<PathBuf> {
        let fulgur = self.fulgur.clone();
        self.cx.update(|_window, cx| {
            fulgur
                .read(cx)
                .get_active_editor_tab(cx)
                .and_then(|tab| tab.file_path().cloned())
        })
    }

    /// Whether an element with an id is part of the current frame.
    ///
    /// ### Arguments
    /// - `id`: The element id to look for
    ///
    /// ### Returns
    /// - `bool`: `true` when at least one element with that id is rendered
    pub fn is_rendered(&mut self, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            !window.find_all(id).is_empty()
        })
    }

    /// Whether the window shows a dialog.
    ///
    /// ### Returns
    /// - `bool`: `true` when a dialog is open
    pub fn has_dialog(&mut self) -> bool {
        self.cx.update(WindowExt::has_active_dialog)
    }

    /// Whether the active editor holds keyboard focus.
    ///
    /// ### Returns
    /// - `bool`: `true` when typed text would reach the active editor
    pub fn editor_focused(&mut self) -> bool {
        let editor = self.active_editor();
        self.cx
            .update(|window, cx| editor.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The content entity of the active editor tab.
    ///
    /// ### Returns
    /// - `Entity<EditorState>`: The active editor's content
    ///
    /// ### Panics
    /// - Panics if the active tab is not an editor tab.
    pub fn active_editor(&mut self) -> Entity<EditorState> {
        let fulgur = self.fulgur.clone();
        self.cx.update(|_window, cx| {
            fulgur
                .read(cx)
                .get_active_editor_tab(cx)
                .expect("the active tab should be an editor tab")
                .content
                .clone()
        })
    }
}
