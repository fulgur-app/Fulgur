use super::startup_snapshot;
use crate::fulgur::{
    Fulgur,
    shared_state::SharedAppState,
    state::persistence::{TabContent, TabState},
    tab::TabId,
    ui::components_utils::UNTITLED,
};
use crate::test_support::setup_fulgur_with_root as setup_fulgur;
use gpui_kit::TestAppContext;

/// Build a persisted untitled tab holding `content`
///
/// ### Arguments
/// - `tab_id`: The persisted tab identifier
/// - `content`: The recovered buffer text
///
/// ### Returns
/// - `TabState`: The persisted untitled tab
fn untitled_tab(tab_id: u64, content: &str) -> TabState {
    TabState {
        tab_id,
        title: UNTITLED.to_string(),
        file_path: None,
        content: Some(TabContent::from(content)),
        last_saved: None,
        remote: None,
        log_view: false,
        color_tag: None,
        share: None,
        encoding: None,
        lossy_decode: false,
        line_ending: None,
        language_override: None,
        soft_wrap_override: None,
    }
}

/// Restore `tabs` into a fresh window with the startup tab setting set to `enabled`
///
/// ### Arguments
/// - `cx`: The test application context
/// - `tabs`: The persisted tabs of the only restored window
/// - `enabled`: The value of `new_tab_on_startup` during the restore
///
/// ### Returns
/// - `(Vec<TabId>, Option<TabId>)`: The window's tab ids in order and its active tab id
fn restore_tabs(
    cx: &mut TestAppContext,
    tabs: Vec<TabState>,
    enabled: bool,
) -> (Vec<TabId>, Option<TabId>) {
    let mut state = startup_snapshot(tabs[0].clone());
    state.windows[0].tabs = tabs;
    let (fulgur, mut visual_cx) = setup_fulgur(cx);
    visual_cx.update(|window, cx| {
        *cx.global::<SharedAppState>().restore_state.borrow_mut() =
            state.windows.into_iter().map(Some).collect();
        fulgur.update(cx, |this: &mut Fulgur, cx| {
            this.settings.app_settings.persist_unsaved_buffers = true;
            this.settings.app_settings.new_tab_on_startup = enabled;
            this.load_state(window, cx, 0);
        });
    });
    fulgur.read_with(&visual_cx, |this, cx| {
        (
            this.tabs.iter().map(|tab| tab.read(cx).id()).collect(),
            this.active_tab_id,
        )
    })
}

#[gpui_kit::test]
fn startup_tab_is_appended_after_restored_tabs_and_selected(cx: &mut TestAppContext) {
    let (tab_ids, active) = restore_tabs(
        cx,
        vec![untitled_tab(10, "first"), untitled_tab(11, "second")],
        true,
    );

    assert_eq!(
        tab_ids.len(),
        3,
        "one new tab must follow the restored ones"
    );
    assert_eq!(&tab_ids[..2], &[TabId(10), TabId(11)]);
    assert_eq!(active, Some(tab_ids[2]), "the new tab must be selected");
}

#[gpui_kit::test]
fn startup_tab_reuses_a_trailing_blank_tab(cx: &mut TestAppContext) {
    let (tab_ids, active) = restore_tabs(
        cx,
        vec![untitled_tab(10, "first"), untitled_tab(11, "  \n")],
        true,
    );

    assert_eq!(
        tab_ids,
        vec![TabId(10), TabId(11)],
        "a blank last tab must be reused instead of piling up empty tabs"
    );
    assert_eq!(active, Some(TabId(11)));
}

#[gpui_kit::test]
fn startup_tab_is_not_added_when_the_setting_is_off(cx: &mut TestAppContext) {
    let (tab_ids, active) = restore_tabs(
        cx,
        vec![untitled_tab(10, "first"), untitled_tab(11, "second")],
        false,
    );

    assert_eq!(tab_ids, vec![TabId(10), TabId(11)]);
    assert_eq!(active, Some(TabId(10)), "the saved active tab must be kept");
}
