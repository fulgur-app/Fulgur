//! Keeps a Markdown preview's rendered text in step with its source editor tab.

use crate::fulgur::editor_tab::replace_editor_range;
use crate::fulgur::tab::Tab;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::base::text::TaskToggleEvent;
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::component::text::TextViewState;
use gpui_kit::{App, AppContext, Context, Entity, SharedString, Subscription, WeakEntity, Window};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Markdown shown instead of the preview of a source in large-file mode.
pub(crate) const LARGE_FILE_PLACEHOLDER: &str = "*This file is too large to preview.*";

/// The preview text of a Markdown editor tab, pushed on every content change.
///
/// The preview holds the buffer text verbatim, so a byte range of the preview
/// is the same range of the source. Local image paths are resolved against
/// `base_dir` by the preview's image resolver at render time.
pub struct MarkdownPreviewSource {
    source_tab_id: TabId,
    source_tab: WeakEntity<Tab>,
    base_dir: Option<PathBuf>,
    view_state: Entity<TextViewState>,
    _subscriptions: [Subscription; 2],
}

impl MarkdownPreviewSource {
    /// Create a preview source bound to an editor tab.
    ///
    /// ### Arguments
    /// - `source_tab`: The editor tab whose content is previewed
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(Entity<MarkdownPreviewSource>)`: The preview source, already
    ///   holding the current preview text
    /// - `None`: If `source_tab` is not an editor tab
    pub fn for_editor_tab(source_tab: &Entity<Tab>, cx: &mut App) -> Option<Entity<Self>> {
        let editor_tab = source_tab.read(cx).as_editor()?;
        let source_tab_id = editor_tab.id;
        let content = editor_tab.content.clone();
        let base_dir = preview_base_dir(source_tab, cx);
        Some(cx.new(|cx| {
            let subscriptions = [
                cx.subscribe(&content, |this: &mut Self, content, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.refresh(&content, cx);
                    }
                }),
                cx.observe(source_tab, |this: &mut Self, source_tab, cx| {
                    this.follow_source_location(&source_tab, cx);
                }),
            ];
            let mut this = Self {
                source_tab_id,
                source_tab: source_tab.downgrade(),
                base_dir,
                view_state: cx.new(|cx| TextViewState::markdown("", cx)),
                _subscriptions: subscriptions,
            };
            this.refresh(&content, cx);
            this
        }))
    }

    /// Return the identifier of the editor tab this preview mirrors.
    ///
    /// ### Returns
    /// - `TabId`: The source editor tab identifier
    pub fn source_tab_id(&self) -> TabId {
        self.source_tab_id
    }

    /// Return the current title of the source editor tab.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(SharedString)`: The source tab's title, read live so that a
    ///   Save As, rename or remote load is reflected immediately
    /// - `None`: If the source tab is gone
    pub fn source_title(&self, cx: &App) -> Option<SharedString> {
        Some(
            self.source_tab
                .upgrade()?
                .read(cx)
                .as_editor()?
                .title
                .display(),
        )
    }

    /// Return the directory used to resolve relative images and links.
    ///
    /// ### Returns
    /// - `Some(&Path)`: The directory of the source file
    /// - `None`: If the source buffer has no local file
    pub fn base_dir(&self) -> Option<&Path> {
        self.base_dir.as_deref()
    }

    /// Return the text view state rendered by the preview.
    ///
    /// ### Returns
    /// - `Entity<TextViewState>`: The persistent preview state, which also
    ///   keeps the scroll position across renders
    pub fn view_state(&self) -> Entity<TextViewState> {
        self.view_state.clone()
    }

    /// Tell whether the preview's task checkboxes may edit the source buffer.
    ///
    /// ### Returns
    /// - `true`: The source tab is open and its buffer accepts user edits
    /// - `false`: The source tab is gone, read-only, a log view, or still
    ///   waiting for its remote content
    pub fn accepts_task_toggles(&self, cx: &App) -> bool {
        self.source_tab.upgrade().is_some_and(|source_tab| {
            source_tab
                .read(cx)
                .as_editor()
                .is_some_and(|editor_tab| !editor_tab.blocks_user_edits())
        })
    }

