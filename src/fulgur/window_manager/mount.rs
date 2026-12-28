use crate::fulgur::{Fulgur, WindowInit, window_manager::WindowManager};
use gpui_kit::component::Root;
use gpui_kit::{
    App, AppContext, BorrowAppContext, DisplayId, Entity, Styled, Window, WindowBounds,
    WindowOptions, transparent_black,
};

/// Build the options every Fulgur window opens with, restored or opened at runtime.
///
/// ### Arguments
/// - `placement`: The bounds and display of a restored window; `None` lets the platform
///   place a new window
///
/// ### Returns
/// - `WindowOptions`: The window options, including the Linux `app_id` and client decorations
#[must_use]
pub fn fulgur_window_options(
    placement: Option<(WindowBounds, Option<DisplayId>)>,
) -> WindowOptions {
    let (window_bounds, display_id) = match placement {
        Some((bounds, display_id)) => (Some(bounds), display_id),
        None => (None, None),
    };
    WindowOptions {
        window_bounds,
        display_id,
        #[cfg(target_os = "linux")]
        app_id: Some(crate::fulgur::utils::portable::window_app_id().to_string()),
        #[cfg(target_os = "linux")]
        window_decorations: Some(gpui_kit::WindowDecorations::Client),
        ..gpui_kit::component::TitleBar::window_options()
    }
}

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
    // `Fulgur` paints the window fill itself: an opaque one here would hide a frosted window.
    let root = cx.new(|cx| Root::new(view.clone(), window, cx).bg(transparent_black()));
    let close_target = view.clone();
    window.on_window_should_close(cx, move |window, cx| {
        close_target.update(cx, |fulgur, cx| {
            fulgur.on_window_close_requested(window, cx)
        })
    });
    (view, root)
}

#[cfg(test)]
mod tests {
    use super::fulgur_window_options;
    use gpui_kit::{Bounds, DisplayId, WindowBounds, point, px, size};

    #[test]
    fn test_runtime_and_restored_windows_share_options_apart_from_placement() {
        let bounds = WindowBounds::Windowed(Bounds::new(
            point(px(10.0), px(20.0)),
            size(px(800.0), px(600.0)),
        ));
        let display_id = DisplayId::new(1);

        let runtime = fulgur_window_options(None);
        let mut restored = fulgur_window_options(Some((bounds, Some(display_id))));

        assert_eq!(restored.window_bounds, Some(bounds));
        assert_eq!(restored.display_id, Some(display_id));
        assert_eq!(runtime.window_bounds, None);
        assert_eq!(runtime.display_id, None);
        restored.window_bounds = None;
        restored.display_id = None;
        assert_eq!(format!("{runtime:?}"), format!("{restored:?}"));
        #[cfg(target_os = "linux")]
        assert_eq!(
            runtime.app_id.as_deref(),
            Some(crate::fulgur::utils::portable::window_app_id()),
            "runtime windows must carry the Linux app id"
        );
    }
}
