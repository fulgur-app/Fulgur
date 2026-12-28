//! Shared helpers for GPUI-backed tests.

use gpui_kit::App;

#[cfg(feature = "gpui-test-support")]
use crate::fulgur::{
    Fulgur, WindowInit, settings::Settings, shared_state::SharedAppState,
    window_manager::WindowManager,
};
#[cfg(feature = "gpui-test-support")]
use gpui_kit::component::WindowExt;
#[cfg(feature = "gpui-test-support")]
use gpui_kit::component::input::{EditorState, FoldRange};
#[cfg(feature = "gpui-test-support")]
use gpui_kit::{
    Action, AnyWindowHandle, AppContext, BorrowAppContext, Bounds, Context, Entity, IntoElement,
    Modifiers, MouseButton, Render, TestAppContext, VisualTestContext, Window, WindowBounds,
    WindowHandle, WindowId, WindowOptions, div, point, px, size,
};
#[cfg(feature = "gpui-test-support")]
use parking_lot::Mutex;
#[cfg(feature = "gpui-test-support")]
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

#[cfg(feature = "gpui-test-support")]
mod driver;
#[cfg(test)]
mod http_server;
#[cfg(feature = "gpui-test-support")]
mod session;

#[cfg(feature = "gpui-test-support")]
pub use driver::{UiDriver, bind_default_keys, press_action_in, press_keys_in};
#[cfg(test)]
pub(crate) use http_server::{
    ReceivedRequest, http_response, serve_requests, serve_responses, serve_slowly,
};
#[cfg(feature = "gpui-test-support")]
pub use session::{launch_session, launch_session_with};

/// Initialize GPUI Kit for a test application context.
///
/// ### Arguments
/// - `cx`: The application context to initialize
pub fn init_test_app(cx: &mut App) {
    gpui_kit::init(cx);
    // Keeps simulated input deterministic
    cx.set_reduce_motion(true);
}

/// An inert view used to host `Fulgur` when a test does not render the real UI.
#[cfg(feature = "gpui-test-support")]
pub struct EmptyView;

#[cfg(feature = "gpui-test-support")]
impl Render for EmptyView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// Window size used by every test window, large enough to lay out the full UI.
#[cfg(feature = "gpui-test-support")]
const TEST_WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);

/// Build an OS-agnostic temporary test path.
///
/// ### Arguments
/// - `file_name`: The file name to append to the platform temp directory
///
/// ### Returns
/// - `PathBuf`: A path under `std::env::temp_dir()` suitable for cross-platform tests
#[cfg(feature = "gpui-test-support")]
#[must_use]
pub fn temp_test_path(file_name: &str) -> PathBuf {
    std::env::temp_dir().join(file_name)
}

/// Write a file and pin its modification time, so tests do not depend on clock resolution.
///
/// ### Arguments
/// - `path`: The file to write
/// - `text`: The file content
/// - `unix_seconds`: The modification time to set, in seconds since the Unix epoch
///
/// ### Returns
/// - `SystemTime`: The modification time now carried by the file
///
/// ### Panics
/// - Panics if the file cannot be written or its modification time cannot be set.
#[cfg(all(test, feature = "gpui-test-support"))]
pub(crate) fn write_with_mtime(
    path: &std::path::Path,
    text: &str,
    unix_seconds: u64,
) -> std::time::SystemTime {
    std::fs::write(path, text).expect("write test file");
    let modified = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(unix_seconds);
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(modified))
        .expect("set test file mtime");
    modified
}

/// Build the default settings every test window starts from.
///
/// ### Returns
/// - `Settings`: Default settings with file watching turned off
#[cfg(feature = "gpui-test-support")]
#[must_use]
pub fn test_settings() -> Settings {
    let mut settings = Settings::new();
    settings.editor_settings.watch_files = false;
    settings
}

/// Install the application globals every `Fulgur` window depends on.
///
/// ### Arguments
/// - `cx`: The test application context
#[cfg(feature = "gpui-test-support")]
pub fn setup_test_globals(cx: &mut TestAppContext) {
    setup_test_globals_with(cx, |_| {});
}