    /// Check or uncheck the task whose preview checkbox was clicked.
    ///
    /// ### Arguments
    /// - `event`: The toggle reported by the preview's `TextView`
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The task marker was rewritten in the source buffer
    /// - `false`: Nothing was edited (see [`Self::set_task_checked`])
    pub fn toggle_task(&self, event: &TaskToggleEvent, window: &mut Window, cx: &mut App) -> bool {
        self.set_task_checked(event.marker_range(), event.checked(), window, cx)
    }

    /// Rewrite a task's `[ ]` / `[x]` marker in the source buffer.
    ///
    /// ### Arguments
    /// - `marker_range`: The marker's byte range in the preview text, which
    ///   is also its range in the source buffer
    /// - `checked`: The checked state the task should now have
    /// - `window`: The window context
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The marker was rewritten
    /// - `false`: Nothing was edited: the source is locked or gone, or the
    ///   buffer does not hold the opposite marker at that position
    fn set_task_checked(
        &self,
        marker_range: Range<usize>,
        checked: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.accepts_task_toggles(cx) {
            log::debug!("Ignoring a preview task toggle: the source buffer is locked");
            return false;
        }
        let Some(content) = self
            .source_tab
            .upgrade()
            .and_then(|source_tab| Some(source_tab.read(cx).as_editor()?.content.clone()))
        else {
            return false;
        };
        content.update(cx, |state, cx| {
            if !state.is_editable() {
                return false;
            }
            let text = state.text();
            // ropey's `try_slice` panics instead of failing on an end past the
            // buffer, so a preview that lags a shortened buffer is caught here.
            if marker_range.end > text.len() {
                return false;
            }
            let Some(current) = text
                .try_slice(marker_range.clone())
                .ok()
                .map(|marker| marker.to_string())
            else {
                return false;
            };
            let Some(replacement) = toggled_task_marker(&current, checked) else {
                log::warn!(
                    "Ignoring a preview task toggle: the buffer holds {current:?} at its marker"
                );
                return false;
            };
            let selection = state.selected_range();
            let reversed = state.is_selection_reversed();
            replace_editor_range(state, marker_range, replacement, window, cx);
            // Same-length replacement, so the old selection offsets still hold.
            state.set_selected_range_with_direction(selection, reversed, cx);
            true
        })
    }

    /// Re-resolve relative image paths when the source tab changes directory,
    /// for instance after Save As.
    ///
    /// ### Arguments
    /// - `source_tab`: The editor tab this preview mirrors
    /// - `cx`: The preview source context
    fn follow_source_location(&mut self, source_tab: &Entity<Tab>, cx: &mut Context<Self>) {
        let base_dir = preview_base_dir(source_tab, cx);
        if base_dir == self.base_dir {
            return;
        }
        self.base_dir = base_dir;
        cx.notify();
    }

    /// Tell whether the source tab is in large-file mode.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `true`: The source tab is open and in large-file mode
    /// - `false`: The source tab is gone, or small enough to preview
    fn source_is_large_file(&self, cx: &App) -> bool {
        self.source_tab.upgrade().is_some_and(|source_tab| {
            source_tab
                .read(cx)
                .as_editor()
                .is_some_and(|editor_tab| editor_tab.large_file)
        })
    }

    /// Push the current source text to the view.
    ///
    /// ### Arguments
    /// - `content`: The source editor buffer
    /// - `cx`: The preview source context
    fn refresh(&mut self, content: &Entity<EditorState>, cx: &mut Context<Self>) {
        let text = if self.source_is_large_file(cx) {
            LARGE_FILE_PLACEHOLDER.to_string()
        } else {
            content.read(cx).text().to_string()
        };
        self.view_state
            .update(cx, |state, cx| state.set_text(&text, cx));
    }
}

