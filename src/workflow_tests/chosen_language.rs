//! Picking a language by hand for a file whose name does not tell it.

use super::{INITIAL_MTIME, existing_file, open_through_prompt};
use crate::fulgur::languages::supported_languages::SupportedLanguage;
use crate::fulgur::ui::menus::SaveFileAs;
use crate::test_support::{UiDriver, launch_session, write_with_mtime};
use gpui_kit::TestAppContext;

/// Pick a language for the active tab in the language sheet.
///
/// ### Arguments
/// - `ui`: The driver of the window
/// - `language`: The language to pick, which must be on screen when the sheet opens
fn pick_language(ui: &mut UiDriver, language: SupportedLanguage) {
    let index = SupportedLanguage::all()
        .iter()
        .position(|candidate| *candidate == language)
        .expect("every language is listed");
    ui.click("status-language");
    ui.click(("select-language", index));
    assert_eq!(active_language(ui), language);
}

/// Read the language of the active tab.
///
/// ### Arguments
/// - `ui`: The driver of the window
///
/// ### Returns
/// - `SupportedLanguage`: The language the active tab is highlighted in
fn active_language(ui: &mut UiDriver) -> SupportedLanguage {
    let fulgur = ui.fulgur.clone();
    ui.cx
        .update(|_window, cx| fulgur.read(cx).get_current_language(cx))
}

#[gpui_kit::test]
fn test_picked_language_survives_a_reload_and_a_relaunch(
    cx: &mut TestAppContext,
    cx_relaunch: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "deploy", "echo one\n");
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);
    assert_eq!(active_language(&mut ui), SupportedLanguage::Plain);
    pick_language(&mut ui, SupportedLanguage::Bash);

    write_with_mtime(&file, "echo two\n", INITIAL_MTIME + 60);
    let fulgur = ui.fulgur.clone();
    ui.cx.update(|window, cx| {
        fulgur.update(cx, |this, cx| {
            let index = this.active_tab_index(cx).expect("expected an active tab");
            this.reload_tab_from_disk(index, window, cx);
        });
    });
    ui.cx.run_until_parked();
    assert_eq!(ui.active_text(), "echo two\n");
    assert_eq!(active_language(&mut ui), SupportedLanguage::Bash);
    cx.quit();

    let mut ui = launch_session(cx_relaunch, dir.path());
    assert_eq!(ui.active_file_path(), Some(file));
    assert_eq!(ui.active_text(), "echo two\n");
    assert_eq!(active_language(&mut ui), SupportedLanguage::Bash);
}

#[gpui_kit::test]
fn test_save_as_keeps_the_picked_language_unless_the_name_tells_another(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let file = existing_file(dir.path(), "deploy", "echo one\n");
    let folder = file.parent().expect("the file has a folder").to_path_buf();
    let mut ui = launch_session(cx, dir.path());
    open_through_prompt(&mut ui, &file);
    pick_language(&mut ui, SupportedLanguage::Bash);

    ui.press_action(&SaveFileAs);
    ui.answer_save_prompt(&folder.join("release"));
    assert_eq!(ui.active_file_path(), Some(folder.join("release")));
    assert_eq!(active_language(&mut ui), SupportedLanguage::Bash);

    ui.press_action(&SaveFileAs);
    ui.answer_save_prompt(&folder.join("release.py"));
    assert_eq!(ui.active_file_path(), Some(folder.join("release.py")));
    assert_eq!(active_language(&mut ui), SupportedLanguage::Python);
}
