use fulgur::fulgur;
use gpui_kit::component::notification::NotificationType;

/// Report a window that could not be opened, to the log and to the user
///
/// ### Arguments
/// - `window_index`: The index of the window that failed to open.
/// - `restoring`: Whether the window was being restored from the saved session.
/// - `error`: The failure returned by `create_window`.
/// - `cx`: The application context, used to queue the user notification.
pub(crate) fn report_window_creation_failure(
    window_index: usize,
    restoring: bool,
    error: &anyhow::Error,
    cx: &mut gpui_kit::AsyncApp,
) {
    let message = if restoring {
        log::error!("Failed to restore window {window_index}: {error}");
        format!(
            "Window {} could not be restored, its tabs are lost: {error}",
            window_index + 1
        )
    } else {
        log::error!("Failed to create the initial window: {error}");
        format!("The window could not be opened: {error}")
    };
    cx.update(|cx| {
        cx.global::<fulgur::shared_state::SharedAppState>().notify(
            fulgur::shared_state::AppNotification::background(NotificationType::Error, message),
        );
    });
}

/// Create a new window, then deliver the files queued from outside the app
///
/// ### Arguments
/// - `cx`: The application context
/// - `window_index`: The index of the window to create, and of the saved state it restores
/// - `saved_bounds`: Previously loaded window bounds for this window, if any
///
/// ### Errors
/// - Returns an `anyhow::Error` if the window cannot be opened or activated.
///
/// ### Returns
/// - `Ok(())`: The window is open and the queued files were handed to a window
/// - `Err(E)`: The window could not be opened or activated
pub(crate) async fn create_window(
    cx: &mut gpui_kit::AsyncApp,
    window_index: usize,
    saved_bounds: Option<&fulgur::state::SerializedWindowBounds>,
) -> anyhow::Result<()> {
    let placement = saved_bounds.map(|saved| cx.update(|cx| saved.restore_placement(cx)));
    fulgur::window_manager::open_registered_window(
        fulgur::WindowInit::Restore(window_index),
        placement,
        |_, _| {},
        cx,
    )
    .await?;
    // Files can only open once the window's `Root` is mounted: a file that is already
    // open with unsaved changes prompts through a dialog, which the `Root` hosts.
    cx.update(fulgur::Fulgur::deliver_external_open_requests);
    Ok(())
}
