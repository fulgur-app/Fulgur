//! Keeps a Markdown preview's rendered text in step with its source editor tab.

mod task_toggle;
#[cfg(all(test, feature = "gpui-test-support"))]
pub(crate) mod test_helpers;
#[cfg(all(test, feature = "gpui-test-support"))]
mod tests;

use crate::fulgur::i18n::ts;
use crate::fulgur::shared_state::SharedAppState;
use crate::fulgur::tab::Tab;
use crate::fulgur::ui::tabs::tab::TabId;
use gpui_kit::component::input::{EditorState, InputEvent};
use gpui_kit::component::text::TextViewState;
use gpui_kit::{App, AppContext, Context, Entity, SharedString, Subscription, WeakEntity};
use std::path::{Path, PathBuf};

/// Word the Markdown shown instead of the preview of a source in large-file mode.
///
/// ### Returns
/// - `String`: The message in the active language, in italics
pub(crate) fn large_file_placeholder() -> String {
    format!("*{}*", ts!("markdown_preview.file_too_large"))
}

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
    _subscriptions: [Subscription; 3],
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
            let watched_content = content.downgrade();
            let subscriptions = [
                cx.subscribe(&content, |this: &mut Self, content, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.refresh(&content, cx);
                    }
                }),
                cx.observe(source_tab, |this: &mut Self, source_tab, cx| {
                    this.follow_source_location(&source_tab, cx);
                }),
                // The placeholder is worded when pushed: a language switch must push it again.
                cx.observe_global::<SharedAppState>(move |this: &mut Self, cx| {
                    if this.source_is_large_file(cx)
                        && let Some(content) = watched_content.upgrade()
                    {
                        this.refresh(&content, cx);
                    }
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
            large_file_placeholder()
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
