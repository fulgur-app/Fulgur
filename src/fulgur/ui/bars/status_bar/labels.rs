use super::state::StatusBar;
use crate::fulgur::{
    files::line_ending::LineEnding,
    i18n::{tp, ts},
    languages::supported_languages::{SupportedLanguage, pretty_name},
    tab::Tab,
    ui::{
        components_utils::{EMPTY, UTF_8},
        tabs::editor_tab::EditorTab,
    },
};
use gpui_kit::component::input::{EditorState, Position};
use gpui_kit::{App, SharedString};

/// The selections of a buffer holding more than one, with their count
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectionSummary {
    /// Every selection is empty
    Cursors(usize),
    /// At least one selection covers text
    Selections(usize),
}

/// Describe the selections of a buffer holding more than one.
///
/// ### Arguments
/// - `content`: The buffer to describe
///
/// ### Returns
/// - `Some(SelectionSummary)`: `Cursors` when every selection is empty,
///   `Selections` otherwise
/// - `None`: The buffer has a single selection
fn selection_summary(content: &EditorState) -> Option<SelectionSummary> {
    let selections = content.selections();
    let count = selections.len();
    if count < 2 {
        return None;
    }
    if selections.iter().all(|(range, _)| range.is_empty()) {
        Some(SelectionSummary::Cursors(count))
    } else {
        Some(SelectionSummary::Selections(count))
    }
}

/// Build the line and column label of the status bar.
///
/// ### Arguments
/// - `position`: The zero-based cursor position
/// - `summary`: The selections to mention, `None` for a single selection
///
/// ### Returns
/// - `String`: The one-based position, as "Ln 2, Col 5", followed by the
///   cursor or selection count when there are several
fn position_label(position: Position, summary: Option<SelectionSummary>) -> String {
    let line = position.line + 1;
    let column = position.character + 1;
    let label = match summary {
        None => ts!("status_bar.position", line = line, column = column),
        Some(SelectionSummary::Cursors(count)) => tp!(
            "status_bar.position_cursors",
            count,
            line = line,
            column = column
        ),
        Some(SelectionSummary::Selections(count)) => tp!(
            "status_bar.position_selections",
            count,
            line = line,
            column = column
        ),
    };
    label.to_string()
}

/// The word counter shown for the active editor tab
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WordCountItem {
    /// The count once delivered, or a plain "Words" while counting is off or
    /// the first count has not arrived
    pub(super) label: SharedString,
    /// Whether the tab counts its words, rendered as the toggle's checked state
    pub(super) active: bool,
}

/// Describe the word counter of an editor tab.
///
/// ### Arguments
/// - `editor_tab`: The tab to describe
/// - `default_enabled`: The `show_word_count` setting
///
/// ### Returns
/// - `Some(WordCountItem)`: The counter's label and checked state
/// - `None`: The tab never counts its words (large file, log view)
pub(super) fn word_count_item(
    editor_tab: &EditorTab,
    default_enabled: bool,
) -> Option<WordCountItem> {
    if !editor_tab.word_count_available() {
        return None;
    }
    let active = editor_tab.word_count_active(default_enabled);
    let label = match editor_tab.word_count().filter(|_| active) {
        Some(count) => tp!("status_bar.word_count", count),
        None => ts!("status_bar.words"),
    };
    Some(WordCountItem { label, active })
}

/// Display label strings derived from the active tab
pub(super) struct StatusBarLabels {
    pub(super) line_col: String,
    pub(super) language_label: SharedString,
    pub(super) encoding_label: String,
    /// The active editor tab's line-ending style, `None` without an editor tab.
    pub(super) line_ending: Option<LineEnding>,
    /// Explains why the buffer refuses edits and saves until its remote file loads.
    pub(super) not_loaded_label: Option<String>,
}

