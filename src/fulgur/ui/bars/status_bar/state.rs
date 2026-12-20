use super::widgets::SyncButtonState;
use crate::fulgur::{
    Fulgur,
    files::line_ending::LineEnding,
    i18n::{tp, ts},
    languages::supported_languages::{SupportedLanguage, pretty_name},
    settings::{MarkdownPreviewMode, ServerProfile},
    sync::synchronization::SynchronizationStatus,
    tab::Tab,
    ui::{
        components_utils::{EMPTY, UTF_8},
        tabs::editor_tab::EditorTab,
    },
};
use gpui_kit::component::input::{EditorState, Position};
use gpui_kit::{App, Context, EventEmitter, SharedString, WeakEntity, Window};
use std::time::{Duration, Instant};

/// Delay before showing the connecting spinner (to avoid flickering on fast connections)
const CONNECTING_SPINNER_DELAY: Duration = Duration::from_millis(500);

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

/// The status bar at the bottom of the window, rendered as its own entity
pub(crate) struct StatusBar {
    pub(super) fulgur: WeakEntity<Fulgur>,
}

/// Typed events emitted by the status bar toward the owning `Fulgur` window
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusBarEvent {
    JumpToLine,
    SelectLanguage,
    ToggleMarkdownPreview,
    ToggleMarkdownToolbar,
    ToggleCsvView,
    ToggleLogView,
    ToggleLogFollow,
    OpenShareSheet,
    ToggleColorPicker,
    ToggleLineEnding,
    ToggleWordCount,
}

