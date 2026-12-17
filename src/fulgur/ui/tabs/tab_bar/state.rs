use crate::fulgur::{
    Fulgur,
    editor_tab::EditorTab,
    i18n::ts,
    sync::share::ShareOrigin,
    tab::{Tab, TabId},
    ui::components_utils::{format_file_size, format_local_datetime, format_system_time},
    ui::tabs::editor_tab::TabLocation,
    ui::tabs::tab_drag::DraggedTab,
    window_manager::WindowManager,
};
use gpui_kit::{
    App, Context, Entity, EventEmitter, ScrollHandle, SharedString, WeakEntity, Window, WindowId,
};
use std::collections::HashMap;

/// The tab bar at the top of the window, rendered as its own entity
pub(crate) struct TabBar {
    pub(super) fulgur: WeakEntity<Fulgur>,
    pub(super) scroll_handle: ScrollHandle,
    pub(super) drag_ghost: Option<(usize, DraggedTab)>,
    pub(super) pending_scroll: Option<TabId>,
    /// Set while a left button press that started on the trailing strip may still
    /// turn into a window move; only used by the unified title bar layout.
    pub(super) should_move_window: bool,
}

/// Text of a tab's hover tooltip
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TabTooltipContent {
    /// First line, shown in bold next to the file icon
    pub header: String,
    /// Secondary facts, shown on one muted line below the header
    pub details: Vec<String>,
}