impl StatusBar {
    /// Compute the status bar label strings from the active tab's cursor, language, and encoding
    ///
    /// ### Arguments
    /// - `active_tab`: The active tab to derive the labels from, if any
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `StatusBarLabels`: The line/column, language, encoding, line-ending, and
    ///   remote loading labels
    pub(super) fn compute_labels(active_tab: Option<&Tab>, cx: &App) -> StatusBarLabels {
        let (cursor_pos, selection_summary, language, encoding) = match active_tab {
            Some(tab) => {
                if let Some(editor_tab) = tab.as_editor() {
                    let content = editor_tab.content.read(cx);
                    let enc = editor_tab.encoding.clone();
                    (
                        content.cursor_position(),
                        selection_summary(content),
                        Some(editor_tab.language),
                        enc,
                    )
                } else {
                    (
                        Position::default(),
                        None,
                        Some(SupportedLanguage::Plain),
                        EMPTY.to_string(),
                    )
                }
            }
            None => (Position::default(), None, None, String::new()),
        };

        let language_label = match &language {
            Some(lang) => SharedString::new_static(pretty_name(lang)),
            None => SharedString::new_static(EMPTY),
        };
        let encoding_label = match active_tab {
            Some(_) => encoding,
            None => UTF_8.to_string(),
        };
        let not_loaded_label = active_tab
            .and_then(Tab::as_editor)
            .filter(|editor_tab| editor_tab.awaiting_content)
            .map(|_| ts!("status_bar.not_loaded").to_string());
        let line_ending = active_tab
            .and_then(Tab::as_editor)
            .map(|editor_tab| editor_tab.line_ending);

        StatusBarLabels {
            line_col: position_label(cursor_pos, selection_summary),
            language_label,
            encoding_label,
            line_ending,
            not_loaded_label,
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::{StatusBar, WordCountItem, word_count_item};
    use crate::fulgur::{
        Fulgur,
        languages::supported_languages::SupportedLanguage,
        ui::{components_utils::UTF_8, tabs::editor_tab::extract_line_number},
    };
    use crate::test_support::setup_fulgur;
    use gpui_kit::component::input::Position;
    use gpui_kit::{Context, SharedString, TestAppContext};

    #[gpui_kit::test]
    fn test_status_bar_reflects_active_editor_cursor_language_and_encoding(
        cx: &mut TestAppContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.language = SupportedLanguage::Rust;
                    editor.encoding = "ISO-8859-1".to_string();
                    editor.content.update(cx, |content, cx| {
                        content.set_value("first line\nsecond line", window, cx);
                        content.set_cursor_position(
                            Position {
                                line: 1,
                                character: 4,
                            },
                            window,
                            cx,
                        );
                    });
                })
                .expect("expected active editor tab");

                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert_eq!(labels.language_label, "Rust");
                assert_eq!(labels.encoding_label, "ISO-8859-1");
                assert_eq!(labels.line_col, "Ln 2, Col 5");
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_counts_cursors_and_selections_only_when_several(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let select = |this: &mut Fulgur,
                              selections: Vec<(std::ops::Range<usize>, bool)>,
                              cx: &mut Context<Fulgur>| {
                    this.update_active_editor_tab(cx, |editor, cx| {
                        editor.content.update(cx, |content, cx| {
                            content.set_selections(selections, cx);
                        });
                    })
                    .expect("expected active editor tab");
                };
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.content.update(cx, |content, cx| {
                        content.set_value("aaa\nbbb\nccc", window, cx);
                    });
                })
                .expect("expected active editor tab");

                select(this, vec![(0..0, false)], cx);
                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert_eq!(labels.line_col, "Ln 1, Col 1");

                select(this, vec![(0..0, false), (4..4, false), (8..8, false)], cx);
                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert_eq!(labels.line_col, "Ln 1, Col 1 (3 cursors)");

                select(this, vec![(4..7, false), (8..8, false)], cx);
                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert_eq!(labels.line_col, "Ln 2, Col 4 (2 selections)");
            });
        });
    }

    #[gpui_kit::test]
    fn test_jump_to_status_bar_position_round_trips(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                let jump = extract_line_number(&SharedString::from("2:5"))
                    .expect("expected a valid jump destination");
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.content.update(cx, |content, cx| {
                        content.set_value("first line\nsecond line", window, cx);
                    });
                    editor.jump_to_line(window, cx, jump);
                })
                .expect("expected active editor tab");

                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert_eq!(labels.line_col, "Ln 2, Col 5");
            });
        });
    }

    #[gpui_kit::test]
    fn test_word_count_item_shows_the_toggle_then_the_count(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        let item = visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.content.update(cx, |content, cx| {
                        content.set_value("one two", window, cx);
                    });
                });
                word_count_item(this.get_active_editor_tab(cx).expect("editor tab"), false)
            })
        });
        assert_eq!(
            item,
            Some(WordCountItem {
                label: SharedString::from("Words"),
                active: false,
            })
        );

        visual_cx.update(|_window, cx| fulgur.update(cx, Fulgur::toggle_word_count));
        visual_cx.run_until_parked();
        let item = visual_cx.update(|_window, cx| {
            let this = fulgur.read(cx);
            word_count_item(this.get_active_editor_tab(cx).expect("editor tab"), false)
        });
        assert_eq!(
            item,
            Some(WordCountItem {
                label: SharedString::from("2 words"),
                active: true,
            })
        );
    }

    #[gpui_kit::test]
    fn test_word_count_item_is_hidden_for_large_files(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        let item = visual_cx.update(|window, cx| {
            fulgur.update(cx, |this, cx| {
                this.update_active_editor_tab(cx, |editor, cx| {
                    editor.enter_large_file_mode(window, cx);
                });
                word_count_item(this.get_active_editor_tab(cx).expect("editor tab"), true)
            })
        });
        assert_eq!(item, None);
    }

    #[gpui_kit::test]
    fn test_status_bar_labels_use_defaults_without_active_tab(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                this.active_tab_id = None;

                let labels = StatusBar::compute_labels(this.active_tab(cx), cx);
                assert!(labels.language_label.is_empty());
                assert_eq!(labels.encoding_label, UTF_8);
                assert_eq!(labels.line_col, "Ln 1, Col 1");
                assert!(labels.not_loaded_label.is_none());
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_shows_not_loaded_only_while_awaiting_content(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let label_of_active_tab = |this: &Fulgur, cx: &Context<Fulgur>| {
                    StatusBar::compute_labels(this.active_tab(cx), cx).not_loaded_label
                };
                assert_eq!(label_of_active_tab(this, cx), None);

                this.update_active_editor_tab(cx, |editor_tab, cx| {
                    editor_tab.mark_awaiting_content(cx);
                })
                .expect("expected active editor tab");
                assert_eq!(label_of_active_tab(this, cx).as_deref(), Some("Not loaded"));

                this.update_active_editor_tab(cx, |editor_tab, cx| {
                    editor_tab.finish_awaiting_content(cx);
                })
                .expect("expected active editor tab");
                assert_eq!(label_of_active_tab(this, cx), None);
            });
        });
    }
}