impl EventEmitter<StatusBarEvent> for StatusBar {}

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
    /// Create a new status bar view
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads its state from
    ///
    /// ### Returns
    /// - `StatusBar`: The new status bar view
    pub(crate) fn new(fulgur: WeakEntity<Fulgur>) -> Self {
        Self { fulgur }
    }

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

    /// Aggregate sync button state across all active profiles.
    ///
    /// Priority order: Connected beats Connecting beats Disconnected. The spinner is
    /// shown once the earliest connecting-since timestamp has exceeded
    /// `CONNECTING_SPINNER_DELAY`.
    ///
    /// ### Arguments
    /// - `profiles`: The configured server profiles to aggregate over
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `(SyncButtonState, bool)`: The aggregated state and whether to show the spinner.
    pub(super) fn sync_button_state(
        profiles: &[ServerProfile],
        cx: &App,
    ) -> (SyncButtonState, bool) {
        let shared = Fulgur::shared_state(cx);
        let sync_states = shared.sync_states.borrow();

        let mut any_connected = false;
        let mut any_connecting = false;
        let mut earliest_connecting_since: Option<Instant> = None;

        for profile in profiles.iter().filter(|p| p.is_active) {
            let Some(state) = sync_states.get(&profile.id) else {
                continue;
            };
            match *state.connection_status.lock() {
                SynchronizationStatus::Connected => any_connected = true,
                SynchronizationStatus::Connecting => {
                    any_connecting = true;
                    if let Some(since) = *state.connecting_since.lock() {
                        earliest_connecting_since = Some(match earliest_connecting_since {
                            None => since,
                            Some(existing) if since < existing => since,
                            Some(existing) => existing,
                        });
                    }
                }
                _ => {}
            }
        }

        if any_connected {
            (SyncButtonState::Connected, false)
        } else if any_connecting {
            let show = earliest_connecting_since
                .is_some_and(|since| since.elapsed() >= CONNECTING_SPINNER_DELAY);
            (SyncButtonState::Connecting, show)
        } else {
            (SyncButtonState::Disconnected, false)
        }
    }

    /// Collect per-profile tooltip data for all active profiles.
    ///
    /// ### Arguments
    /// - `profiles`: The configured server profiles to collect tooltip data for
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<(String, SharedString)>`: Profile name and its status label, in the
    ///   active language
    pub(super) fn sync_profiles_tooltip_data(
        profiles: &[ServerProfile],
        cx: &App,
    ) -> Vec<(String, SharedString)> {
        let shared = Fulgur::shared_state(cx);
        let sync_states = shared.sync_states.borrow();

        profiles
            .iter()
            .filter(|p| p.is_active)
            .map(|profile| {
                let state = sync_states.get(&profile.id);
                let label = state.map_or_else(
                    || SynchronizationStatus::NotActivated.label(),
                    |s| s.connection_status.lock().label(),
                );
                let device_name = state.and_then(|s| s.device_name.lock().clone());
                let name = match device_name {
                    Some(device) if !device.is_empty() => {
                        format!("{} @ {}", device, profile.name)
                    }
                    _ => profile.name.clone(),
                };
                (name, label)
            })
            .collect()
    }
}

impl Fulgur {
    /// Dispatch a status bar event to the matching window-level handler
    ///
    /// ### Arguments
    /// - `event`: The status bar event to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn on_status_bar_event(
        &mut self,
        event: StatusBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            StatusBarEvent::JumpToLine => self.show_jump_to_line_dialog(window, cx),
            StatusBarEvent::SelectLanguage => self.render_select_language_sheet(window, cx),
            StatusBarEvent::ToggleMarkdownPreview => {
                if self.settings.editor_settings.markdown_settings.preview_mode
                    == MarkdownPreviewMode::DedicatedTab
                {
                    self.open_markdown_preview_tab(window, cx);
                } else {
                    self.update_active_editor_tab(cx, |active_editor_tab, cx| {
                        active_editor_tab.show_markdown_preview =
                            !active_editor_tab.show_markdown_preview;
                        cx.notify();
                    });
                    cx.notify();
                }
            }
            StatusBarEvent::ToggleMarkdownToolbar => {
                let shown = self
                    .get_active_editor_tab(cx)
                    .is_some_and(|editor_tab| editor_tab.show_markdown_toolbar);
                self.set_markdown_toolbar_shown(!shown, cx);
            }
            StatusBarEvent::ToggleCsvView => self.toggle_csv_view_mode(window, cx),
            StatusBarEvent::ToggleLogView => self.toggle_log_view(window, cx),
            StatusBarEvent::ToggleLogFollow => self.toggle_log_follow(window, cx),
            StatusBarEvent::OpenShareSheet => self.open_share_file_sheet(window, cx),
            StatusBarEvent::ToggleColorPicker => self.toggle_color_picker(window, cx),
            StatusBarEvent::ToggleLineEnding => {
                if let Some(current) = self.get_active_editor_tab(cx).map(|tab| tab.line_ending) {
                    self.convert_active_line_endings(current.toggled(), window, cx);
                }
            }
            StatusBarEvent::ToggleWordCount => self.toggle_word_count(cx),
        }
    }

    /// Switch word counting on or off for the active editor tab alone.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    pub(crate) fn toggle_word_count(&mut self, cx: &mut Context<Self>) {
        self.update_active_editor_tab(cx, |editor_tab, cx| {
            if editor_tab.word_count_available() {
                editor_tab.toggle_word_count(cx);
            }
        });
    }

    /// Convert the active editor tab's line endings, as a user edit.
    ///
    /// ### Arguments
    /// - `target`: The style to convert to
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn convert_active_line_endings(
        &mut self,
        target: LineEnding,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let converted = self.update_active_editor_tab(cx, |editor_tab, cx| {
            let converted = editor_tab.convert_line_endings(target, window, cx);
            cx.notify();
            converted
        });
        if converted == Some(true) {
            // A style switch alone emits no `InputEvent::Change`.
            crate::fulgur::state::schedule_session_autosave(cx);
            cx.notify();
        }
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::{
        Fulgur, StatusBar, StatusBarEvent, SyncButtonState, WordCountItem, word_count_item,
    };
    use crate::fulgur::WindowInit;
    use crate::fulgur::{
        languages::supported_languages::SupportedLanguage,
        settings::{ServerProfile, Settings},
        shared_state::SharedAppState,
        sync::synchronization::SynchronizationStatus,
        ui::{components_utils::UTF_8, tabs::editor_tab::extract_line_number},
        window_manager::WindowManager,
    };
    use gpui_kit::component::input::Position;
    use gpui_kit::{
        AppContext, Context, Entity, IntoElement, Render, SharedString, TestAppContext,
        VisualTestContext, Window, WindowOptions, div,
    };
    use parking_lot::Mutex;
    use std::{
        sync::Arc,
        time::{Duration, Instant},
    };

    struct EmptyView;

    impl Render for EmptyView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    use crate::test_support::{open_test_window_with, setup_fulgur};

    /// Set up a `Fulgur` instance with one active sync profile seeded into settings.
    ///
    /// Returns the entity, the visual context, and the profile id so tests can
    /// address the correct per-profile `SyncState` via `sync_state_for`.
    fn setup_fulgur_with_active_profile(
        cx: &mut TestAppContext,
    ) -> (Entity<Fulgur>, VisualTestContext, String) {
        let mut profile = ServerProfile::new("Test");
        profile.is_active = true;
        let profile_id = profile.id.clone();

        cx.update(|cx| {
            crate::test_support::init_test_app(cx);
            let mut settings = Settings::new();
            settings.editor_settings.watch_files = false;
            settings
                .app_settings
                .synchronization_settings
                .is_synchronization_activated = true;
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile);
            let pending_files = Arc::new(Mutex::new(Vec::new()));
            cx.set_global(SharedAppState::new(settings, pending_files, None, None));
            cx.set_global(WindowManager::new());
        });

        let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
            let window_id = window.window_handle().window_id();
            let fulgur = Fulgur::new(window, cx, window_id, WindowInit::Empty);
            (cx.new(|_| EmptyView), fulgur)
        });

        let visual_cx = VisualTestContext::from_window(window.into(), cx);
        visual_cx.run_until_parked();
        (fulgur, visual_cx, profile_id)
    }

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

    #[gpui_kit::test]
    fn test_status_bar_events_are_routed_to_the_window(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);

        let (status_bar, initial) = visual_cx.update(|_window, cx| {
            let this = fulgur.read(cx);
            (
                this.status_bar.clone(),
                this.color_picker_bar.read(cx).is_visible(),
            )
        });
        visual_cx.update(|_window, cx| {
            status_bar.update(cx, |_, cx| cx.emit(StatusBarEvent::ToggleColorPicker));
        });
        visual_cx.run_until_parked();

        let after =
            visual_cx.update(|_window, cx| fulgur.read(cx).color_picker_bar.read(cx).is_visible());
        assert_eq!(after, !initial);
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connected(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connected;
                *state.connecting_since.lock() = None;

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(state, SyncButtonState::Connected);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connecting_with_elapsed_delay(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connecting;
                *state.connecting_since.lock() = Some(
                    Instant::now()
                        .checked_sub(Duration::from_millis(600))
                        .unwrap(),
                );

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connecting);
                assert!(show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_connecting_before_delay(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::Connecting;
                *state.connecting_since.lock() = Some(
                    Instant::now()
                        .checked_sub(Duration::from_millis(100))
                        .unwrap(),
                );

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connecting);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_indicator_non_connected_maps_to_disconnected(cx: &mut TestAppContext) {
        let (fulgur, mut visual_cx, profile_id) = setup_fulgur_with_active_profile(cx);

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let state = Fulgur::shared_state(cx).sync_state_for(&profile_id);
                *state.connection_status.lock() = SynchronizationStatus::AuthenticationFailed;
                *state.connecting_since.lock() =
                    Some(Instant::now().checked_sub(Duration::from_secs(2)).unwrap());

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, show_spinner) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Disconnected);
                assert!(!show_spinner);
            });
        });
    }

    #[gpui_kit::test]
    fn test_status_bar_sync_aggregates_connected_wins_over_connecting(cx: &mut TestAppContext) {
        let mut profile_a = ServerProfile::new("Server A");
        profile_a.is_active = true;
        let id_a = profile_a.id.clone();
        let mut profile_b = ServerProfile::new("Server B");
        profile_b.is_active = true;
        let id_b = profile_b.id.clone();

        cx.update(|cx| {
            crate::test_support::init_test_app(cx);
            let mut settings = Settings::new();
            settings.editor_settings.watch_files = false;
            settings
                .app_settings
                .synchronization_settings
                .is_synchronization_activated = true;
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile_a);
            settings
                .app_settings
                .synchronization_settings
                .profiles
                .push(profile_b);
            let pending_files = Arc::new(Mutex::new(Vec::new()));
            cx.set_global(SharedAppState::new(settings, pending_files, None, None));
            cx.set_global(WindowManager::new());
        });

        let (window, fulgur) = open_test_window_with(cx, WindowOptions::default(), |window, cx| {
            let window_id = window.window_handle().window_id();
            let fulgur = Fulgur::new(window, cx, window_id, WindowInit::Empty);
            (cx.new(|_| EmptyView), fulgur)
        });

        let mut visual_cx = VisualTestContext::from_window(window.into(), cx);
        visual_cx.run_until_parked();

        visual_cx.update(|_window, cx| {
            fulgur.update(cx, |this, cx| {
                let shared = Fulgur::shared_state(cx);
                *shared.sync_state_for(&id_a).connection_status.lock() =
                    SynchronizationStatus::Connected;
                *shared.sync_state_for(&id_b).connection_status.lock() =
                    SynchronizationStatus::Connecting;

                let profiles = &this.settings.app_settings.synchronization_settings.profiles;
                let (btn_state, _) = StatusBar::sync_button_state(profiles, cx);
                assert_eq!(btn_state, SyncButtonState::Connected);
            });
        });
    }
}
