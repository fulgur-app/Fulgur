use gpui_kit::component::{
    WindowExt,
    button::ButtonVariant,
    dialog::{DialogButtonProps, DialogId},
};
use gpui_kit::{Context, ParentElement, SharedString, Styled, Window, div, px};

use crate::fulgur::{
    Fulgur,
    i18n::ts,
    sync::ssh::{
        session::{HostKeyDecision, HostKeyRequest},
        url::{EndpointPort, format_ssh_endpoint},
    },
    ui::dialogs::ssh_password::send_prompt_answer,
};

impl Fulgur {
    /// Show the SSH host key fingerprint dialog for TOFU verification.
    ///
    /// ### Arguments
    /// - `window`: The window to show the dialog in
    /// - `cx`: The application context
    /// - `request`: The host key verification request from the SSH background thread
    ///
    /// ### Returns
    /// - `DialogId`: The id that closes this dialog once the request is no longer awaited
    pub fn show_ssh_host_fingerprint_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        request: HostKeyRequest,
    ) -> DialogId {
        let endpoint =
            format_ssh_endpoint("", &request.host, request.port, EndpointPort::UnlessDefault);
        let host_label = ts!("dialog.ssh.unknown_host.host", endpoint = endpoint);
        let fingerprint_label: SharedString = request.fingerprint.into();
        let tx = request.decision_tx;

        window.open_alert_dialog(cx, move |modal, _, _| {
            let tx_ok = tx.clone();
            let tx_cancel = tx.clone();

            modal
                .title(
                    div()
                        .text_size(px(16.))
                        .child(ts!("dialog.ssh.unknown_host.title")),
                )
                .keyboard(true)
                .button_props(
                    DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text(ts!("dialog.ssh.unknown_host.reject"))
                        .cancel_variant(ButtonVariant::Secondary)
                        .ok_text(ts!("dialog.ssh.unknown_host.trust"))
                        // Anything but `Primary` opens on Reject, so a stray Enter never trusts.
                        .ok_variant(ButtonVariant::Danger),
                )
                .close_button(false)
                .child(div().text_sm().child(host_label.clone()))
                .child(
                    div()
                        .text_sm()
                        .mt_2()
                        .child(ts!("dialog.ssh.unknown_host.fingerprint")),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .mt_1()
                        .child(fingerprint_label.clone()),
                )
                .on_ok(move |_, window, cx| {
                    send_prompt_answer(&tx_ok, HostKeyDecision::Accept, window, cx);
                    true
                })
                .on_cancel(move |_, _, _| {
                    let _ = tx_cancel.send(HostKeyDecision::Reject);
                    true
                })
        })
    }
}