/// What a tab's hover tooltip describes
enum TooltipSubject<'a> {
    /// A received share not saved yet
    Share(&'a ShareOrigin),
    /// A local file, by its UTF-8 path
    LocalFile(&'a str),
}

/// Typed events emitted by the tab bar toward the owning `Fulgur` window
#[derive(Clone)]
pub(crate) enum TabBarEvent {
    NewTab,
    OpenFile,
    OpenPath,
    SaveFile,
    SaveFileAs,
    Activate(TabId),
    Close(TabId),
    Drop { dragged: DraggedTab, slot: usize },
}

impl EventEmitter<TabBarEvent> for TabBar {}

impl crate::fulgur::ui::window_drag::WindowDragState for TabBar {
    /// Access the window move latch armed by the trailing strip
    ///
    /// ### Returns
    /// - `&mut bool`: The latch backing the unified title bar drag region
    fn window_drag_armed(&mut self) -> &mut bool {
        &mut self.should_move_window
    }
}

impl TabBar {
    /// Create a new tab bar view
    ///
    /// ### Arguments
    /// - `fulgur`: Weak handle to the owning window entity the bar reads its tabs from
    ///
    /// ### Returns
    /// - `TabBar`: The new tab bar view
    pub(crate) fn new(fulgur: WeakEntity<Fulgur>) -> Self {
        Self {
            fulgur,
            scroll_handle: ScrollHandle::new(),
            drag_ghost: None,
            pending_scroll: None,
            should_move_window: false,
        }
    }

    /// Request a deferred scroll to the given tab
    ///
    /// ### Arguments
    /// - `tab_id`: The tab to scroll into view
    /// - `cx`: The tab bar context
    pub(crate) fn request_scroll_to(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.pending_scroll = Some(tab_id);
        cx.notify();
    }

    /// Resolve a pending scroll request once layout bounds are available
    ///
    /// ### Arguments
    /// - `fulgur_entity`: The owning window entity used to resolve the tab position
    /// - `cx`: The tab bar context
    pub(super) fn process_pending_scroll(
        &mut self,
        fulgur_entity: &Entity<Fulgur>,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab_id) = self.pending_scroll {
            let Some(index) = fulgur_entity.read(cx).tab_index_of(tab_id, cx) else {
                self.pending_scroll = None;
                return;
            };
            if self.scroll_handle.bounds_for_item(0).is_some() {
                self.scroll_handle.scroll_to_item(index);
                self.pending_scroll = None;
            } else {
                cx.notify();
            }
        }
    }

    /// Build a per-filename tab count map for disambiguation.
    ///
    /// ### Arguments
    /// - `tabs`: The open tabs to count filenames over
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `HashMap<String, usize>`: Map of filename to number of open tabs with that filename
    pub(crate) fn build_tab_filename_counts(
        tabs: &[gpui_kit::Entity<Tab>],
        cx: &gpui_kit::App,
    ) -> HashMap<String, usize> {
        let mut filename_counts = HashMap::new();
        for tab in tabs {
            if let Some(editor_tab) = tab.read(cx).as_editor()
                && let Some(path) = editor_tab.file_path()
                && let Some(filename) = path.file_name().and_then(|n| n.to_str())
            {
                *filename_counts.entry(filename.to_string()).or_insert(0) += 1;
            }
        }
        filename_counts
    }

    /// Get the display title for a tab, including parent folder when duplicated.
    ///
    /// ### Arguments
    /// - `tab`: The tab to get the title for
    /// - `filename_counts`: Precomputed filename frequencies for all open tabs
    /// - `cx`: The application context, used to read a preview's source tab
    ///
    /// ### Returns
    /// - `(String, Option<String>)`: A tuple of (filename, optional parent folder)
    pub(crate) fn get_tab_display_title(
        tab: &Tab,
        filename_counts: &HashMap<String, usize>,
        cx: &App,
    ) -> (String, Option<String>) {
        let base_title = tab.title(cx);
        if let Some(editor_tab) = tab.as_editor()
            && let Some(path) = editor_tab.file_path()
        {
            let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let duplicate_count = filename_counts.get(filename).copied().unwrap_or(0);
            if duplicate_count > 1
                && let Some(parent) = path.parent()
                && let Some(parent_name) = parent.file_name().and_then(|n| n.to_str())
            {
                return (filename.to_string(), Some(format!("../{parent_name}")));
            }

            return (filename.to_string(), None);
        }
        (base_title.to_string(), None)
    }

    /// Resolve the optional tab badge label for remote editor tabs.
    ///
    /// ### Arguments
    /// - `tab`: The tab to inspect.
    ///
    /// ### Returns
    /// - `Some(SharedString)`: The remote badge, `"R"` in English, when the tab points
    ///   to a remote location.
    /// - `None`: For local, untitled, settings, and markdown preview tabs.
    pub(crate) fn remote_tab_indicator_label(tab: &Tab) -> Option<SharedString> {
        let editor_tab = tab.as_editor()?;
        if matches!(editor_tab.location, TabLocation::Remote(_)) {
            Some(ts!("tab_bar.remote_badge"))
        } else {
            None
        }
    }

    /// Classify what an editor tab's hover tooltip describes, without formatting anything.
    ///
    /// Shared by [`Self::has_tab_tooltip`] and [`Self::tab_tooltip_content`] so the cheap
    /// per-frame check and the hover-time builder can never disagree.
    ///
    /// ### Arguments
    /// - `editor_tab`: The editor tab to classify.
    ///
    /// ### Returns
    /// - `Some(TooltipSubject)`: The received share or the local UTF-8 path to describe.
    /// - `None`: For untitled and remote tabs, and local paths that are not valid UTF-8.
    fn tooltip_subject(editor_tab: &EditorTab) -> Option<TooltipSubject<'_>> {
        if let Some(origin) = editor_tab.location.share_origin() {
            return Some(TooltipSubject::Share(origin));
        }
        editor_tab
            .file_path()?
            .to_str()
            .map(TooltipSubject::LocalFile)
    }

    /// Tell whether a tab has a hover tooltip, without building its text.
    ///
    /// ### Arguments
    /// - `tab`: The tab to inspect.
    ///
    /// ### Returns
    /// - `bool`: `true` exactly when [`Self::tab_tooltip_content`] returns `Some`.
    pub(crate) fn has_tab_tooltip(tab: &Tab) -> bool {
        tab.as_editor().and_then(Self::tooltip_subject).is_some()
    }

    /// Build the hover tooltip text of a tab.
    ///
    /// ### Arguments
    /// - `tab`: The tab to describe.
    ///
    /// ### Returns
    /// - `Some(TabTooltipContent)`: For a local file, its path with its size and last
    ///   modification date; for a received share not saved yet, its title with the received
    ///   size, the sending device and the share date.
    /// - `None`: For untitled, remote, settings, and markdown preview tabs.
    pub(crate) fn tab_tooltip_content(tab: &Tab) -> Option<TabTooltipContent> {
        let editor_tab = tab.as_editor()?;
        match Self::tooltip_subject(editor_tab)? {
            TooltipSubject::Share(origin) => {
                let sender = origin
                    .source_device_name
                    .as_deref()
                    .map_or_else(|| ts!("tab_bar.tooltip.unknown_device"), SharedString::from);
                let details = [
                    Some(ts!(
                        "tab_bar.tooltip.size",
                        size = format_file_size(origin.size_bytes)
                    )),
                    Some(ts!("tab_bar.tooltip.shared_by", device = sender)),
                    origin
                        .shared_at
                        .and_then(format_local_datetime)
                        .map(|shared_at| ts!("tab_bar.tooltip.shared_on", date = shared_at)),
                ];
                Some(TabTooltipContent {
                    header: editor_tab.title.display().to_string(),
                    details: details.into_iter().flatten().map(String::from).collect(),
                })
            }
            TooltipSubject::LocalFile(path) => {
                let details = [
                    editor_tab
                        .file_size_bytes
                        .map(|size| ts!("tab_bar.tooltip.size", size = format_file_size(size))),
                    editor_tab
                        .file_last_modified
                        .and_then(format_system_time)
                        .map(|date| ts!("tab_bar.tooltip.last_modified", date = date)),
                ];
                Some(TabTooltipContent {
                    header: path.to_string(),
                    details: details.into_iter().flatten().map(String::from).collect(),
                })
            }
        }
    }

    /// Build the hover tooltip text of a tab looked up by id when the tooltip opens.
    ///
    /// ### Arguments
    /// - `fulgur`: The window owning the tab.
    /// - `tab_id`: The tab to describe.
    /// - `cx`: The application context.
    ///
    /// ### Returns
    /// - `Some(TabTooltipContent)`: The tab's tooltip text, as [`Self::tab_tooltip_content`].
    /// - `None`: The window or the tab is gone, or the tab has no tooltip.
    pub(super) fn resolve_tab_tooltip_content(
        fulgur: &WeakEntity<Fulgur>,
        tab_id: TabId,
        cx: &App,
    ) -> Option<TabTooltipContent> {
        let tab = fulgur.upgrade()?.read(cx).tab_entity_of(tab_id, cx)?;
        Self::tab_tooltip_content(tab.read(cx))
    }

    /// List the other open windows a tab can be sent to.
    ///
    /// ### Arguments
    /// - `current_window_id`: The window the tab currently lives in, left out of the list.
    /// - `cx`: The application context.
    ///
    /// ### Returns
    /// - `Vec<(String, WeakEntity<Fulgur>)>`: The display name and handle of every other window.
    pub(super) fn other_windows(
        current_window_id: WindowId,
        cx: &App,
    ) -> Vec<(String, WeakEntity<Fulgur>)> {
        let manager = cx.global::<WindowManager>();
        manager
            .get_all_window_ids()
            .into_iter()
            .filter(|id| *id != current_window_id)
            .filter_map(|id| {
                manager
                    .get_window_name(id)
                    .map(std::string::ToString::to_string)
                    .zip(manager.get_window(id))
            })
            .collect()
    }
}

