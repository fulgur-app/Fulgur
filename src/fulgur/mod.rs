mod content_area;
pub mod files;
pub mod i18n;
pub mod languages;
mod lifecycle;
mod render;
pub mod settings;
pub mod shared_state;
pub mod state;
pub mod sync;
pub(crate) mod ui;
pub mod utils;
pub mod window_manager;

pub use lifecycle::WindowInit;

use crate::fulgur::files::{
    file_operations::{PendingRemoteOpenOutcome, QueuedSave},
    file_watcher::FileWatchState,
};
use gpui_kit::component::{input::InputState, menu::PopupMenu};
use gpui_kit::{Entity, FocusHandle, Pixels, Point, Subscription, WindowId};
use settings::Settings;
use std::{
    collections::HashMap, collections::HashSet, collections::VecDeque, path::PathBuf, sync::Arc,
    sync::atomic::AtomicBool,
};
use sync::ssh::url::RemoteSpec;
use tab::{Tab, TabId};
use ui::log_view::LogTailState;
use ui::{
    bars::color_picker_bar::ColorPickerBar,
    bars::csv_toolbar::CsvToolbar,
    bars::markdown_toolbar::MarkdownToolbar,
    bars::status_bar::StatusBar,
    bars::titlebar::CustomTitleBar,
    command_palette::CommandPalette,
    dialogs::application_close::SaveWait,
    tabs::{editor_tab, tab, tab_bar::TabBar},
};

// Re-export so descendant modules can keep using `crate::fulgur::themes::...`.
pub(crate) use ui::themes;

/// Close operation deferred until pending local and remote saves finish successfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingSaveCloseAction {
    /// Quit the entire application, once no window has a save in flight.
    Quit {
        /// Window whose quit request started the wait, which leads the close plan
        initiator: WindowId,
    },
    /// Close only the current window.
    Window,
}

impl PendingSaveCloseAction {
    /// Whether both actions close the same thing, whichever window asked for a quit.
    ///
    /// ### Arguments
    /// - `other`: The action to compare with
    ///
    /// ### Returns
    /// - `true`: Both quit the application, or both close a window
    /// - `false`: One quits the application and the other closes a window
    fn has_same_scope(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

pub struct Fulgur {
    // Identity of this window in the state database, stable across restarts
    persistent_window_id: i64,
    pub window_id: WindowId,                          // The ID of this window
    focus_handle: FocusHandle,                        // The focus handle for the application
    title_bar: Entity<CustomTitleBar>,                // The title bar of the application
    pub(crate) tabs: Vec<Entity<Tab>>, // The tabs in the application, each its own entity
    active_tab_id: Option<TabId>,      // Stable ID of the active tab
    next_tab_id: TabId,                // The next tab ID
    markdown_toolbar: Entity<MarkdownToolbar>, // The markdown formatting toolbar view (acts directly on the active editor, emits no events)
    csv_toolbar: Entity<CsvToolbar>, // The CSV structural-edit toolbar view (acts directly on the active tab's table, emits no events)
    color_picker_bar: Entity<ColorPickerBar>, // The color picker bar view (owns the picker widget and its three text inputs)
    _color_picker_bar_subscription: Subscription, // Routes ColorPickerBarEvent from the color picker bar to window-level handlers
    pub jump_to_line_input: Entity<InputState>,   // Input for jumping to a line in the editor
    pub rename_tab_input: Entity<InputState>,     // Input for renaming an unsaved tab
    pending_jump: Option<editor_tab::Jump>,       // Pending jump to line action
    pub settings: Settings, // The settings for the application (local snapshot, refreshed by the SharedAppState observer)
    _shared_state_observation: Subscription, // Global observer keeping the local settings snapshot in sync with SharedAppState and applying editor settings to tabs
    log_tail_state: HashMap<TabId, LogTailState>, // Per-log-tab tail bookkeeping (consumed byte offset and file identity) keyed by tab id
    log_tail_cancel: HashMap<TabId, Arc<AtomicBool>>, // Cancellation flag for the per-active-log-tab poll task keyed by tab id
    pub file_watch_state: FileWatchState, // File watching state for external file change detection
    save_failed_once: bool, // Flag: the last close-time session save failed, so the next close or quit attempt is forced
    pub share_sheet_state: Option<Arc<ui::sheets::share_file::ShareSheetState>>, // When Some, a share sheet is open and devices are being fetched per profile
    cached_window_bounds: Option<state::SerializedWindowBounds>, // Cached window bounds for cross-window saves
    font_select_subscription: Option<Subscription>, // Subscription for font family selection events (set when settings tab is opened)
    editor_context_menu: Option<(Point<Pixels>, Entity<PopupMenu>)>, // Custom right-click context menu for the editor and markdown preview
    editor_context_menu_subscription: Option<Subscription>, // Subscription to clear editor_context_menu on dismiss
    markdown_preview_focus: FocusHandle, // Stable dispatch target for the markdown preview context menu (Copy / Select All)
    markdown_panel_preview:
        Option<Entity<crate::fulgur::ui::tabs::markdown_preview_source::MarkdownPreviewSource>>, // Preview source backing the inline markdown preview panel, bound lazily on render to the tab showing it
    status_bar: Entity<StatusBar>, // The status bar view at the bottom of the window
    _status_bar_subscription: Subscription, // Routes StatusBarEvent from the status bar to window-level handlers
    tab_bar: Entity<TabBar>,                // The tab bar view at the top of the window
    _tab_bar_subscription: Subscription, // Routes TabBarEvent from the tab bar to window-level handlers
    command_palette: Entity<CommandPalette>, // The command palette, opened on demand over the window
    _command_palette_subscription: Subscription, // Routes CommandPaletteEvent from the palette to window-level handlers
    pending_remote_open: Arc<parking_lot::Mutex<Vec<PendingRemoteOpenOutcome>>>, // Queue for SSH background threads to deliver loaded remote files
    next_remote_request_id: u64, // Monotonic identifier for remote open/save operations targeting existing tabs
    latest_remote_open_request_by_tab: HashMap<TabId, u64>, // Latest remote-open request id expected per tab id
    latest_remote_save_request_by_tab: HashMap<TabId, u64>, // Latest remote-save request id expected per tab id
    inflight_remote_saves: HashMap<u64, RemoteSpec>, // Destination of each remote save whose worker is still running, keyed by request id; unlike the latest request per tab, an entry outlives a cancel, a newer save and its tab
    last_failed_remote_open_url: Option<String>, // Last attempted remote URL kept for retry prefill after connection/open failures
    inflight_content_loads: HashSet<TabId>, // Restored placeholder tabs whose content is being fetched (local read or remote reconnect)
    inflight_saves: HashMap<TabId, PathBuf>, // Destination path of each background local-file write in flight, keyed by tab id; guards against overlapping saves and suppresses self-save watcher events
    queued_saves: HashMap<TabId, VecDeque<QueuedSave>>, // Saves requested while the tab already had a local write in flight, run in order once it completes
    pending_save_tab_closes: HashSet<TabId>, // Tabs whose close request is waiting for a background save to finish
    pending_save_close_action: Option<PendingSaveCloseAction>, // App/window close request waiting for every background save in this window
    save_wait: Option<SaveWait>, // Set while this window prompts about a close waiting for saves; dropping it dismisses the prompt
    pending_initial_active_tab: Option<TabId>, // Active tab to re-activate after first render so dialogs can open safely
    has_rendered_once: bool, // Tracks first render completion for startup actions that require mounted Root layers
    #[cfg(feature = "fps-hud")]
    fps_hud_visible: bool, // Whether this window shows the debug performance HUD
}
