#[cfg(feature = "fps-hud")]
use super::super::actions::ToggleFpsHud;
use super::super::actions::{
    AddNextOccurrence, CloseAllFiles, CloseFile, CloseWindow, FindAndReplace, FindInFile, FoldAll,
    FoldAtLevel, GoToParentFolder, JumpToLine, NewFile, NewWindow, NextTab, OpenFile, OpenPath,
    OpenRemote, PreviousTab, PrintFile, Quit, SaveFile, SaveFileAs, SearchNext, SearchPrevious,
    SelectAllOccurrences, ShowRemoteUrlHistory, SplitSelectionIntoLines, ToggleColorPicker,
    ToggleCommandPalette, ToggleFold, UnfoldAll,
};
use super::{
    PATH_BROWSER_BINDING_PREDICATE, REMOTE_URL_COMBO_BINDING_PREDICATE, SCOPED_BINDING_PREDICATE,
};
use gpui_kit::KeyBinding;

/// Keybinding action target used to map shortcuts to dispatchable Fulgur actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum KeybindingDispatchAction {
    OpenFile,
    NewFile,
    OpenPath,
    OpenRemote,
    NewWindow,
    CloseFile,
    CloseAllFiles,
    CloseWindow,
    Quit,
    SaveFile,
    SaveFileAs,
    FindInFile,
    FindAndReplace,
    SearchNext,
    SearchPrevious,
    NextTab,
    PreviousTab,
    JumpToLine,
    PrintFile,
    ToggleColorPicker,
    ToggleCommandPalette,
    ShowRemoteUrlHistory,
    GoToParentFolder,
    FoldAll,
    UnfoldAll,
    ToggleFold,
    FoldAtLevel(usize),
    AddNextOccurrence,
    SelectAllOccurrences,
    SplitSelectionIntoLines,
    #[cfg(feature = "fps-hud")]
    ToggleFpsHud,
}

/// A platform keybinding dispatch specification used to build runtime keybindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeybindingDispatchSpec {
    pub(super) keystroke: &'static str,
    pub(super) action: KeybindingDispatchAction,
}

impl KeybindingDispatchSpec {
    /// Create a keybinding dispatch specification.
    ///
    /// ### Parameters:
    /// - `keystroke`: The key combination string consumed by GPUI.
    /// - `action`: The action to dispatch for this keybinding.
    ///
    /// ### Returns:
    /// - `Self`: The new keybinding dispatch specification.
    pub(super) const fn new(keystroke: &'static str, action: KeybindingDispatchAction) -> Self {
        Self { keystroke, action }
    }

