use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    editor_tab::{
        EditorTab, MAX_SELECTIONS, SelectionCommand, SelectionOutcome, apply_selection_command,
    },
    ui::menus::{AddNextOccurrence, SelectAllOccurrences, SplitSelectionIntoLines},
};
use gpui_kit::component::{WindowExt, notification::NotificationType};
use gpui_kit::{Context, Window};

impl Fulgur {
    /// Apply a selection command to the active tab's editor.
    ///
    /// ### Arguments
    /// - `command`: The selection command to apply
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn select_in_active_tab(
        &mut self,
        command: SelectionCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(content) = self
            .get_active_editor_tab(cx)
            .and_then(EditorTab::selectable_content)
        else {
            return;
        };
        let outcome = content.update(cx, |state, cx| apply_selection_command(state, command, cx));
        if let SelectionOutcome::Capped { total } = outcome {
            let message = ts!(
                "notification.multi_selection_capped",
                max = MAX_SELECTIONS,
                total = total
            );
            window.push_notification((NotificationType::Warning, message), cx);
        }
    }

    /// Handle the Add Next Occurrence action on the active editor.
    ///
    /// ### Arguments
    /// - `_`: The action to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn on_add_next_occurrence(
        &mut self,
        _: &AddNextOccurrence,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_in_active_tab(SelectionCommand::AddNextOccurrence, window, cx);
    }

    /// Handle the Select All Occurrences action on the active editor.
    ///
    /// ### Arguments
    /// - `_`: The action to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn on_select_all_occurrences(
        &mut self,
        _: &SelectAllOccurrences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_in_active_tab(SelectionCommand::SelectAllOccurrences, window, cx);
    }

    /// Handle the Split Selection into Lines action on the active editor.
    ///
    /// ### Arguments
    /// - `_`: The action to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn on_split_selection_into_lines(
        &mut self,
        _: &SplitSelectionIntoLines,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_in_active_tab(SelectionCommand::SplitIntoLines, window, cx);
    }
}
