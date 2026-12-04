//! Open a Markdown file with its dedicated preview, then Save As under a new name.

use super::{existing_file, open_through_prompt};
use crate::fulgur::ui::menus::SaveFileAs;
use crate::test_support::launch_session;
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn test_preview_title_follows_its_source_through_save_as(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("create temp directory");
    let draft = existing_file(dir.path(), "draft.md", "# Draft\n");
    let renamed = draft.with_file_name("final.md");
    let mut ui = launch_session(cx, dir.path());

    open_through_prompt(&mut ui, &draft);
    let titles = ui.tab_titles();
    assert!(
        titles.iter().any(|title| title == "Preview - draft.md"),
        "opening a Markdown file opens its dedicated preview: {titles:?}"
    );

    ui.press_action(&SaveFileAs);
    ui.answer_save_prompt(&renamed);
    assert_eq!(ui.active_file_path(), Some(renamed));

    let titles = ui.tab_titles();
    assert!(
        titles.iter().any(|title| title == "Preview - final.md"),
        "the preview must take the new name of its source: {titles:?}"
    );
    assert!(
        !titles.iter().any(|title| title.contains("draft.md")),
        "no tab may keep the old name: {titles:?}"
    );
}
