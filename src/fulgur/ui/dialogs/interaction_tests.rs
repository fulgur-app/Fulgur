//! Headless interaction tests for modal dialog initial focus, focus trapping and dismissal.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;

use crate::fulgur::Fulgur;
use crate::fulgur::editor_tab::TabLocation;
use crate::fulgur::sync::ssh::auth::{ChallengeAnswer, LoginAnswer, PassphraseAnswer};
use crate::fulgur::sync::ssh::session::{HostKeyDecision, HostKeyRequest};
use crate::fulgur::ui::dialogs::ssh_challenge::SshChallenge;
use crate::fulgur::ui::menus::ToggleCommandPalette;
use crate::test_support::{UiDriver, fold_from_first_line, open_fulgur_with_root};
use gpui_kit::component::input::SelectAll;
use gpui_kit::{Context, Focusable, Modifiers, TestAppContext, Window, point, px};

/// Three lines whose starts sit at byte offsets 0, 4 and 8.
const THREE_LINES: &str = "aaa\nbbb\nccc";

/// Byte offset of the start of the second line of `THREE_LINES`.
const SECOND_LINE_START: usize = 4;

/// Open a window whose focused editor holds `THREE_LINES`, then open Jump to line from the
/// status bar.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `UiDriver`: The driver of the window, showing the Jump to line dialog
fn open_jump_to_line(cx: &mut TestAppContext) -> UiDriver {
    let mut ui = open_focused_three_line_editor(cx);
    ui.click("status-jump-to-line");
    ui
}

/// Open a window whose focused editor holds `THREE_LINES` with the caret at its start.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `UiDriver`: The driver of the window, with the default key bindings bound
fn open_focused_three_line_editor(cx: &mut TestAppContext) -> UiDriver {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    let mut ui = UiDriver::with_default_keys(fulgur, visual_cx);
    let editor = ui.active_editor();
    ui.cx.update(|window, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_value(THREE_LINES, window, cx);
            editor.set_selected_range(0..0, cx);
        });
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    });
    ui.cx.run_until_parked();
    ui
}

/// The text typed into the Jump to line input.
///
/// ### Arguments
/// - `ui`: The driver of the window showing the dialog
///
/// ### Returns
/// - `String`: The input's current value
fn jump_input_value(ui: &mut UiDriver) -> String {
    let fulgur = ui.fulgur.clone();
    ui.cx.update(|_window, cx| {
        fulgur
            .read(cx)
            .jump_to_line_input
            .read(cx)
            .value()
            .to_string()
    })
}

/// The caret offset of the active editor.
///
/// ### Arguments
/// - `ui`: The driver of the window
///
/// ### Returns
/// - `usize`: The byte offset of the caret
fn caret(ui: &mut UiDriver) -> usize {
    let editor = ui.active_editor();
    ui.cx.update(|_window, cx| editor.read(cx).cursor())
}

#[gpui_kit::test]
fn test_status_bar_opens_jump_to_line_with_its_input_focused(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    assert!(ui.has_dialog());
    let fulgur = ui.fulgur.clone();
    let input_focused = ui.cx.update(|window, cx| {
        fulgur
            .read(cx)
            .jump_to_line_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    });
    assert!(input_focused, "the dialog must take keyboard focus");
}

#[gpui_kit::test]
fn test_jump_to_line_stays_closed_on_a_settings_tab(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let fulgur = ui.fulgur.clone();
    ui.cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            this.open_settings(window, cx);
            this.show_jump_to_line_dialog(window, cx);
        });
    });
    ui.cx.run_until_parked();

    assert!(
        !ui.has_dialog(),
        "a tab without text lines has nowhere to jump to"
    );
}

#[gpui_kit::test]
fn test_typing_under_a_dialog_never_reaches_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");

    assert_eq!(
        jump_input_value(&mut ui),
        "2",
        "typed text must go to the dialog input"
    );
    assert_eq!(
        ui.active_text(),
        THREE_LINES,
        "the editor under the dialog must not receive keystrokes"
    );
}

#[gpui_kit::test]
fn test_window_shortcuts_stay_inert_under_a_dialog(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.press_editor_shortcut(&ToggleCommandPalette);

    let fulgur = ui.fulgur.clone();
    assert!(
        !ui.cx
            .update(|_window, cx| fulgur.read(cx).command_palette.read(cx).is_open()),
        "a tab-scoped shortcut must not fire while a dialog holds focus"
    );
    assert!(ui.has_dialog());
}

#[gpui_kit::test]
fn test_clicking_the_backdrop_keeps_the_dialog_open(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.cx
        .simulate_click(point(px(5.0), px(5.0)), Modifiers::none());
    ui.cx.run_until_parked();

    assert!(
        ui.has_dialog(),
        "dialogs are dismissed by their buttons or Escape, never by a backdrop click"
    );
}