/// Resolve the directory a preview resolves relative paths against.
///
/// ### Arguments
/// - `source_tab`: The editor tab being previewed
/// - `cx`: The application context
///
/// ### Returns
/// - `Some(PathBuf)`: The parent directory of the tab's local file
/// - `None`: If the tab is not a local file
fn preview_base_dir(source_tab: &Entity<Tab>, cx: &App) -> Option<PathBuf> {
    source_tab
        .read(cx)
        .as_editor()?
        .file_path()?
        .parent()
        .map(Path::to_path_buf)
}

/// Pick the marker that gives a task item the requested checked state.
///
/// ### Arguments
/// - `current`: The bytes the buffer holds where the item's marker should be
/// - `checked`: The checked state the item should now have
///
/// ### Returns
/// - `Some(&str)`: `"[x]"` or `"[ ]"`, to replace `current` with
/// - `None`: `current` is not a task marker, or already has that state, so
///   the preview the click came from no longer matches the buffer
fn toggled_task_marker(current: &str, checked: bool) -> Option<&'static str> {
    let was_checked = match current {
        "[ ]" => false,
        "[x]" | "[X]" => true,
        _ => return None,
    };
    (was_checked != checked).then_some(if checked { "[x]" } else { "[ ]" })
}

#[cfg(test)]
mod marker_tests {
    use super::toggled_task_marker;

    #[test]
    fn toggled_task_marker_flips_only_the_opposite_state() {
        assert_eq!(toggled_task_marker("[ ]", true), Some("[x]"));
        assert_eq!(toggled_task_marker("[x]", false), Some("[ ]"));
        assert_eq!(toggled_task_marker("[X]", false), Some("[ ]"));
        assert_eq!(toggled_task_marker("[x]", true), None);
        assert_eq!(toggled_task_marker("[ ]", false), None);
        assert_eq!(toggled_task_marker("- [", true), None);
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
pub(crate) mod test_helpers {
    use super::MarkdownPreviewSource;
    use gpui_kit::component::text::SelectionFormat;
    use gpui_kit::{Entity, VisualTestContext};

    /// Read back the Markdown source a preview currently holds, once it has settled.
    ///
    /// ### Arguments
    /// - `preview`: The preview to read
    /// - `visual_cx`: The visual test context driving the window
    ///
    /// ### Returns
    /// - `String`: The Markdown last pushed to the preview's text view
    pub(crate) fn preview_source(
        preview: &Entity<MarkdownPreviewSource>,
        visual_cx: &mut VisualTestContext,
    ) -> String {
        visual_cx.run_until_parked();
        visual_cx.update(|_window, cx| {
            let view_state = preview.read(cx).view_state();
            view_state.update(cx, |state, cx| {
                state.set_selection_format(SelectionFormat::Source, cx);
                state.select_all(cx);
                state.selected_text()
            })
        })
    }
}

#[cfg(all(test, feature = "gpui-test-support"))]
mod tests {
    use super::test_helpers::preview_source;
    use super::{LARGE_FILE_PLACEHOLDER, MarkdownPreviewSource};
    use crate::fulgur::Fulgur;
    use crate::fulgur::editor_tab::{TabLocation, replace_editor_text};
    use crate::fulgur::tab::Tab;
    use crate::test_support::setup_fulgur;
    use gpui_kit::{Entity, TestAppContext, VisualTestContext};
    use std::ops::Range;
    use std::path::PathBuf;

    /// Bind a preview source to the active editor tab of a fresh window.
    fn preview_of_active_tab(
        cx: &mut TestAppContext,
    ) -> (
        Entity<Tab>,
        Entity<MarkdownPreviewSource>,
        Entity<Fulgur>,
        VisualTestContext,
    ) {
        let (fulgur, mut visual_cx) = setup_fulgur(cx);
        let (tab, preview) = visual_cx.update(|_window, cx| {
            let tab = fulgur.read(cx).tabs.last().expect("expected a tab").clone();
            let preview =
                MarkdownPreviewSource::for_editor_tab(&tab, cx).expect("expected an editor tab");
            (tab, preview)
        });
        (tab, preview, fulgur, visual_cx)
    }

    /// Replace the whole text of the tab's buffer the way reloads do.
    fn replace_buffer(tab: &Entity<Tab>, text: &str, visual_cx: &mut VisualTestContext) {
        visual_cx.update(|window, cx| {
            let content = tab
                .read(cx)
                .as_editor()
                .expect("editor tab")
                .content
                .clone();
            content.update(cx, |state, cx| replace_editor_text(state, text, window, cx));
        });
        visual_cx.run_until_parked();
    }

    /// Read back the whole text of the tab's buffer.
    fn buffer_text(tab: &Entity<Tab>, visual_cx: &mut VisualTestContext) -> String {
        visual_cx.update(|_window, cx| {
            tab.read(cx)
                .as_editor()
                .expect("editor tab")
                .content
                .read(cx)
                .text()
                .to_string()
        })
    }

    /// Ask the preview to set a task's checked state, as a checkbox click does.
    fn set_task_checked(
        preview: &Entity<MarkdownPreviewSource>,
        marker_range: Range<usize>,
        checked: bool,
        visual_cx: &mut VisualTestContext,
    ) -> bool {
        let toggled = visual_cx.update(|window, cx| {
            preview.update(cx, |preview, cx| {
                preview.set_task_checked(marker_range, checked, window, cx)
            })
        });
        visual_cx.run_until_parked();
        toggled
    }

    #[gpui_kit::test]
    fn task_toggles_rewrite_the_marker_in_the_source(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "- [ ] Open\n- [x] Done\n", &mut visual_cx);

        assert!(set_task_checked(&preview, 2..5, true, &mut visual_cx));
        assert!(set_task_checked(&preview, 13..16, false, &mut visual_cx));

        let expected = "- [x] Open\n- [ ] Done\n";
        assert_eq!(buffer_text(&tab, &mut visual_cx), expected);
        assert_eq!(
            preview_source(&preview, &mut visual_cx),
            expected,
            "the edit emits a change, so the preview follows it"
        );
    }

    #[gpui_kit::test]
    fn task_toggles_keep_the_editor_selection(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "- [ ] Open\nmore text\n", &mut visual_cx);
        let content = visual_cx.update(|_window, cx| {
            tab.read(cx)
                .as_editor()
                .expect("editor tab")
                .content
                .clone()
        });
        visual_cx.update(|_window, cx| {
            content.update(cx, |state, cx| state.set_selected_range(11..15, cx));
        });

        assert!(set_task_checked(&preview, 2..5, true, &mut visual_cx));

        assert_eq!(
            visual_cx.update(|_window, cx| content.read(cx).selected_range()),
            11..15
        );
    }

