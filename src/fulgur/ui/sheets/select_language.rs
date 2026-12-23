use gpui_kit::component::{ActiveTheme, Placement, WindowExt, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    App, Context, Div, Element, Entity, InteractiveElement, ParentElement,
    StatefulInteractiveElement, Styled, TestSupportExt, Window, div, px,
};

use crate::fulgur::i18n::ts;
use crate::fulgur::{
    Fulgur,
    languages::supported_languages::{SupportedLanguage, pretty_name},
};

/// Create a select language item
///
/// ### Parameters:
/// - `entity`: The Fulgur entity handle.
/// - `language`: The language to create the item for.
/// - `index`: The position of the language in the list, used as the element id.
/// - `is_current_language`: Whether the language is the current language.
/// - `cx`: The application context.
///
/// ### Returns:
/// `Div`: Represents a select language item.
fn make_select_language_item(
    entity: Entity<Fulgur>,
    language: SupportedLanguage,
    index: usize,
    is_current_language: bool,
    cx: &App,
) -> impl Element {
    let pretty_name = pretty_name(&language);
    h_flex()
        .id(("select-language", index))
        .test_support()
        .justify_between()
        .my_2()
        .cursor_pointer()
        .border_1()
        .border_color(cx.theme().border)
        .child(div().p_2().text_sm().child(pretty_name))
        .when(is_current_language, |this| this.bg(cx.theme().muted))
        .hover(|this| this.bg(cx.theme().muted))
        .on_click(move |_event, window, cx| {
            entity.update(cx, |this, cx| {
                this.switch_active_tab_language(language, window, cx);
                window.close_sheet(cx);
            });
        })
}

/// Check if the given language is the current language.
///
/// ### Parameters:
/// - `language`: The language to check.
/// - `current_language`: The current language.
///
/// ### Returns:
/// `true` if the given language is the current language, otherwise `false`.
fn is_current_language(
    language: SupportedLanguage,
    current_language: Option<SupportedLanguage>,
) -> bool {
    current_language == Some(language)
}

/// Create a select language list.
///
/// ### Parameters:
/// - `entity`: The Fulgur entity handle.
/// - `current_language`: The current language.
/// - `cx`: The application context.
///
/// ### Returns:
/// `Div`: Represents a select language list.
fn make_select_language_list(
    entity: Entity<Fulgur>,
    current_language: Option<SupportedLanguage>,
    cx: &App,
) -> Div {
    div().gap_2().children(
        SupportedLanguage::all()
            .iter()
            .copied()
            .enumerate()
            .map(move |(index, language)| {
                make_select_language_item(
                    entity.clone(),
                    language,
                    index,
                    is_current_language(language, current_language),
                    cx,
                )
            })
            .collect::<Vec<_>>(),
    )
}

impl Fulgur {
    /// Get the language that should be highlighted as current in the select-language sheet.
    ///
    /// ### Parameters:
    /// - `cx`: The application context.
    ///
    /// ### Returns:
    /// - `Some(SupportedLanguage)`: Active editor tab language, or `Plain` for non-editor tabs.
    /// - `None`: If there is no active tab.
    fn current_sheet_language(&self, cx: &gpui_kit::App) -> Option<SupportedLanguage> {
        self.active_tab(cx).map(|tab| {
            tab.as_editor()
                .map_or(SupportedLanguage::Plain, |editor_tab| editor_tab.language)
        })
    }

    /// Apply the language picked in the select-language sheet to the active editor tab,
    /// and persist the choice.
    ///
    /// ### Parameters:
    /// - `language`: The language to apply to the active editor tab.
    /// - `window`: The window context.
    /// - `cx`: The application context.
    fn switch_active_tab_language(
        &mut self,
        language: SupportedLanguage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab_entity) = self.active_tab_entity(cx) {
            tab_entity.update(cx, |tab, cx| {
                tab.choose_language(cx, language);
            });
            self.save_state_async(cx, window);
        }
    }

    /// Render the select language sheet.
    ///
    /// ### Parameters:
    /// - `window`: The window to render the sheet in.
    /// - `cx`: The context to render the sheet in.
    pub fn render_select_language_sheet(&self, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let current_language = self.current_sheet_language(cx);
        window.open_sheet_at(Placement::Left, cx, move |sheet, _window, cx| {
            sheet
                .title(ts!("sheet.select_language.title"))
                .size(px(400.))
                .overlay(true)
                .child(make_select_language_list(
                    entity.clone(),
                    current_language,
                    cx,
                ))
        });
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    #[cfg(feature = "gpui-test-support")]
    use super::Fulgur;
    use super::is_current_language;

    use crate::fulgur::languages::supported_languages::SupportedLanguage;

    use core::prelude::v1::test;
    #[cfg(feature = "gpui-test-support")]
    use gpui_kit::TestAppContext;

    #[test]
    fn test_is_current_language_matches_expected_language() {
        assert!(is_current_language(
            SupportedLanguage::Rust,
            Some(SupportedLanguage::Rust)
        ));
        assert!(!is_current_language(
            SupportedLanguage::Rust,
            Some(SupportedLanguage::Python)
        ));
        assert!(!is_current_language(SupportedLanguage::Rust, None));
    }

    #[cfg(feature = "gpui-test-support")]
    use crate::test_support::setup_fulgur_with_root as setup_fulgur;

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_current_sheet_language_reflects_active_editor_language(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        let initial_language = fulgur.read_with(&visual_cx, Fulgur::current_sheet_language);
        assert_eq!(initial_language, Some(SupportedLanguage::Plain));

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.switch_active_tab_language(SupportedLanguage::Rust, window, cx);
            });
        });

        let switched_language = fulgur.read_with(&visual_cx, Fulgur::current_sheet_language);
        assert_eq!(switched_language, Some(SupportedLanguage::Rust));
    }

    #[cfg(feature = "gpui-test-support")]
    #[gpui_kit::test]
    fn test_switch_active_tab_language_is_noop_without_active_tab(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.active_tab_id = None;
                this.switch_active_tab_language(SupportedLanguage::Rust, window, cx);
            });
        });

        let current_language = fulgur.read_with(&visual_cx, Fulgur::current_sheet_language);
        assert_eq!(current_language, None);
    }
}
