use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    tab::Tab,
    ui::{self, dialogs::about::about},
};
use crate::register_action;
use gpui_kit::base::ElementExt;

/// Element id and debug selector of the container hosting the editor and preview context menu
pub(crate) const EDITOR_CONTEXT_MENU_SELECTOR: &str = "editor-context-menu";
use gpui_kit::component::{ActiveTheme, StyledExt, v_flex};
use gpui_kit::{
    Anchor, App, Context, Empty, ExternalPaths, FocusHandle, Focusable, InteractiveElement,
    IntoElement, ParentElement, Render, Styled, Window, div, px,
};

impl Focusable for Fulgur {
    /// Get the focus handle for the Fulgur instance
    ///
    /// ### Arguments
    /// - `_cx`: The application context
    ///
    /// ### Returns
    /// - `FocusHandle`: The focus handle for the Fulgur instance
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Fulgur {
    /// Render the Fulgur instance
    ///
    /// ### Arguments
    /// - `window`: The window to render the Fulgur instance in
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered Fulgur instance
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.process_pending_initial_active_tab_activation(window, cx);
        self.process_window_state_updates(window, cx);
        self.process_pending_remote_files(window, cx);
        if self.tabs.is_empty() {
            self.active_tab_id = None;
        }
        self.handle_pending_jump_to_line(window, cx);
        self.refresh_window_title(cx);
        let active_tab_index = self.active_tab_index(cx);
        let app_content = self.build_app_content_with_actions(active_tab_index, window, cx);
        self.assemble_ui_tree(app_content, cx)
    }
}