    #[gpui_kit::test]
    fn task_toggles_map_directly_past_local_images(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        let dir = std::env::temp_dir().join("fulgur_preview_task_docs");
        visual_cx.update(|_window, cx| {
            tab.update(cx, |tab, cx| {
                if let Some(editor_tab) = tab.as_editor_mut() {
                    editor_tab.location = TabLocation::Local(dir.join("notes.md"));
                }
                cx.notify();
            });
        });
        let source = "![logo](logo.png)\n\n- [ ] Task\n";
        replace_buffer(&tab, source, &mut visual_cx);
        let preview_text = preview_source(&preview, &mut visual_cx);
        assert_eq!(
            preview_text, source,
            "image paths are resolved at render, not in the text"
        );
        let marker = preview_text.find("[ ]").expect("expected a task marker");

        assert!(set_task_checked(
            &preview,
            marker..marker + 3,
            true,
            &mut visual_cx
        ));

        assert_eq!(
            buffer_text(&tab, &mut visual_cx),
            "![logo](logo.png)\n\n- [x] Task\n"
        );
    }

    #[gpui_kit::test]
    fn task_toggles_leave_a_read_only_source_untouched(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "- [ ] Open\n", &mut visual_cx);
        visual_cx.update(|_window, cx| {
            tab.update(cx, |tab, cx| {
                tab.as_editor_mut().expect("editor tab").make_read_only(cx);
            });
        });

