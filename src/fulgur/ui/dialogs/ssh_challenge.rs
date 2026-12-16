use std::sync::mpsc::Sender;

use crate::fulgur::ui::dialogs::initial_focus::OpenAlertDialogWithFocus;
use gpui_kit::component::{
    ActiveTheme,
    button::ButtonVariant,
    dialog::{DialogButtonProps, DialogId},
    input::{Input, InputState},
    v_flex,
};
use gpui_kit::{
    AppContext, Context, Focusable, ParentElement, SharedString, Styled, Window, div, px,
};

use crate::fulgur::{
    Fulgur,
    sync::ssh::auth::ChallengeAnswer,
    ui::dialogs::ssh_password::{read_secret, send_prompt_answer},
};

/// A keyboard-interactive question sent by the SSH server.
pub struct SshChallenge {
    /// Informational text sent by the server; may be empty.
    pub instructions: String,
    /// The question, as worded by the server.
    pub prompt: String,
    /// Whether the answer may be displayed while typed.
    pub echo: bool,
}

impl Fulgur {
    /// Show the dialog answering a keyboard-interactive question, e.g. a one-time code.
    ///
    /// ### Arguments
    /// - `window`: The window to show the dialog in
    /// - `cx`: The application context
    /// - `target`: `user@host[:port]` label displayed in the title
    /// - `challenge`: The server's question
    /// - `answer_tx`: Channel receiving the response or the cancellation
    ///
    /// ### Returns
    /// - `DialogId`: The id that closes this dialog once the prompt is no longer awaited
    pub fn show_ssh_challenge_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        target: &str,
        challenge: &SshChallenge,
        answer_tx: Sender<ChallengeAnswer>,
    ) -> DialogId {
        let title: SharedString = format!("SSH login for {target}").into();
        let instructions: Option<SharedString> = Some(challenge.instructions.trim())
            .filter(|text| !text.is_empty())
            .map(|text| SharedString::from(text.to_string()));
        let prompt: SharedString = challenge.prompt.trim().to_string().into();
        let response_input = cx.new(|cx| InputState::new(window, cx).masked(!challenge.echo));
        let initial_focus = response_input.read(cx).focus_handle(cx);

        window.open_alert_dialog_with_focus(initial_focus, cx, move |modal, _window, cx| {
            let response_input_ok = response_input.clone();
            let answer_ok = answer_tx.clone();
            let answer_cancel = answer_tx.clone();

            let mut form = v_flex().w_full().gap_2();
            if let Some(instructions) = &instructions {
                form = form.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(instructions.clone()),
                );
            }
            let form = form
                .child(div().text_sm().child(prompt.clone()))
                .child(Input::new(&response_input));

            modal
                .title(div().text_size(px(16.)).child(title.clone()))
                .keyboard(true)
                .button_props(
                    DialogButtonProps::default()
                        .show_cancel(true)
                        .cancel_text("Cancel")
                        .cancel_variant(ButtonVariant::Secondary)
                        .ok_text("Submit")
                        .ok_variant(ButtonVariant::Primary),
                )
                .close_button(false)
                .child(form)
                .on_ok(move |_, window, cx| {
                    let response = read_secret(response_input_ok.read(cx).text());
                    send_prompt_answer(&answer_ok, ChallengeAnswer::Response(response), window, cx);
                    true
                })
                .on_cancel(move |_, _, _| {
                    let _ = answer_cancel.send(ChallengeAnswer::Cancel);
                    true
                })
        })
    }
}