    /// Convert this dispatch specification into a GPUI keybinding instance.
    ///
    /// ### Returns:
    /// - `KeyBinding`: The runtime keybinding bound to the configured action, scoped
    ///   to this action's key context.
    pub(super) fn into_key_binding(self) -> KeyBinding {
        let context = self.action.key_context();
        match self.action {
            KeybindingDispatchAction::OpenFile => {
                KeyBinding::new(self.keystroke, OpenFile, context)
            }
            KeybindingDispatchAction::NewFile => KeyBinding::new(self.keystroke, NewFile, context),
            KeybindingDispatchAction::OpenPath => {
                KeyBinding::new(self.keystroke, OpenPath, context)
            }
            KeybindingDispatchAction::OpenRemote => {
                KeyBinding::new(self.keystroke, OpenRemote, context)
            }
            KeybindingDispatchAction::NewWindow => {
                KeyBinding::new(self.keystroke, NewWindow, context)
            }
            KeybindingDispatchAction::CloseFile => {
                KeyBinding::new(self.keystroke, CloseFile, context)
            }
            KeybindingDispatchAction::CloseAllFiles => {
                KeyBinding::new(self.keystroke, CloseAllFiles, context)
            }
            KeybindingDispatchAction::CloseWindow => {
                KeyBinding::new(self.keystroke, CloseWindow, context)
            }
            KeybindingDispatchAction::Quit => KeyBinding::new(self.keystroke, Quit, context),
            KeybindingDispatchAction::SaveFile => {
                KeyBinding::new(self.keystroke, SaveFile, context)
            }
            KeybindingDispatchAction::SaveFileAs => {
                KeyBinding::new(self.keystroke, SaveFileAs, context)
            }
            KeybindingDispatchAction::FindInFile => {
                KeyBinding::new(self.keystroke, FindInFile, context)
            }
            KeybindingDispatchAction::FindAndReplace => {
                KeyBinding::new(self.keystroke, FindAndReplace, context)
            }
            KeybindingDispatchAction::SearchNext => {
                KeyBinding::new(self.keystroke, SearchNext, context)
            }
            KeybindingDispatchAction::SearchPrevious => {
                KeyBinding::new(self.keystroke, SearchPrevious, context)
            }
            KeybindingDispatchAction::NextTab => KeyBinding::new(self.keystroke, NextTab, context),
            KeybindingDispatchAction::PreviousTab => {
                KeyBinding::new(self.keystroke, PreviousTab, context)
            }
            KeybindingDispatchAction::JumpToLine => {
                KeyBinding::new(self.keystroke, JumpToLine, context)
            }
            KeybindingDispatchAction::PrintFile => {
                KeyBinding::new(self.keystroke, PrintFile, context)
            }
            KeybindingDispatchAction::ToggleColorPicker => {
                KeyBinding::new(self.keystroke, ToggleColorPicker, context)
            }
            KeybindingDispatchAction::ToggleCommandPalette => {
                KeyBinding::new(self.keystroke, ToggleCommandPalette, context)
            }
            KeybindingDispatchAction::ShowRemoteUrlHistory => {
                KeyBinding::new(self.keystroke, ShowRemoteUrlHistory, context)
            }
            KeybindingDispatchAction::GoToParentFolder => {
                KeyBinding::new(self.keystroke, GoToParentFolder, context)
            }
            KeybindingDispatchAction::FoldAll => KeyBinding::new(self.keystroke, FoldAll, context),
            KeybindingDispatchAction::UnfoldAll => {
                KeyBinding::new(self.keystroke, UnfoldAll, context)
            }
            KeybindingDispatchAction::ToggleFold => {
                KeyBinding::new(self.keystroke, ToggleFold, context)
            }
            KeybindingDispatchAction::FoldAtLevel(level) => {
                KeyBinding::new(self.keystroke, FoldAtLevel(level), context)
            }
            KeybindingDispatchAction::AddNextOccurrence => {
                KeyBinding::new(self.keystroke, AddNextOccurrence, context)
            }
            KeybindingDispatchAction::SelectAllOccurrences => {
                KeyBinding::new(self.keystroke, SelectAllOccurrences, context)
            }
            KeybindingDispatchAction::SplitSelectionIntoLines => {
                KeyBinding::new(self.keystroke, SplitSelectionIntoLines, context)
            }
            #[cfg(feature = "fps-hud")]
            KeybindingDispatchAction::ToggleFpsHud => {
                KeyBinding::new(self.keystroke, ToggleFpsHud, context)
            }
        }
    }
}