/// Install the application globals with test specific settings.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `customize`: Applied to the default test settings before they become global
#[cfg(feature = "gpui-test-support")]
pub fn setup_test_globals_with(cx: &mut TestAppContext, customize: impl FnOnce(&mut Settings)) {
    cx.update(|cx| {
        init_test_app(cx);
        let mut settings = test_settings();
        customize(&mut settings);
        let pending_files = Arc::new(Mutex::new(Vec::new()));
        cx.set_global(SharedAppState::new(settings, pending_files, None, None));
        cx.set_global(WindowManager::new());
    });
}

/// Build the window options shared by every test window.
///
/// ### Returns
/// - `WindowOptions`: Options with fixed bounds so layout and hit testing are deterministic
#[cfg(feature = "gpui-test-support")]
fn test_window_options() -> WindowOptions {
    let (width, height) = TEST_WINDOW_SIZE;
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(width), px(height)),
        })),
        ..WindowOptions::default()
    }
}

/// Open a window through the asynchronous `App::open_window` and wait until it is open.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `options`: The options of the new window
/// - `build_root_view`: Builds the window's root view
///
/// ### Returns
/// - `WindowHandle<V>`: The handle of the opened window
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn open_test_window<V: Render + 'static>(
    cx: &mut TestAppContext,
    options: WindowOptions,
    build_root_view: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
) -> WindowHandle<V> {
    let opening = cx.update(|cx| cx.open_window(options, build_root_view));
    cx.foreground_executor()
        .block_test(opening)
        .expect("failed to open test window")
}

/// Open a window like `open_test_window` and hand back a value its builder produced.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `options`: The options of the new window
/// - `build`: Builds the window's root view, paired with the value to hand back
///
/// ### Returns
/// - `(WindowHandle<V>, T)`: The handle of the opened window and the builder's value
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn open_test_window_with<V: Render + 'static, T: 'static>(
    cx: &mut TestAppContext,
    options: WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> (Entity<V>, T) + 'static,
) -> (WindowHandle<V>, T) {
    let produced: Rc<RefCell<Option<T>>> = Rc::default();
    let slot = Rc::clone(&produced);
    let window = open_test_window(cx, options, move |window, cx| {
        let (root, value) = build(window, cx);
        *slot.borrow_mut() = Some(value);
        root
    });
    let value = produced.take().expect("the window builder ran");
    (window, value)
}

/// Create the `Fulgur` root entity for a freshly opened test window.
///
/// ### Arguments
/// - `window`: The window being opened
/// - `cx`: The application context of the window being opened
///
/// ### Returns
/// - `Entity<Fulgur>`: An empty `Fulgur` bound to this window
#[cfg(feature = "gpui-test-support")]
fn new_fulgur(window: &mut Window, cx: &mut App) -> Entity<Fulgur> {
    let window_id = window.window_handle().window_id();
    Fulgur::new(window, cx, window_id, WindowInit::Empty)
}

/// Open a window hosting `Fulgur` under an inert view, assuming globals exist.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The created Fulgur entity and its visual test context
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn open_inert_window(cx: &mut TestAppContext) -> (Entity<Fulgur>, VisualTestContext) {
    let (window, fulgur) = open_test_window_with(cx, test_window_options(), |window, cx| {
        let fulgur = new_fulgur(window, cx);
        (cx.new(|_| EmptyView), fulgur)
    });
    (fulgur, settle_window(window.into(), cx))
}

/// Open a window rendering `Fulgur` inside a `Root`, assuming globals exist.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, AnyWindowHandle, VisualTestContext)`: The Fulgur entity, its window handle
///   and the visual test context
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn open_rendered_window(
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, AnyWindowHandle, VisualTestContext) {
    let (window, fulgur) = open_test_window_with(cx, test_window_options(), |window, cx| {
        let fulgur = new_fulgur(window, cx);
        let root = cx.new(|cx| gpui_kit::component::Root::new(fulgur.clone(), window, cx));
        (root, fulgur)
    });
    let handle: AnyWindowHandle = window.into();
    (fulgur, handle, settle_window(handle, cx))
}

