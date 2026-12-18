mod render;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

use crate::fulgur::{
    Fulgur,
    ui::bars::markdown_format::{MarkdownFormat, plan_markdown_edit},
    ui::components_utils::{MARKDOWN_BAR_BUTTON_SIZE, button_factory},
    ui::icons::CustomIcon,
};

use gpui_kit::component::{button::Button, input::EditorState};
use gpui_kit::{App, Context, Entity, Hsla, SharedString, Styled, WeakEntity, Window};

/// Create a markdown bar button
///
/// ### Arguments
/// - `id`: The ID of the button
/// - `tooltip`: The tooltip of the button
/// - `icon`: The icon of the button
/// - `border_color`: The color of the border
///
/// ### Returns
/// - `Button`: A markdown bar button
pub fn markdown_bar_button_factory(
    id: &'static str,
    tooltip: impl Into<SharedString>,
    icon: CustomIcon,
    border_color: Hsla,
) -> Button {
    button_factory(id, tooltip, icon, border_color)
        .h(MARKDOWN_BAR_BUTTON_SIZE)
        .w(MARKDOWN_BAR_BUTTON_SIZE)
}

/// The markdown formatting toolbar, rendered as its own entity
pub(crate) struct MarkdownToolbar {
    fulgur: WeakEntity<Fulgur>,
}

impl MarkdownToolbar {
    /// Create a new markdown toolbar view
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads the active editor from
    ///
    /// ### Returns
    /// - `MarkdownToolbar`: The new markdown toolbar view
    pub(crate) fn new(fulgur: WeakEntity<Fulgur>) -> Self {
        Self { fulgur }
    }

    /// Get the active editor's content entity from the owning window, if it accepts user edits
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<EditorState>)`: The active editor tab's editable content
    /// - `None`: If the window is gone, the active tab is not an editor, or its buffer is locked
    fn active_editable_content(&self, cx: &App) -> Option<Entity<EditorState>> {
        self.fulgur.upgrade()?.read(cx).active_editable_content(cx)
    }

    /// Surround the active editor's selection with a prefix and suffix, or insert them at the cursor
    ///
    /// ### Arguments
    /// - `prefix`: The prefix to insert or surround with
    /// - `suffix`: The suffix to insert or surround with
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn insert_or_surround(
        &mut self,
        prefix: &'static str,
        suffix: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_format(MarkdownFormat::Surround { prefix, suffix }, window, cx);
    }

    /// Apply a formatting action to the active editor's selection as a single undoable edit
    ///
    /// ### Arguments
    /// - `format`: The formatting action to apply
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn apply_format(
        &mut self,
        format: MarkdownFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(content) = self.active_editable_content(cx) {
            content.update(cx, |input_state, cx| {
                let text = input_state.text().to_string();
                let edit = plan_markdown_edit(&text, input_state.selected_range(), format);
                input_state.set_selected_range(edit.range, cx);
                input_state.replace(edit.replacement, window, cx);
                input_state.set_selected_range(edit.selection, cx);
                cx.notify();
            });
        }
    }

    /// Hide the toolbar of the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    fn close(&self, cx: &mut Context<Self>) {
        if let Some(fulgur) = self.fulgur.upgrade() {
            fulgur.update(cx, |fulgur, cx| {
                fulgur.set_markdown_toolbar_shown(false, cx);
            });
        }
    }
}

impl Fulgur {
    /// Show or hide the markdown toolbar of the active editor tab
    ///
    /// ### Arguments
    /// - `shown`: Whether the tab should show its markdown toolbar
    /// - `cx`: The application context
    pub(crate) fn set_markdown_toolbar_shown(&self, shown: bool, cx: &mut Context<Self>) {
        self.update_active_editor_tab(cx, |editor_tab, cx| {
            editor_tab.show_markdown_toolbar = shown;
            cx.notify();
        });
        cx.notify();
    }

    /// Whether the markdown toolbar should be mounted for the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: True if the active tab is editable markdown with its toolbar enabled
    pub(crate) fn markdown_toolbar_visible(&self, cx: &gpui_kit::App) -> bool {
        self.is_markdown(cx)
            && self.get_active_editor_tab(cx).is_some_and(|editor_tab| {
                editor_tab.show_markdown_toolbar && !editor_tab.blocks_user_edits()
            })
    }
}