impl Fulgur {
    /// Build the main application content with all action handlers
    ///
    /// ### Arguments
    /// - `active_tab_index`: The index of the currently active tab (if any)
    /// - `window`: The window to build the content for
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The fully constructed content area with all action handlers attached
    fn build_app_content_with_actions(
        &mut self,
        active_tab_index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let mut app_content = div()
            .id("app-content")
            .key_context(ui::menus::KEY_CONTEXT_FULGUR)
            .size_full()
            .relative()
            .group("")
            .flex()
            .flex_col()
            .gap_0()
            .track_focus(&self.focus_handle);
        register_action!(app_content, cx, ui::menus::NewFile => new_tab);
        register_action!(app_content, cx, ui::menus::OpenFile => open_file);
        register_action!(app_content, cx, ui::menus::OpenPath => show_open_from_path_dialog);
        register_action!(app_content, cx, ui::menus::OpenRemote => show_open_remote_dialog);
        register_action!(app_content, cx, ui::menus::CloseAllFiles => close_all_tabs);
        register_action!(app_content, cx, ui::menus::SaveFile => save_file);
        register_action!(app_content, cx, ui::menus::SaveFileAs => save_file_as);
        register_action!(app_content, cx, ui::menus::SettingsTab => open_settings);
        register_action!(app_content, cx, ui::menus::FindInFile => find_in_file);
        register_action!(app_content, cx, ui::menus::FindAndReplace => find_and_replace);
        register_action!(app_content, cx, ui::menus::SearchNext => find_next(cx_only));
        register_action!(app_content, cx, ui::menus::SearchPrevious => find_previous(cx_only));
        register_action!(app_content, cx, ui::menus::ToggleColorPicker => toggle_color_picker);
        register_action!(app_content, cx, ui::menus::ToggleWordCount => toggle_word_count(cx_only));
        register_action!(app_content, cx, ui::menus::ToggleCommandPalette => toggle_command_palette);
        #[cfg(feature = "fps-hud")]
        register_action!(app_content, cx, ui::menus::ToggleFpsHud => toggle_fps_hud);
        register_action!(app_content, cx, ui::menus::ViewLog => open_application_log);
        register_action!(app_content, cx, ui::menus::OpenConfigFolder => open_config_folder);
        register_action!(app_content, cx, ui::menus::NextTab => on_next_tab);
        register_action!(app_content, cx, ui::menus::PreviousTab => on_previous_tab);
        register_action!(app_content, cx, ui::menus::JumpToLine => show_jump_to_line_dialog);
        register_action!(app_content, cx, ui::menus::SelectTheme => select_theme_sheet);
        register_action!(app_content, cx, ui::menus::About => call about);
        register_action!(app_content, cx, ui::tabs::tab_bar::CloseTabAction => on_close_tab_action(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::CloseTabsToLeft => on_close_tabs_to_left(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::CloseTabsToRight => on_close_tabs_to_right(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::CloseAllTabsAction => on_close_all_tabs_action(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::CloseAllOtherTabs => on_close_all_other_tabs_action(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::ShowInFileManager => on_show_in_file_manager(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::CopyPath => on_copy_path(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::DuplicateTab => on_duplicate_tab(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::SetTabColor => on_set_tab_color(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::RenameTab => on_rename_tab(&action));
        register_action!(app_content, cx, ui::tabs::tab_bar::FoldTab => on_fold_tab(&action));
        register_action!(app_content, cx, ui::menus::FoldAll => on_fold_all(&action));
        register_action!(app_content, cx, ui::menus::UnfoldAll => on_unfold_all(&action));
        register_action!(app_content, cx, ui::menus::ToggleFold => on_toggle_fold(&action));
        register_action!(app_content, cx, ui::menus::FoldAtLevel => on_fold_at_level(&action));
        register_action!(app_content, cx, ui::menus::AddNextOccurrence => on_add_next_occurrence(&action));
        register_action!(app_content, cx, ui::menus::SelectAllOccurrences => on_select_all_occurrences(&action));
        register_action!(app_content, cx, ui::menus::SplitSelectionIntoLines => on_split_selection_into_lines(&action));
        register_action!(app_content, cx, ui::menus::CleanWhitespace => on_clean_whitespace(&action));
        register_action!(app_content, cx, ui::menus::OpenRecentFile => do_open_recent_file(.0));
        register_action!(app_content, cx, ui::menus::CheckForUpdates => check_for_updates);
        register_action!(app_content, cx, ui::menus::GetTheme => call_no_args ui::tabs::tab_bar::open_theme_repository);
        register_action!(app_content, cx, ui::menus::NewWindow => open_new_window(cx_only));
        register_action!(app_content, cx, ui::menus::ClearRecentFiles => clear_recent_files(cx_only));
        register_action!(app_content, cx, ui::menus::CloseFile => close_active_tab);
        register_action!(app_content, cx, ui::menus::PrintFile => print_file);
        register_action!(app_content, cx, ui::menus::DockActivateTab => handle_dock_activate_tab(&action));
        register_action!(app_content, cx, ui::menus::DockActivateTabById => handle_dock_activate_tab_by_id(&action));
        app_content =
            app_content.on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.handle_external_paths_drop(paths, window, cx);
            }));
        let active_search_bar = self.active_search_bar(cx);
        let search_bar_visible = self.active_search_bar_visible(cx);
        let bar_owner = self.active_tab_id.map_or(0, |tab_id| tab_id.0);
        let markdown_toolbar_visible = self.markdown_toolbar_visible(cx);
        let csv_toolbar_visible = self.csv_toolbar_visible(cx);
        let active_color_picker_bar = self.active_color_picker_bar(cx);
        let color_picker_bar_visible = self.active_color_picker_bar_visible(cx);
        // In the unified macOS layout the title bar hosts the tab bar, and it has to live
        // inside `app-content`: tab context menu actions are dispatched along the focused
        // node's ancestor chain, and every `register_action!` above sits on this element.
        let unified_title_bar = self.settings.app_settings.uses_unified_title_bar();
        app_content = app_content
            .children(unified_title_bar.then(|| self.title_bar.clone()))
            .children((!unified_title_bar).then(|| self.tab_bar.clone()))
            .children(Self::render_session_persistence_warning(cx))
            .child(
                v_flex()
                    .debug_selector(|| "content-area".into())
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .bg(cx.theme().background)
                    .child(self.render_content_area(active_tab_index, window, cx)),
            )
            .children(ui::motion::revealed_bar(
                "markdown-toolbar-reveal",
                markdown_toolbar_visible,
                || self.markdown_toolbar.clone().into_any_element(),
                window,
                cx,
            ))
            .children(ui::motion::revealed_bar(
                "csv-toolbar-reveal",
                csv_toolbar_visible,
                || self.csv_toolbar.clone().into_any_element(),
                window,
                cx,
            ))
            .children(ui::motion::revealed_owned_bar(
                "search-bar-reveal",
                bar_owner,
                search_bar_visible,
                || match active_search_bar {
                    Some(bar) => bar.into_any_element(),
                    None => Empty.into_any_element(),
                },
                window,
                cx,
            ))
            .children(ui::motion::revealed_owned_bar(
                "color-picker-bar-reveal",
                bar_owner,
                color_picker_bar_visible,
                || match active_color_picker_bar {
                    Some(bar) => bar.into_any_element(),
                    None => Empty.into_any_element(),
                },
                window,
                cx,
            ));
        if let Some(Tab::Editor(_)) = self.active_tab(cx) {
            app_content = app_content.child(self.status_bar.clone());
        }
        app_content = app_content.child(Self::render_external_file_drop_overlay(window, cx));
        #[cfg(feature = "fps-hud")]
        {
            app_content = app_content.children(self.render_fps_hud(window, cx));
        }
        app_content
    }

    /// Render a persistent warning while session state is not being saved durably.
    ///
    /// ### Arguments
    /// - `cx`: The application context used to read shared storage state and theme colors
    ///
    /// ### Returns
    /// - `Some(impl IntoElement)`: A warning banner describing the storage failure
    /// - `None`: Session state is being written to durable storage
    fn render_session_persistence_warning(cx: &App) -> Option<impl IntoElement + use<>> {
        let state_writer = &Self::shared_state(cx).state_writer;
        let message = match state_writer.persistence_error() {
            Some(error) => {
                ts!("notification.state.recovery_unavailable", error = error).to_string()
            }
            None => state_writer.write_failure()?,
        };
        Some(
            div()
                .id("session-persistence-warning")
                .debug_selector(|| "session-persistence-warning".to_string())
                .w_full()
                .flex_none()
                .px_3()
                .py_2()
                .bg(cx.theme().warning)
                .text_color(cx.theme().warning_foreground)
                .text_sm()
                .child(message),
        )
    }

    /// Assemble the final UI tree around the main content
    ///
    /// Sheets, dialogs and notifications are not added here: the window's `Root`
    /// hosts those layers itself once `gpui_kit::init` has run.
    ///
    /// ### Arguments
    /// - `app_content`: The main content area (from `build_app_content_with_actions()`)
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The complete UI tree ready to be rendered
    fn assemble_ui_tree(
        &self,
        app_content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Create root layout: TitleBar OUTSIDE of focus-tracked content, kept for the
        // classic layout. The unified layout inverts this and nests the title bar inside
        // `app-content`, because tab context menu actions dispatch along the focused node's
        // ancestor chain and every `register_action!` sits on `app-content`.
        let root_content = v_flex()
            .size_full()
            .children(
                (!self.settings.app_settings.uses_unified_title_bar())
                    .then(|| self.title_bar.clone()),
            )
            .child(app_content);
        let mut root = div()
            .size_full()
            .bg(ui::window_blur::window_fill(cx))
            .child(root_content);
        if let Some((position, menu)) = self
            .editor_context_menu
            .as_ref()
            .map(|(pos, menu)| (*pos, menu.clone()))
        {
            root = root.child(
                gpui_kit::deferred(
                    gpui_kit::anchored()
                        .position(position)
                        .snap_to_window_with_margin(px(8.))
                        .anchor(Anchor::TopLeft)
                        .child(
                            div()
                                .debug_selector(|| EDITOR_CONTEXT_MENU_SELECTOR.into())
                                .font_family(cx.theme().font_family.clone())
                                .cursor_default()
                                .child(menu)
                                .keep_text_selection(EDITOR_CONTEXT_MENU_SELECTOR),
                        ),
                )
                .with_priority(1),
            );
        }
        root
    }

    /// Activate the initially restored tab after the first render pass.
    ///
    /// The first render builds the window's `Root` layers. Startup flows that can open
    /// dialogs (like remote password prompts triggered by `set_active_tab`) must wait
    /// until that initial render has completed.
    ///
    /// ### Arguments
    /// - `window`: The window context
    /// - `cx`: The application context
    fn process_pending_initial_active_tab_activation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.has_rendered_once {
            self.has_rendered_once = true;
            if self.pending_initial_active_tab.is_some() {
                cx.notify();
            }
            return;
        }

        // Re-activate whichever tab is active now rather than the restored one: a file
        // opened from the command line may have become active since the restore.
        if let Some(restored_tab_id) = self.pending_initial_active_tab.take()
            && let Some(index) = self
                .tab_index_of(self.active_tab_id.unwrap_or(restored_tab_id), cx)
                .or_else(|| self.tab_index_of(restored_tab_id, cx))
        {
            self.set_active_tab(index, window, cx);
        }
    }

    /// Refresh the window title from the active tab's title
    ///
    /// ### Arguments
    /// - `cx`: The application context
    fn refresh_window_title(&self, cx: &mut Context<Self>) {
        let title = self.active_tab(cx).map(|tab| tab.title(cx));
        if let Some(title) = title {
            self.set_title(Some(title), cx);
        }
    }

    /// Render a visual overlay while external files are being dragged over the window.
    ///
    /// ### Arguments
    /// - `window`: The window being rendered
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The rendered overlay
    fn render_external_file_drop_overlay(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dragging = cx.has_active_drag();
        let fade = ui::motion::presence(
            "external-file-drop-overlay-fade",
            dragging,
            ui::motion::affordance(),
            window,
            cx,
        );
        div()
            .id("external-file-drop-overlay")
            .invisible()
            .opacity(fade.progress)
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .left_0()
            .flex()
            .justify_center()
            .items_center()
            .border_2()
            .border_dashed()
            .border_color(cx.theme().primary.opacity(0.7))
            .bg(cx.theme().muted.opacity(0.4))
            .on_drag_move::<ExternalPaths>(|_, _, _| {})
            .group_drag_over::<ExternalPaths>("", gpui_kit::Styled::visible)
            .child(
                div()
                    .px_4()
                    .py_2()
                    .rounded_sm()
                    .text_color(cx.theme().primary)
                    .font_bold()
                    .child(ts!("content_area.drop_files_to_open")),
            )
    }
}