/// Wrap a freshly opened window in a visual test context and drain its pending effects.
///
/// ### Arguments
/// - `handle`: The handle of the window that was just opened
/// - `cx`: The test application context
///
/// ### Returns
/// - `VisualTestContext`: The visual test context of the settled window
#[cfg(feature = "gpui-test-support")]
fn settle_window(handle: AnyWindowHandle, cx: &TestAppContext) -> VisualTestContext {
    let visual_cx = VisualTestContext::from_window(handle, cx);
    visual_cx.run_until_parked();
    visual_cx
}

/// Install the test globals and open a window hosting `Fulgur` under an inert view.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The created Fulgur entity and its visual test context
#[cfg(feature = "gpui-test-support")]
pub fn setup_fulgur(cx: &mut TestAppContext) -> (Entity<Fulgur>, VisualTestContext) {
    setup_test_globals(cx);
    open_inert_window(cx)
}

/// Count the notifications currently shown in the window.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of a window mounted in a `Root`
///
/// ### Returns
/// - `usize`: The number of displayed notifications
#[cfg(feature = "gpui-test-support")]
pub fn notification_count(visual_cx: &mut VisualTestContext) -> usize {
    visual_cx.update(|window, cx| window.notifications(cx).len())
}

/// Render a frame with accessibility active and collect the actions advertised by a role's nodes.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of a rendered window
/// - `role`: The accessibility role to look for, such as `"Button"`
///
/// ### Returns
/// - `Vec<Vec<String>>`: One entry per node with that role, holding its advertised action names
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn accessible_actions_of_role(
    visual_cx: &mut VisualTestContext,
    role: &str,
) -> Vec<Vec<String>> {
    visual_cx.simulate_accessibility_activation();
    visual_cx.update(gpui_kit::test::TestWindowExt::render_frame);
    let tree_json = visual_cx
        .update(|window, _cx| window.debug_a11y_tree_json())
        .expect("accessibility must be active to read the tree");
    let tree: serde_json::Value =
        serde_json::from_str(&tree_json).expect("the accessibility tree must be valid JSON");
    tree["nodes"]
        .as_object()
        .expect("the accessibility tree must list its nodes")
        .values()
        .filter(|node| node["aria"]["role"] == role)
        .map(|node| {
            node["aria"]["on_action"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|action| action.as_str().map(str::to_owned))
                .collect()
        })
        .collect()
}

/// Install the test globals and open a window rendering `Fulgur` inside a `Root`.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, VisualTestContext)`: The created Fulgur entity and its visual test context
#[cfg(feature = "gpui-test-support")]
pub fn setup_fulgur_with_root(cx: &mut TestAppContext) -> (Entity<Fulgur>, VisualTestContext) {
    let (fulgur, _handle, visual_cx) = open_fulgur_with_root(cx);
    (fulgur, visual_cx)
}

/// Install the test globals, render `Fulgur` and hand back its window handle.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(Entity<Fulgur>, AnyWindowHandle, VisualTestContext)`: The Fulgur entity, its window handle
///   and the visual test context
#[cfg(feature = "gpui-test-support")]
pub fn open_fulgur_with_root(
    cx: &mut TestAppContext,
) -> (Entity<Fulgur>, AnyWindowHandle, VisualTestContext) {
    setup_test_globals(cx);
    open_rendered_window(cx)
}

/// Open an additional `Fulgur` window without creating a visual test context.
///
/// ### Arguments
/// - `cx`: The test application context
///
/// ### Returns
/// - `(WindowId, Entity<Fulgur>)`: The new window's id and its Fulgur entity
#[cfg(feature = "gpui-test-support")]
#[allow(clippy::missing_panics_doc)]
pub fn open_window_with_fulgur(cx: &mut TestAppContext) -> (WindowId, Entity<Fulgur>) {
    let (window, fulgur) = open_test_window_with(cx, test_window_options(), |window, cx| {
        let fulgur = new_fulgur(window, cx);
        (cx.new(|_| EmptyView), fulgur)
    });
    (window.window_id(), fulgur)
}

/// Register a window in the global `WindowManager`, as the real window opener does.
///
/// ### Arguments
/// - `cx`: The test application context
/// - `window_id`: The id of the window to register
/// - `fulgur`: The `Fulgur` entity hosted by that window
#[cfg(feature = "gpui-test-support")]
pub fn register_window_in_global_manager(
    cx: &mut TestAppContext,
    window_id: WindowId,
    fulgur: &Entity<Fulgur>,
) {
    cx.update(|cx| {
        cx.update_global::<WindowManager, _>(|manager, _| {
            manager.register(window_id, fulgur.downgrade());
        });
    });
}