impl Fulgur {
    /// Dispatch a tab bar event to the matching window-level handler
    ///
    /// ### Arguments
    /// - `event`: The tab bar event to handle
    /// - `window`: The window context
    /// - `cx`: The application context
    pub(crate) fn on_tab_bar_event(
        &mut self,
        event: &TabBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TabBarEvent::NewTab => self.new_tab(window, cx),
            TabBarEvent::OpenFile => self.open_file(window, cx),
            TabBarEvent::OpenPath => self.show_open_from_path_dialog(window, cx),
            TabBarEvent::SaveFile => self.save_file(window, cx),
            TabBarEvent::SaveFileAs => self.save_file_as(window, cx),
            TabBarEvent::Activate(tab_id) => {
                if let Some(index) = self.tab_index_of(*tab_id, cx) {
                    self.set_active_tab(index, window, cx);
                }
            }
            TabBarEvent::Close(tab_id) => self.close_tab(*tab_id, window, cx),
            TabBarEvent::Drop { dragged, slot } => {
                self.handle_tab_drop(dragged, *slot, window, cx);
            }
        }
    }

    /// Request a deferred scroll of the tab bar to the given tab
    ///
    /// ### Arguments
    /// - `tab_id`: The tab to scroll into view on the next tab bar render
    /// - `cx`: The application context
    pub(crate) fn request_tab_scroll(&self, tab_id: TabId, cx: &mut gpui_kit::App) {
        self.tab_bar.update(cx, |bar, cx| {
            bar.request_scroll_to(tab_id, cx);
        });
    }
}
