use super::super::notices::notice_file_name;
use crate::fulgur::Fulgur;
use crate::fulgur::i18n::ts;
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{Context, Window};
use std::path::Path;

impl Fulgur {
    /// Show notification when file is reloaded
    ///
    /// ### Arguments
    /// - `path`: The path to the file that was reloaded
    /// - `window`: The window to show the notification in
    /// - `cx`: The application context
    pub(crate) fn show_notification_file_reloaded(
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = ts!(
            "notification.file.updated_externally",
            name = notice_file_name(path)
        );
        window.push_notification((NotificationType::Info, message), cx);
    }

    /// Show notification when file is deleted
    ///
    /// ### Arguments
    /// - `path`: The path to the file that was deleted
    /// - `window`: The window to show the notification in
    /// - `cx`: The application context
    pub(crate) fn show_notification_file_deleted(
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = ts!(
            "notification.file.deleted_externally",
            name = notice_file_name(path)
        );
        window.push_notification((NotificationType::Warning, message), cx);
    }

    /// Show notification when file is renamed
    ///
    /// ### Arguments
    /// - `from`: The path to the file that was renamed from
    /// - `to`: The path to the file that was renamed to
    /// - `window`: The window to show the notification in
    /// - `cx`: The application context
    pub(crate) fn show_notification_file_renamed(
        from: &Path,
        to: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let message = ts!(
            "notification.file.renamed",
            from = notice_file_name(from),
            to = notice_file_name(to)
        );
        window.push_notification((NotificationType::Info, message), cx);
    }
}