#[gpui_kit::test]
fn test_enter_jumps_and_hands_focus_back_to_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");
    ui.press("enter");

    assert!(!ui.has_dialog(), "Enter must confirm");
    assert!(
        ui.editor_focused(),
        "closing the dialog must return focus to the editor it was opened from"
    );
    assert_eq!(
        caret(&mut ui),
        SECOND_LINE_START,
        "the caret must land at the start of the requested line"
    );
}

#[gpui_kit::test]
fn test_escape_dismisses_without_jumping_and_refocuses_the_editor(cx: &mut TestAppContext) {
    let mut ui = open_jump_to_line(cx);

    ui.type_text("2");
    ui.press("escape");

    assert!(!ui.has_dialog(), "Escape must dismiss");
    assert!(ui.editor_focused());
    assert_eq!(
        caret(&mut ui),
        0,
        "a dismissed jump must leave the caret where it was"
    );
}

#[gpui_kit::test]
fn test_jumping_into_a_folded_region_unfolds_it(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let editor = ui.active_editor();
    fold_from_first_line(&editor, 2, &mut ui.cx);
    ui.click("status-jump-to-line");

    ui.type_text("2");
    ui.press("enter");

    let still_folded = ui
        .cx
        .update(|_window, cx| editor.read(cx).display_map().is_folded_at(0));
    assert!(!still_folded, "the fold hiding the target line must open");
    assert_eq!(
        caret(&mut ui),
        SECOND_LINE_START,
        "the caret must land on the requested line, not on the fold boundary"
    );
}

// ========== initial focus of the input dialogs ==========

/// Open a dialog over the focused editor, then draw its first frame so it moves focus to
/// its first control.
///
/// ### Arguments
/// - `ui`: The driver of the window, its editor focused
/// - `open`: Opens the dialog
fn open_dialog(
    ui: &mut UiDriver,
    open: impl FnOnce(&mut Fulgur, &mut Window, &mut Context<Fulgur>),
) {
    let fulgur = ui.fulgur.clone();
    ui.cx
        .update(|window, cx| fulgur.update(cx, |this, cx| open(this, window, cx)));
    ui.cx.run_until_parked();
    ui.cx.update(|window, cx| window.draw(cx).clear(cx));
    ui.cx.run_until_parked();
    assert!(ui.has_dialog(), "the dialog must be open");
}

/// Type into the dialog that just opened and confirm it with Enter.
///
/// ### Arguments
/// - `ui`: The driver of the window showing the dialog
/// - `text`: The text typed before confirming
fn type_and_confirm(ui: &mut UiDriver, text: &str) {
    ui.type_text(text);
    ui.press("enter");
    assert!(!ui.has_dialog(), "Enter must confirm the dialog");
}

#[gpui_kit::test]
fn test_rename_tab_opens_with_its_input_focused(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let fulgur = ui.fulgur.clone();
    let tab_id = ui
        .cx
        .update(|_window, cx| fulgur.read(cx).tabs[0].read(cx).id());

    open_dialog(&mut ui, |this, window, cx| {
        this.show_rename_tab_dialog(tab_id, window, cx);
    });

    let input_focused = ui.cx.update(|window, cx| {
        fulgur
            .read(cx)
            .rename_tab_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    });
    assert!(
        input_focused,
        "the name input must take the focus on opening"
    );
}

#[gpui_kit::test]
fn test_open_from_path_types_into_its_path_input(cx: &mut TestAppContext) {
    let dir = tempfile::TempDir::new().expect("failed to create temp dir");
    let file = dir.path().join("typed.txt");
    std::fs::write(&file, "typed").expect("failed to write temp file");
    let mut ui = open_focused_three_line_editor(cx);

    open_dialog(&mut ui, |this, window, cx| {
        this.show_open_from_path_dialog(window, cx);
    });
    // The input starts on the home folder; replace it with the typed path.
    ui.press_action(&SelectAll);
    type_and_confirm(&mut ui, &file.to_string_lossy());

    let opened = ui
        .active_file_path()
        .map(|path| path.canonicalize().expect("opened path must exist"));
    assert_eq!(
        opened,
        Some(file.canonicalize().expect("temp file must exist")),
        "the path typed on opening must reach the path input, ahead of its parent button"
    );
}

#[gpui_kit::test]
fn test_ssh_username_types_into_its_input(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let confirmed = Rc::new(RefCell::new(None));
    let confirmed_by_dialog = Rc::clone(&confirmed);

    open_dialog(&mut ui, move |this, window, cx| {
        this.show_ssh_username_dialog(window, cx, "example.com", 22, move |user, _, _| {
            *confirmed_by_dialog.borrow_mut() = Some(user);
        });
    });
    type_and_confirm(&mut ui, "alice");

    assert_eq!(confirmed.borrow().as_deref(), Some("alice"));
}

#[gpui_kit::test]
fn test_ssh_login_types_the_password_first(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let (answer_tx, answer_rx) = mpsc::channel();

    open_dialog(&mut ui, move |this, window, cx| {
        this.show_ssh_login_dialog(window, cx, "alice@example.com", true, None, answer_tx);
    });
    type_and_confirm(&mut ui, "secret");

    match answer_rx.try_recv().expect("the dialog must answer") {
        LoginAnswer::Password(password) => assert_eq!(password.as_str(), "secret"),
        _ => panic!("the typed text must reach the password input"),
    }
}

