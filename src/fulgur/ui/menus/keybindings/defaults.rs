use super::dispatch::{KeybindingDispatchAction, KeybindingDispatchSpec};

/// Build platform-specific keybinding dispatch specifications.
///
/// ### Returns:
/// `Vec<KeybindingDispatchSpec>`: The complete keybinding-to-action mapping for this platform.
pub(super) fn default_keybinding_dispatch_specs() -> Vec<KeybindingDispatchSpec> {
    vec![
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-o", KeybindingDispatchAction::OpenFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-o", KeybindingDispatchAction::OpenFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-n", KeybindingDispatchAction::NewFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-n", KeybindingDispatchAction::NewFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-o", KeybindingDispatchAction::OpenPath),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-o", KeybindingDispatchAction::OpenPath),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-r", KeybindingDispatchAction::OpenRemote),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-r", KeybindingDispatchAction::OpenRemote),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-n", KeybindingDispatchAction::NewWindow),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-n", KeybindingDispatchAction::NewWindow),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-w", KeybindingDispatchAction::CloseFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-w", KeybindingDispatchAction::CloseFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-w", KeybindingDispatchAction::CloseAllFiles),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-w", KeybindingDispatchAction::CloseAllFiles),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-w", KeybindingDispatchAction::CloseWindow),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-w", KeybindingDispatchAction::CloseWindow),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("alt-f4", KeybindingDispatchAction::CloseWindow),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-q", KeybindingDispatchAction::Quit),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-q", KeybindingDispatchAction::Quit),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-s", KeybindingDispatchAction::SaveFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-s", KeybindingDispatchAction::SaveFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-s", KeybindingDispatchAction::SaveFileAs),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-s", KeybindingDispatchAction::SaveFileAs),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-f", KeybindingDispatchAction::FindInFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-f", KeybindingDispatchAction::FindInFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-f", KeybindingDispatchAction::FindAndReplace),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-h", KeybindingDispatchAction::FindAndReplace),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-g", KeybindingDispatchAction::SearchNext),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("f3", KeybindingDispatchAction::SearchNext),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-g", KeybindingDispatchAction::SearchPrevious),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("shift-f3", KeybindingDispatchAction::SearchPrevious),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-alt-right", KeybindingDispatchAction::NextTab),
        // gpui reports cmd-shift-] as cmd-}, so the shifted bracket is the bound key
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-}", KeybindingDispatchAction::NextTab),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-pagedown", KeybindingDispatchAction::NextTab),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-tab", KeybindingDispatchAction::NextTab),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-alt-left", KeybindingDispatchAction::PreviousTab),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-{", KeybindingDispatchAction::PreviousTab),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-pageup", KeybindingDispatchAction::PreviousTab),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-tab", KeybindingDispatchAction::PreviousTab),
        KeybindingDispatchSpec::new("ctrl-g", KeybindingDispatchAction::JumpToLine),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-p", KeybindingDispatchAction::PrintFile),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-p", KeybindingDispatchAction::PrintFile),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-shift-c", KeybindingDispatchAction::ToggleColorPicker),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-shift-c", KeybindingDispatchAction::ToggleColorPicker),
        #[cfg(all(feature = "fps-hud", target_os = "macos"))]
        KeybindingDispatchSpec::new("cmd-alt-shift-f", KeybindingDispatchAction::ToggleFpsHud),
        #[cfg(all(feature = "fps-hud", not(target_os = "macos")))]
        KeybindingDispatchSpec::new("ctrl-alt-shift-f", KeybindingDispatchAction::ToggleFpsHud),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new(
            "cmd-shift-p",
            KeybindingDispatchAction::ToggleCommandPalette,
        ),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new(
            "ctrl-shift-p",
            KeybindingDispatchAction::ToggleCommandPalette,
        ),
        KeybindingDispatchSpec::new("alt-down", KeybindingDispatchAction::ShowRemoteUrlHistory),
        KeybindingDispatchSpec::new("alt-up", KeybindingDispatchAction::GoToParentFolder),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-0", KeybindingDispatchAction::FoldAll),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-0", KeybindingDispatchAction::FoldAll),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-j", KeybindingDispatchAction::UnfoldAll),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-j", KeybindingDispatchAction::UnfoldAll),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-l", KeybindingDispatchAction::ToggleFold),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-l", KeybindingDispatchAction::ToggleFold),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-1", KeybindingDispatchAction::FoldAtLevel(1)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-1", KeybindingDispatchAction::FoldAtLevel(1)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-2", KeybindingDispatchAction::FoldAtLevel(2)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-2", KeybindingDispatchAction::FoldAtLevel(2)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-3", KeybindingDispatchAction::FoldAtLevel(3)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-3", KeybindingDispatchAction::FoldAtLevel(3)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-4", KeybindingDispatchAction::FoldAtLevel(4)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-4", KeybindingDispatchAction::FoldAtLevel(4)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-5", KeybindingDispatchAction::FoldAtLevel(5)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-5", KeybindingDispatchAction::FoldAtLevel(5)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-6", KeybindingDispatchAction::FoldAtLevel(6)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-6", KeybindingDispatchAction::FoldAtLevel(6)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-k cmd-7", KeybindingDispatchAction::FoldAtLevel(7)),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-k ctrl-7", KeybindingDispatchAction::FoldAtLevel(7)),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new("cmd-d", KeybindingDispatchAction::AddNextOccurrence),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new("ctrl-d", KeybindingDispatchAction::AddNextOccurrence),
        #[cfg(target_os = "macos")]
        KeybindingDispatchSpec::new(
            "cmd-shift-l",
            KeybindingDispatchAction::SelectAllOccurrences,
        ),
        #[cfg(not(target_os = "macos"))]
        KeybindingDispatchSpec::new(
            "ctrl-shift-l",
            KeybindingDispatchAction::SelectAllOccurrences,
        ),
        KeybindingDispatchSpec::new(
            "alt-shift-i",
            KeybindingDispatchAction::SplitSelectionIntoLines,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::{KeybindingDispatchAction, default_keybinding_dispatch_specs};
    use core::prelude::v1::test;
    use std::collections::HashSet;

    fn has_binding(
        specs: &[super::KeybindingDispatchSpec],
        keystroke: &str,
        action: KeybindingDispatchAction,
    ) -> bool {
        specs
            .iter()
            .any(|spec| spec.keystroke == keystroke && spec.action == action)
    }

    #[test]
    fn test_default_keybinding_dispatch_specs_include_core_editor_actions() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        assert!(has_binding(
            &specs,
            "cmd-o",
            KeybindingDispatchAction::OpenFile
        ));
        #[cfg(not(target_os = "macos"))]
        assert!(has_binding(
            &specs,
            "ctrl-o",
            KeybindingDispatchAction::OpenFile
        ));

        #[cfg(target_os = "macos")]
        assert!(has_binding(
            &specs,
            "cmd-s",
            KeybindingDispatchAction::SaveFile
        ));
        #[cfg(not(target_os = "macos"))]
        assert!(has_binding(
            &specs,
            "ctrl-s",
            KeybindingDispatchAction::SaveFile
        ));

        assert!(has_binding(
            &specs,
            "ctrl-g",
            KeybindingDispatchAction::JumpToLine
        ));
    }

    #[test]
    fn test_default_keybinding_dispatch_specs_claim_the_upstream_replace_shortcuts() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        {
            assert!(has_binding(
                &specs,
                "cmd-f",
                KeybindingDispatchAction::FindInFile
            ));
            assert!(has_binding(
                &specs,
                "cmd-shift-f",
                KeybindingDispatchAction::FindAndReplace
            ));
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(has_binding(
                &specs,
                "ctrl-f",
                KeybindingDispatchAction::FindInFile
            ));
            assert!(has_binding(
                &specs,
                "ctrl-h",
                KeybindingDispatchAction::FindAndReplace
            ));
        }
    }

    #[test]
    fn test_default_keybinding_dispatch_specs_include_platform_quit_shortcuts() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        assert!(has_binding(&specs, "cmd-q", KeybindingDispatchAction::Quit));

        #[cfg(not(target_os = "macos"))]
        {
            assert!(!has_binding(
                &specs,
                "cmd-q",
                KeybindingDispatchAction::Quit
            ));
            assert!(has_binding(
                &specs,
                "ctrl-q",
                KeybindingDispatchAction::Quit
            ));
            assert!(
                !has_binding(&specs, "alt-f4", KeybindingDispatchAction::Quit),
                "alt-f4 closes the current window on Windows and Linux, not the application"
            );
        }
    }

    #[test]
    fn test_default_keybinding_dispatch_specs_include_platform_close_window_shortcuts() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        assert!(has_binding(
            &specs,
            "cmd-shift-w",
            KeybindingDispatchAction::CloseWindow
        ));

        #[cfg(not(target_os = "macos"))]
        {
            assert!(has_binding(
                &specs,
                "ctrl-shift-w",
                KeybindingDispatchAction::CloseWindow
            ));
            assert!(has_binding(
                &specs,
                "alt-f4",
                KeybindingDispatchAction::CloseWindow
            ));
        }
    }

    #[test]
    fn test_close_all_files_uses_the_close_all_chord() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        assert!(has_binding(
            &specs,
            "cmd-k cmd-w",
            KeybindingDispatchAction::CloseAllFiles
        ));
        #[cfg(not(target_os = "macos"))]
        assert!(has_binding(
            &specs,
            "ctrl-k ctrl-w",
            KeybindingDispatchAction::CloseAllFiles
        ));
    }

    #[test]
    fn test_default_keybinding_dispatch_specs_bind_each_keystroke_once() {
        let specs = default_keybinding_dispatch_specs();
        let unique_keystrokes: HashSet<&str> = specs.iter().map(|spec| spec.keystroke).collect();

        assert_eq!(unique_keystrokes.len(), specs.len());
    }

    #[test]
    fn test_tab_switching_uses_the_conventional_shortcuts() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        let (next_tab, previous_tab) = (["cmd-alt-right", "cmd-}"], ["cmd-alt-left", "cmd-{"]);
        #[cfg(not(target_os = "macos"))]
        let (next_tab, previous_tab) = (
            ["ctrl-pagedown", "ctrl-tab"],
            ["ctrl-pageup", "ctrl-shift-tab"],
        );

        for keystroke in next_tab {
            assert!(has_binding(
                &specs,
                keystroke,
                KeybindingDispatchAction::NextTab
            ));
        }
        for keystroke in previous_tab {
            assert!(has_binding(
                &specs,
                keystroke,
                KeybindingDispatchAction::PreviousTab
            ));
        }
    }

    #[test]
    fn test_fold_commands_use_the_scoped_ctrl_k_chords() {
        let specs = default_keybinding_dispatch_specs();
        #[cfg(target_os = "macos")]
        let prefix = "cmd-k cmd-";
        #[cfg(not(target_os = "macos"))]
        let prefix = "ctrl-k ctrl-";

        let mut expected = vec![
            (format!("{prefix}0"), KeybindingDispatchAction::FoldAll),
            (format!("{prefix}j"), KeybindingDispatchAction::UnfoldAll),
            (format!("{prefix}l"), KeybindingDispatchAction::ToggleFold),
        ];
        expected.extend(
            (1..=crate::fulgur::editor_tab::MAX_FOLD_LEVEL).map(|level| {
                (
                    format!("{prefix}{level}"),
                    KeybindingDispatchAction::FoldAtLevel(level),
                )
            }),
        );
        for (keystroke, action) in expected {
            assert!(
                has_binding(&specs, &keystroke, action),
                "{keystroke} should dispatch {action:?}"
            );
            assert_eq!(
                action.key_context(),
                Some(super::super::SCOPED_BINDING_PREDICATE),
                "{action:?} acts on the editor and must not fire in dialogs"
            );
        }
    }

    #[test]
    fn test_multi_selection_commands_use_the_conventional_scoped_shortcuts() {
        let specs = default_keybinding_dispatch_specs();
        #[cfg(target_os = "macos")]
        let (add_next, select_all) = ("cmd-d", "cmd-shift-l");
        #[cfg(not(target_os = "macos"))]
        let (add_next, select_all) = ("ctrl-d", "ctrl-shift-l");

        for (keystroke, action) in [
            (add_next, KeybindingDispatchAction::AddNextOccurrence),
            (select_all, KeybindingDispatchAction::SelectAllOccurrences),
            (
                "alt-shift-i",
                KeybindingDispatchAction::SplitSelectionIntoLines,
            ),
        ] {
            assert!(
                has_binding(&specs, keystroke, action),
                "{keystroke} should dispatch {action:?}"
            );
            assert_eq!(
                action.key_context(),
                Some(super::super::SCOPED_BINDING_PREDICATE),
                "{action:?} acts on the editor and must not fire in dialogs"
            );
        }
    }

    #[test]
    fn test_the_command_palette_claims_the_conventional_shortcut() {
        let specs = default_keybinding_dispatch_specs();

        #[cfg(target_os = "macos")]
        assert!(has_binding(
            &specs,
            "cmd-shift-p",
            KeybindingDispatchAction::ToggleCommandPalette
        ));
        #[cfg(not(target_os = "macos"))]
        assert!(has_binding(
            &specs,
            "ctrl-shift-p",
            KeybindingDispatchAction::ToggleCommandPalette
        ));
    }
}
