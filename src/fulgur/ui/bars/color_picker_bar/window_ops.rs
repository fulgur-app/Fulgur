//! The window side of the per-tab color picker bars: toggling, visibility and event routing.

use super::{ColorPickerBar, ColorPickerBarEvent};
use crate::fulgur::{
    Fulgur,
    tab::TabId,
    ui::{bars::owned_bar::OwnedBar, tabs::editor_tab::EditorTab},
};
use gpui_kit::{App, AppContext, Context, Entity, Window};

impl Fulgur {
    /// Get the color picker bar of the active tab
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<ColorPickerBar>)`: The bar of the active editor tab, shown or not
    /// - `None`: If the active tab is not an editor tab or never opened its bar
    #[must_use]
    pub(crate) fn active_color_picker_bar(&self, cx: &App) -> Option<Entity<ColorPickerBar>> {
        self.get_active_editor_tab(cx)?
            .color_picker_bar
            .as_ref()
            .map(|tab_bar| tab_bar.bar.clone())
    }

    /// Whether the active tab can show a color picker bar
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the active tab shows a text the user can edit
    #[must_use]
    pub(crate) fn color_picker_available(&self, cx: &App) -> bool {
        self.get_active_editor_tab(cx)
            .is_some_and(EditorTab::shows_editable_text)
    }

    /// Whether the active tab currently shows its color picker bar
    ///
    /// ### Description
    /// A bar left open on a tab whose text stops being editable (log view, CSV table) is
    /// only hidden: it comes back with the editable text.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `bool`: `true` when the active tab has an open bar and shows an editable text
    #[must_use]
    pub(crate) fn active_color_picker_bar_visible(&self, cx: &App) -> bool {
        self.color_picker_available(cx)
            && self
                .active_color_picker_bar(cx)
                .is_some_and(|bar| bar.read(cx).is_visible())
    }

    /// Get the color picker bar of an editor tab, creating it on first use
    ///
    /// ### Arguments
    /// - `tab_id`: The tab whose bar is needed
    /// - `window`: The window holding the tab
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<ColorPickerBar>)`: The tab's bar
    /// - `None`: If no editor tab has this identifier
    pub(crate) fn ensure_color_picker_bar(
        &mut self,
        tab_id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<ColorPickerBar>> {
        let editor_tab = self.editor_tab(tab_id, cx)?;
        if let Some(tab_bar) = &editor_tab.color_picker_bar {
            return Some(tab_bar.bar.clone());
        }
        let editor = editor_tab.content.downgrade();
        let bar = cx.new(|cx| ColorPickerBar::new(editor, window, cx));
        let events = cx.subscribe_in(
            &bar,
            window,
            |this: &mut Self, bar, event: &ColorPickerBarEvent, window, cx| {
                this.on_color_picker_bar_event(bar, *event, window, cx);
            },
        );
        let tab_bar = OwnedBar::new(bar.clone(), events);
        self.update_editor_tab(tab_id, cx, |editor_tab, _| {
            editor_tab.color_picker_bar = Some(tab_bar);
        });
        Some(bar)
    }

    /// Toggle the color picker bar of the active tab, if its text can be edited
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub fn toggle_color_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.color_picker_available(cx)
            && let Some(tab_id) = self.active_tab_id
            && let Some(bar) = self.ensure_color_picker_bar(tab_id, window, cx)
        {
            bar.update(cx, ColorPickerBar::toggle);
            cx.notify();
        }
    }

    /// Move the focus to the active tab's content if its color picker bar holds it
    ///
    /// Called when the bar is about to be hidden with its tab still active, since an
    /// unmounted input keeping the focus would swallow the window's shortcuts.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn take_focus_from_color_picker_bar(&self, window: &mut Window, cx: &mut App) {
        if self
            .active_color_picker_bar(cx)
            .is_some_and(|bar| bar.read(cx).has_input_focus(window, cx))
        {
            self.focus_active_tab(window, cx);
        }
    }

    /// Dispatch a color picker bar event to the matching window-level handler
    ///
    /// ### Arguments
    /// - `bar`: The bar that emitted the event
    /// - `event`: The color picker bar event to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn on_color_picker_bar_event(
        &mut self,
        bar: &Entity<ColorPickerBar>,
        event: ColorPickerBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ColorPickerBarEvent::Closed => {
                if self.active_color_picker_bar(cx).as_ref() == Some(bar) {
                    self.focus_active_tab(window, cx);
                }
                cx.notify();
            }
            ColorPickerBarEvent::ToggleHighlightColors => {
                self.settings.editor_settings.highlight_colors =
                    !self.settings.editor_settings.highlight_colors;
                let _ = self.update_and_propagate_settings(cx);
            }
        }
    }
}