/// Open a second Fulgur window and register both windows with the window manager.
///
/// ### Arguments
/// - `first`: The Fulgur entity of the already open window
/// - `cx`: The test application context
///
/// ### Returns
/// - `Entity<Fulgur>`: The Fulgur entity of the second window
#[cfg(feature = "gpui-test-support")]
pub fn open_second_registered_window(
    first: &Entity<Fulgur>,
    cx: &mut TestAppContext,
) -> Entity<Fulgur> {
    let first_window_id = first.read_with(cx, |this, _| this.window_id);
    register_window_in_global_manager(cx, first_window_id, first);
    let (second_window_id, second) = open_window_with_fulgur(cx);
    register_window_in_global_manager(cx, second_window_id, &second);
    second
}

/// Dispatch a dialog action, as a dialog's OK or Cancel button does, and let the result settle.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window showing the dialog
/// - `action`: The dialog action to dispatch
#[cfg(feature = "gpui-test-support")]
pub fn dispatch_dialog_action(visual_cx: &mut VisualTestContext, action: impl Action) {
    visual_cx.run_until_parked();
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    visual_cx.dispatch_action(action);
    visual_cx.run_until_parked();
}

/// Whether a window currently shows a dialog.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window to inspect
///
/// ### Returns
/// - `bool`: `true` when the window has an active dialog
#[cfg(feature = "gpui-test-support")]
pub fn has_active_dialog(visual_cx: &mut VisualTestContext) -> bool {
    visual_cx.update(WindowExt::has_active_dialog)
}

/// Click a button of the open dialog by its debug selector.
///
/// ### Arguments
/// - `visual_cx`: The visual test context of the window
/// - `selector`: The button's debug selector
///
/// ### Panics
/// - Panics if no button with that selector is rendered.
#[cfg(feature = "gpui-test-support")]
pub fn click_dialog_button(visual_cx: &mut VisualTestContext, selector: &'static str) {
    visual_cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = visual_cx
        .debug_bounds(selector)
        .expect("the dialog button should be rendered");
    visual_cx.simulate_click(bounds.center(), Modifiers::none());
    visual_cx.run_until_parked();
}

/// Fold the editor region spanning lines `0..=end_line` by clicking its gutter chevron.
///
/// ### Arguments
/// - `content`: The editor to fold
/// - `end_line`: The last line of the fold; lines `1..end_line` become hidden
/// - `visual_cx`: The visual test context driving the window
///
/// ### Panics
/// - Panics if the click did not fold the region, so a broken setup fails loudly.
#[cfg(feature = "gpui-test-support")]
pub fn fold_from_first_line(
    content: &Entity<EditorState>,
    end_line: usize,
    visual_cx: &mut VisualTestContext,
) {
    const CHEVRON_CENTER_LEFT_OF_TEXT: f32 = 15.0;

    visual_cx.run_until_parked();
    let chevron_center = visual_cx.update(|window, cx| {
        content.update(cx, |content, cx| {
            content.set_selected_range(0..0, cx);
            content.apply_highlighter_fold_candidates(vec![FoldRange::new(0, end_line)], cx);
        });
        window.draw(cx).clear(cx);
        let state = content.read(cx);
        let line_height = state.line_height().expect("the editor must be laid out");
        let text_origin = state
            .text_origin_offset()
            .expect("the editor must be laid out");
        let bounds = state.input_bounds();
        point(
            bounds.origin.x + text_origin - px(CHEVRON_CENTER_LEFT_OF_TEXT),
            bounds.origin.y + line_height / 2.0,
        )
    });
    visual_cx.simulate_mouse_down(chevron_center, MouseButton::Left, Modifiers::default());
    visual_cx.run_until_parked();
    let folded = visual_cx.update(|_window, cx| content.read(cx).display_map().is_folded_at(0));
    assert!(folded, "the gutter click must fold lines 0..={end_line}");
}