        assert!(!visual_cx.update(|_window, cx| preview.read(cx).accepts_task_toggles(cx)));
        assert!(!set_task_checked(&preview, 2..5, true, &mut visual_cx));
        assert_eq!(buffer_text(&tab, &mut visual_cx), "- [ ] Open\n");
    }

    #[gpui_kit::test]
    fn task_toggles_ignore_a_stale_marker(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "- [x] Done\n", &mut visual_cx);

        assert!(
            !set_task_checked(&preview, 2..5, true, &mut visual_cx),
            "the task is already checked"
        );
        assert!(
            !set_task_checked(&preview, 0..3, false, &mut visual_cx),
            "the range does not hold a marker"
        );
        assert!(
            !set_task_checked(&preview, 40..43, false, &mut visual_cx),
            "the range is past the end of the buffer"
        );
        assert_eq!(buffer_text(&tab, &mut visual_cx), "- [x] Done\n");
    }

    #[gpui_kit::test]
    fn typing_in_the_source_updates_the_preview(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        visual_cx.update(|window, cx| {
            let content = tab
                .read(cx)
                .as_editor()
                .expect("editor tab")
                .content
                .clone();
            content.update(cx, |state, cx| state.insert("# Typed", window, cx));
        });
        assert_eq!(preview_source(&preview, &mut visual_cx), "# Typed");
    }

    #[gpui_kit::test]
    fn programmatic_replacement_updates_the_preview(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "# Reloaded", &mut visual_cx);
        assert_eq!(preview_source(&preview, &mut visual_cx), "# Reloaded");
    }

    #[gpui_kit::test]
    fn moving_the_source_file_moves_the_image_base_dir(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "![logo](logo.png)", &mut visual_cx);
        assert_eq!(
            visual_cx.update(|_window, cx| preview.read(cx).base_dir().map(PathBuf::from)),
            None
        );

        let dir = std::env::temp_dir().join("fulgur_preview_source_docs");
        visual_cx.update(|_window, cx| {
            tab.update(cx, |tab, cx| {
                if let Some(editor_tab) = tab.as_editor_mut() {
                    editor_tab.location = TabLocation::Local(dir.join("notes.md"));
                }
                cx.notify();
            });
        });

        visual_cx.run_until_parked();
        assert_eq!(
            visual_cx.update(|_window, cx| preview.read(cx).base_dir().map(PathBuf::from)),
            Some(dir)
        );
    }

    /// Flag the tab as a large file, as `EditorTab::enter_large_file_mode` does.
    fn mark_large_file(tab: &Entity<Tab>, visual_cx: &mut VisualTestContext) {
        visual_cx.update(|_window, cx| {
            tab.update(cx, |tab, _cx| {
                tab.as_editor_mut().expect("editor tab").large_file = true;
            });
        });
    }

    #[gpui_kit::test]
    fn a_source_entering_large_file_mode_stops_feeding_the_preview(cx: &mut TestAppContext) {
        let (tab, preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "# Small", &mut visual_cx);
        assert_eq!(preview_source(&preview, &mut visual_cx), "# Small");

        mark_large_file(&tab, &mut visual_cx);
        replace_buffer(&tab, "# Grown", &mut visual_cx);
        assert_eq!(
            preview_source(&preview, &mut visual_cx),
            LARGE_FILE_PLACEHOLDER
        );

        replace_buffer(&tab, "# Edited", &mut visual_cx);
        assert_eq!(
            preview_source(&preview, &mut visual_cx),
            LARGE_FILE_PLACEHOLDER,
            "later edits must not reach the preview either"
        );
    }

    #[gpui_kit::test]
    fn a_preview_created_for_a_large_file_shows_the_placeholder(cx: &mut TestAppContext) {
        let (tab, _preview, _fulgur, mut visual_cx) = preview_of_active_tab(cx);
        replace_buffer(&tab, "# Large", &mut visual_cx);
        mark_large_file(&tab, &mut visual_cx);

        let preview = visual_cx.update(|_window, cx| {
            MarkdownPreviewSource::for_editor_tab(&tab, cx).expect("expected an editor tab")
        });

        assert_eq!(
            preview_source(&preview, &mut visual_cx),
            LARGE_FILE_PLACEHOLDER
        );
    }
}