impl KeybindingDispatchAction {
    /// Get the key context under which this action's binding is active.
    ///
    /// ### Returns
    /// - `Some(&'static str)`: The key context the binding is scoped to
    /// - `None`: The binding is global
    pub(super) const fn key_context(self) -> Option<&'static str> {
        match self {
            Self::OpenFile
            | Self::NewFile
            | Self::OpenPath
            | Self::OpenRemote
            | Self::NewWindow
            | Self::CloseWindow
            | Self::Quit => None,
            Self::CloseFile
            | Self::CloseAllFiles
            | Self::SaveFile
            | Self::SaveFileAs
            | Self::FindInFile
            | Self::FindAndReplace
            | Self::SearchNext
            | Self::SearchPrevious
            | Self::NextTab
            | Self::PreviousTab
            | Self::JumpToLine
            | Self::PrintFile
            | Self::ToggleColorPicker
            | Self::ToggleCommandPalette
            | Self::FoldAll
            | Self::UnfoldAll
            | Self::ToggleFold
            | Self::FoldAtLevel(_)
            | Self::AddNextOccurrence
            | Self::SelectAllOccurrences
            | Self::SplitSelectionIntoLines => Some(SCOPED_BINDING_PREDICATE),
            #[cfg(feature = "fps-hud")]
            Self::ToggleFpsHud => Some(SCOPED_BINDING_PREDICATE),
            Self::ShowRemoteUrlHistory => Some(REMOTE_URL_COMBO_BINDING_PREDICATE),
            Self::GoToParentFolder => Some(PATH_BROWSER_BINDING_PREDICATE),
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "gpui-test-support")]
    use super::super::defaults::default_keybinding_dispatch_specs;
    use super::KeybindingDispatchAction;
    use core::prelude::v1::test;

    #[test]
    fn test_search_shortcuts_are_scoped_to_the_application_content() {
        assert_eq!(
            KeybindingDispatchAction::FindAndReplace.key_context(),
            KeybindingDispatchAction::FindInFile.key_context()
        );
        assert!(
            KeybindingDispatchAction::FindAndReplace
                .key_context()
                .is_some()
        );
    }

    #[test]
    fn test_scoped_predicate_matches_editor_input_depth_but_not_modal_inputs() {
        let scoped =
            gpui_kit::KeyBindingContextPredicate::parse(super::SCOPED_BINDING_PREDICATE).unwrap();
        let input = gpui_kit::KeyBindingContextPredicate::parse("Input").unwrap();

        let editor_stack = [
            gpui_kit::KeyContext::parse("Fulgur").unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        assert_eq!(
            scoped.depth_of(&editor_stack),
            input.depth_of(&editor_stack),
            "scoped bindings must match at the same depth as gpui-component's \
             Input bindings, so Fulgur's later registration wins the tie"
        );

        let dialog_stack = [
            gpui_kit::KeyContext::parse("Dialog").unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        assert_eq!(
            scoped.depth_of(&dialog_stack),
            None,
            "scoped bindings must not fire inside modal inputs"
        );

        let content_stack = [gpui_kit::KeyContext::parse("Fulgur").unwrap()];
        assert!(
            scoped.depth_of(&content_stack).is_some(),
            "scoped bindings must fire when the app content itself is focused"
        );
    }

    #[test]
    fn test_remote_url_history_shortcut_only_fires_inside_the_url_combo_box() {
        let context = KeybindingDispatchAction::ShowRemoteUrlHistory
            .key_context()
            .expect("the remote URL history shortcut must be scoped");
        let combo = gpui_kit::KeyBindingContextPredicate::parse(context).unwrap();

        let dialog_input_stack = [
            gpui_kit::KeyContext::parse("Dialog").unwrap(),
            gpui_kit::KeyContext::parse(super::super::KEY_CONTEXT_REMOTE_URL_COMBO).unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        let input = gpui_kit::KeyBindingContextPredicate::parse("Input").unwrap();
        assert_eq!(
            combo.depth_of(&dialog_input_stack),
            input.depth_of(&dialog_input_stack),
            "the shortcut must reach the URL input of the Open Remote File dialog, \
             at the depth of its own bindings so Fulgur's later registration wins"
        );

        let editor_stack = [
            gpui_kit::KeyContext::parse("Fulgur").unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        assert_eq!(
            combo.depth_of(&editor_stack),
            None,
            "the shortcut must leave the editor alone"
        );
    }

    #[test]
    fn test_parent_folder_shortcut_only_fires_inside_a_path_browser() {
        let context = KeybindingDispatchAction::GoToParentFolder
            .key_context()
            .expect("the parent folder shortcut must be scoped");
        let browser = gpui_kit::KeyBindingContextPredicate::parse(context).unwrap();

        let dialog_input_stack = [
            gpui_kit::KeyContext::parse("Dialog").unwrap(),
            gpui_kit::KeyContext::parse(super::super::KEY_CONTEXT_PATH_BROWSER).unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        let input = gpui_kit::KeyBindingContextPredicate::parse("Input").unwrap();
        assert_eq!(
            browser.depth_of(&dialog_input_stack),
            input.depth_of(&dialog_input_stack),
            "the shortcut must reach the path input of an open dialog browser, \
             at the depth of its own bindings so Fulgur's later registration wins"
        );

        let editor_stack = [
            gpui_kit::KeyContext::parse("Fulgur").unwrap(),
            gpui_kit::KeyContext::parse("Input").unwrap(),
        ];
        assert_eq!(
            browser.depth_of(&editor_stack),
            None,
            "the shortcut must leave the editor alone"
        );
    }

    #[test]
    fn test_window_level_actions_are_global_and_editor_actions_are_scoped() {
        let window_level = [
            KeybindingDispatchAction::OpenFile,
            KeybindingDispatchAction::NewFile,
            KeybindingDispatchAction::OpenPath,
            KeybindingDispatchAction::OpenRemote,
            KeybindingDispatchAction::NewWindow,
            KeybindingDispatchAction::CloseWindow,
            KeybindingDispatchAction::Quit,
        ];
        for action in window_level {
            assert_eq!(action.key_context(), None, "{action:?} should be global");
        }

        let editor_scoped = [
            KeybindingDispatchAction::CloseFile,
            KeybindingDispatchAction::CloseAllFiles,
            KeybindingDispatchAction::SaveFile,
            KeybindingDispatchAction::SaveFileAs,
            KeybindingDispatchAction::FindInFile,
            KeybindingDispatchAction::SearchNext,
            KeybindingDispatchAction::SearchPrevious,
            KeybindingDispatchAction::NextTab,
            KeybindingDispatchAction::PreviousTab,
            KeybindingDispatchAction::JumpToLine,
            KeybindingDispatchAction::PrintFile,
            KeybindingDispatchAction::ToggleColorPicker,
            KeybindingDispatchAction::ToggleCommandPalette,
        ];
        for action in editor_scoped {
            assert_eq!(
                action.key_context(),
                Some(super::SCOPED_BINDING_PREDICATE),
                "{action:?} should be scoped to the application content"
            );
        }
    }

    /// Check whether two bindings share a keystroke sequence or one is a prefix of the other.
    ///
    /// ### Arguments
    /// - `first`: One of the bindings to compare
    /// - `second`: The other binding to compare
    ///
    /// ### Returns
    /// - `bool`: `true` when typing one binding's keystrokes would also trigger or start the other
    #[cfg(feature = "gpui-test-support")]
    fn keystrokes_overlap(first: &gpui_kit::KeyBinding, second: &gpui_kit::KeyBinding) -> bool {
        first
            .keystrokes()
            .iter()
            .zip(second.keystrokes())
            .all(|(left, right)| {
                left.inner().modifiers == right.inner().modifiers
                    && left.inner().key == right.inner().key
            })
    }

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_scoped_shortcuts_only_override_the_editor_bindings_they_claim(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        #[cfg(target_os = "macos")]
        let claimed_from_editor = ["cmd-f", "cmd-shift-f"];
        #[cfg(not(target_os = "macos"))]
        let claimed_from_editor = ["ctrl-f", "ctrl-h"];

        let editor_stack = [
            gpui_kit::KeyContext::parse(super::super::KEY_CONTEXT_FULGUR).unwrap(),
            gpui_kit::KeyContext::parse(super::super::KEY_CONTEXT_INPUT).unwrap(),
        ];

        let collisions: Vec<String> = cx.update(|cx| {
            crate::test_support::init_test_app(cx);
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let upstream_editor_bindings: Vec<&gpui_kit::KeyBinding> = keymap
                .bindings()
                .filter(|binding| {
                    binding
                        .predicate()
                        .is_some_and(|predicate| predicate.depth_of(&editor_stack).is_some())
                })
                .collect();

            default_keybinding_dispatch_specs()
                .into_iter()
                .filter(|spec| spec.action.key_context() == Some(super::SCOPED_BINDING_PREDICATE))
                .filter(|spec| !claimed_from_editor.contains(&spec.keystroke))
                .flat_map(|spec| {
                    let fulgur_binding = spec.into_key_binding();
                    upstream_editor_bindings
                        .iter()
                        .filter(|upstream| keystrokes_overlap(&fulgur_binding, upstream))
                        .map(|upstream| {
                            format!(
                                "{} ({:?}) shadows the editor's {}",
                                spec.keystroke,
                                spec.action,
                                upstream.action().name()
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        });

        assert!(
            collisions.is_empty(),
            "scoped Fulgur shortcuts win ties with the editor's Input bindings, \
             so these would silently replace editor behaviour: {collisions:#?}"
        );
    }
}