#[gpui_kit::test]
fn test_ssh_key_only_login_types_the_key_file(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let (answer_tx, answer_rx) = mpsc::channel();

    open_dialog(&mut ui, move |this, window, cx| {
        this.show_ssh_login_dialog(window, cx, "alice@example.com", false, None, answer_tx);
    });
    type_and_confirm(&mut ui, "/keys/id_test");

    match answer_rx.try_recv().expect("the dialog must answer") {
        LoginAnswer::KeyFile(path) => assert_eq!(path, PathBuf::from("/keys/id_test")),
        _ => panic!("the typed text must reach the key file input, ahead of Browse"),
    }
}

#[gpui_kit::test]
fn test_ssh_passphrase_types_into_its_input(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let (answer_tx, answer_rx) = mpsc::channel();

    open_dialog(&mut ui, move |this, window, cx| {
        this.show_ssh_passphrase_dialog(
            window,
            cx,
            "alice@example.com",
            Path::new("/keys/id_test"),
            Some("Wrong passphrase".to_string()),
            answer_tx,
        );
    });
    type_and_confirm(&mut ui, "unlock");

    match answer_rx.try_recv().expect("the dialog must answer") {
        PassphraseAnswer::Passphrase(passphrase) => assert_eq!(passphrase.as_str(), "unlock"),
        _ => panic!("the typed text must reach the passphrase input"),
    }
}

#[gpui_kit::test]
fn test_ssh_challenge_types_into_its_input(cx: &mut TestAppContext) {
    let mut ui = open_focused_three_line_editor(cx);
    let (answer_tx, answer_rx) = mpsc::channel();
    let challenge = SshChallenge {
        instructions: "Two-factor authentication".to_string(),
        prompt: "Code:".to_string(),
        echo: true,
    };

    open_dialog(&mut ui, move |this, window, cx| {
        this.show_ssh_challenge_dialog(window, cx, "alice@example.com", &challenge, answer_tx);
    });
    type_and_confirm(&mut ui, "123456");

    match answer_rx.try_recv().expect("the dialog must answer") {
        ChallengeAnswer::Response(response) => assert_eq!(response.as_str(), "123456"),
        ChallengeAnswer::Cancel => panic!("the typed text must reach the response input"),
    }
}

// ========== default button of the risky confirmations ==========

/// Answer the unknown SSH host dialog from the keyboard.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `keystrokes`: The space separated keys pressed once the dialog is shown
///
/// ### Returns
/// - `HostKeyDecision`: The decision sent to the SSH thread
fn answer_unknown_host(cx: &mut TestAppContext, keystrokes: &str) -> HostKeyDecision {
    let mut ui = open_focused_three_line_editor(cx);
    let (decision_tx, decision_rx) = mpsc::channel();
    open_dialog(&mut ui, move |this, window, cx| {
        let request = HostKeyRequest {
            fingerprint: "aa:bb:cc".to_string(),
            host: "example.com".to_string(),
            port: 22,
            decision_tx,
        };
        this.show_ssh_host_fingerprint_dialog(window, cx, request);
    });

    ui.press(keystrokes);

    assert!(!ui.has_dialog(), "the key press must answer the dialog");
    decision_rx.try_recv().expect("the dialog must answer")
}

#[gpui_kit::test]
fn test_enter_alone_never_trusts_an_unknown_ssh_host(cx: &mut TestAppContext) {
    assert!(matches!(
        answer_unknown_host(cx, "enter"),
        HostKeyDecision::Reject
    ));
}

#[gpui_kit::test]
fn test_an_unknown_ssh_host_is_trusted_from_its_own_button(cx: &mut TestAppContext) {
    assert!(matches!(
        answer_unknown_host(cx, "tab enter"),
        HostKeyDecision::Accept
    ));
}

#[gpui_kit::test]
fn test_enter_alone_never_reloads_over_local_edits(cx: &mut TestAppContext) {
    let dir = tempfile::TempDir::new().expect("failed to create temp dir");
    let file = dir.path().join("edited.txt");
    std::fs::write(&file, "on disk").expect("failed to write temp file");
    let mut ui = open_focused_three_line_editor(cx);
    let fulgur = ui.fulgur.clone();
    let tab_id = ui.cx.update(|_window, cx| {
        let tab = fulgur.read(cx).tabs[0].clone();
        tab.update(cx, |tab, _| {
            tab.as_editor_mut()
                .expect("expected an editor tab")
                .location = TabLocation::Local(file.clone());
            tab.id()
        })
    });

    open_dialog(&mut ui, |this, window, cx| {
        this.show_reopen_modified_file_dialog(&file, tab_id, window, cx);
    });
    ui.press("enter");

    assert!(!ui.has_dialog(), "Enter must answer the dialog");
    assert_eq!(ui.active_text(), THREE_LINES);
}
