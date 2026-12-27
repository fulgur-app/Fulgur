use gpui_kit::component::{
    ActiveTheme, IndexPath, Sizable, Size,
    group_box::GroupBoxVariant,
    select::{SearchableVec, SelectState},
    setting::{SettingPage, Settings as SettingsComponent, SettingsState},
    v_flex,
};
use gpui_kit::{
    App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::fulgur::{Fulgur, i18n::ts, ui::tabs::tab::TabId};

mod application_page;
mod editor_page;
#[cfg(all(test, feature = "gpui-test-support"))]
mod interaction_tests;
mod themes_page;

#[derive(Clone)]
pub struct SettingsTab {
    pub id: TabId,
    pub font_family_select: Entity<SelectState<SearchableVec<SharedString>>>,
    /// Selected page, marked group and search of the settings, kept for the tab's lifetime so
    /// they survive the settings element unmounting while another tab is active
    pub state: Entity<SettingsState>,
}

impl SettingsTab {
    /// Create a new settings tab
    ///
    /// ### Arguments
    /// - `id`: The ID of the settings tab
    /// - `current_font`: The currently selected font family
    /// - `window`: The window
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Self`: The settings tab
    pub fn new(id: TabId, current_font: &str, window: &mut Window, cx: &mut App) -> Self {
        let font_family_select = Self::build_font_select(current_font, window, cx);
        let state = cx.new(|cx| SettingsState::new(window, cx));
        Self {
            id,
            font_family_select,
            state,
        }
    }

    /// Get the settings tab title, in the active user interface language
    ///
    /// ### Returns
    /// - `SharedString`: The title shown in the tab bar and the window title
    #[must_use]
    pub fn title() -> SharedString {
        ts!("settings.tab_title")
    }

    /// Scroll the page on display back to the group the sidebar marks
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub fn reveal_selected_group(&self, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            let selected_index = state.selected_index();
            if selected_index.group_ix.is_some() {
                state.set_selected_index(selected_index, cx);
            }
        });
    }

    /// Build the font family select entity populated with all system fonts.
    ///
    /// ### Arguments
    /// - `current_font`: The currently selected font family used to set the initial selection
    /// - `window`: The window
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Entity<SelectState<SearchableVec<SharedString>>>`: The font family select state
    pub fn build_font_select(
        current_font: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<SelectState<SearchableVec<SharedString>>> {
        let mut system_fonts: Vec<SharedString> = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .map(SharedString::from)
            .collect();
        system_fonts.sort();
        system_fonts.dedup();
        let selected_index = system_fonts
            .iter()
            .position(|f| f.as_ref() == current_font)
            .map(|ix| IndexPath::default().row(ix));
        cx.new(|cx| {
            SelectState::new(SearchableVec::new(system_fonts), selected_index, window, cx)
                .searchable(true)
        })
    }
}

impl Fulgur {
    /// Create settings pages using the Settings component
    ///
    /// ### Arguments
    /// - `font_family_select`: The font family selector of the settings tab
    /// - `cx`: The context
    ///
    /// ### Returns
    /// - `Vec<SettingPage>`: The settings pages
    fn create_settings_pages(
        &self,
        font_family_select: Entity<SelectState<SearchableVec<SharedString>>>,
        cx: &mut Context<Self>,
    ) -> Vec<SettingPage> {
        let entity = cx.entity();
        let mut pages = vec![
            editor_page::create_editor_page(&entity, font_family_select),
            application_page::create_application_page(
                &entity,
                self.settings.app_settings.window_blur,
            ),
        ];
        let themes = Fulgur::shared_state(cx).themes.clone();
        if let Some(ref themes) = themes {
            pages.push(Self::create_themes_page(themes));
        }
        pages
    }

    /// Render the settings
    ///
    /// ### Arguments
    /// - `settings_tab`: The settings tab to render
    /// - `window`: The window
    /// - `cx`: The context
    ///
    /// ### Returns
    /// - `impl IntoElement`: The settings UI
    pub fn render_settings(
        &self,
        settings_tab: &SettingsTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const MAX_WIDTH: f32 = 1400.0;
        let show_side_borders = window.viewport_size().width >= px(MAX_WIDTH);
        div()
            .id("settings-scroll-container")
            .size_full()
            .overflow_x_scroll()
            .child(
                v_flex()
                    //.w(px(980.0))
                    .h_full()
                    .mx_auto()
                    .max_w(px(MAX_WIDTH))
                    .min_w(px(980.0))
                    .text_color(cx.theme().foreground)
                    .text_size(px(12.0))
                    .when(show_side_borders, |el: gpui_kit::Div| {
                        el.border_l_1().border_r_1().border_color(cx.theme().border)
                    })
                    .child(
                        SettingsComponent::new("fulgur-settings")
                            .state(&settings_tab.state)
                            .with_size(Size::Medium)
                            .with_group_variant(GroupBoxVariant::Outline)
                            .pages(self.create_settings_pages(
                                settings_tab.font_family_select.clone(),
                                cx,
                            )),
                    ),
            )
    }

    /// Clear the recent files
    ///
    /// ### Arguments
    /// - `cx`: The context
    pub fn clear_recent_files(&mut self, cx: &mut Context<Self>) {
        self.settings.recent_files.clear();
        if let Err(e) = self.update_and_propagate_settings(cx) {
            log::error!("Failed to save settings: {e}");
        }
    }
}
