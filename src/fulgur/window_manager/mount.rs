use crate::fulgur::{Fulgur, WindowInit, window_manager::WindowManager};
use gpui_kit::component::Root;
use gpui_kit::{App, AppContext, BorrowAppContext, Entity, Window};

/// Build the content of a freshly opened Fulgur window and wire it into the app.
///
/// ### Arguments
/// - `window`: The window being opened
/// - `cx`: The application context of the window being opened
/// - `init`: How the new window populates its tabs
/// - `on_registered`: Runs with the new `Fulgur` once it is registered, before focus is set
///
/// ### Returns
/// - `(Entity<Fulgur>, Entity<Root>)`: The window's `Fulgur` entity and the root view to return
///   from the `open_window` builder
pub fn mount_fulgur_window(
    window: &mut Window,
    cx: &mut App,
    init: WindowInit,
    on_registered: impl FnOnce(&Entity<Fulgur>, &mut App),
) -> (Entity<Fulgur>, Entity<Root>) {
    window.set_window_title("Fulgur");
    let window_id = window.window_handle().window_id();
    let view = Fulgur::new(window, cx, window_id, init);
    cx.update_global::<WindowManager, _>(|manager, _| {
        manager.register(window_id, view.downgrade());
    });
    for weak in cx.global::<WindowManager>().get_all_windows() {
        if let Some(entity) = weak.upgrade() {
            entity.update(cx, |_, cx| cx.notify());
        }
    }
    on_registered(&view, cx);
    view.update(cx, |fulgur, cx| fulgur.focus_active_tab(window, cx));
    let root = cx.new(|cx| Root::new(view.clone(), window, cx));
    let close_target = view.clone();
    window.on_window_should_close(cx, move |window, cx| {
        close_target.update(cx, |fulgur, cx| {
            fulgur.on_window_close_requested(window, cx)
        })
    });
    (view, root)
}
