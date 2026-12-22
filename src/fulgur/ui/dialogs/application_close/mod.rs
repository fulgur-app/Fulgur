mod finish;
mod warning_dialog;

use gpui_kit::{App, Context, WindowId};

use crate::fulgur::Fulgur;
use crate::fulgur::ui::tabs::editor_tab::ContentRevision;
use crate::fulgur::ui::tabs::tab::TabId;
use crate::fulgur::window_manager::WindowManager;

/// What a close plan closes once every large-file warning is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CloseScope {
    /// Quit the application, warning about the tabs of every window.
    Application,
    /// Close only the initiating window, warning about its own tabs.
    Window,
}

/// Stable identity and content revision for one large-file close warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LargeFileCloseTarget {
    window_id: WindowId,
    tab_id: TabId,
    revision: ContentRevision,
}

/// State carried through a sequence of large-file close warnings.
#[derive(Debug, Clone)]
struct ClosePlan {
    initiator_window_id: WindowId,
    scope: CloseScope,
    remaining: Vec<LargeFileCloseTarget>,
    discarded: Vec<LargeFileCloseTarget>,
    exit_confirmed: bool,
}

impl ClosePlan {
    /// Create a close plan for the window that requested the close.
    ///
    /// ### Arguments
    /// - `initiator_window_id`: Stable id of the window that requested the close
    /// - `scope`: Whether the plan quits the application or closes that window
    ///
    /// ### Returns
    /// - `ClosePlan`: An empty plan ready for target collection
    fn new(initiator_window_id: WindowId, scope: CloseScope) -> Self {
        Self {
            initiator_window_id,
            scope,
            remaining: Vec::new(),
            discarded: Vec::new(),
            exit_confirmed: false,
        }
    }
}

impl Fulgur {
    /// Start a close plan for this window outside the current entity update.
    ///
    /// ### Arguments
    /// - `scope`: Whether the plan quits the application or closes this window
    /// - `cx`: The window entity context
    pub(crate) fn start_close_plan(&self, scope: CloseScope, cx: &mut Context<Self>) {
        let plan = ClosePlan::new(self.window_id, scope);
        cx.defer(move |cx| Self::drive_close_plan(plan, cx));
    }

    /// Start an application close plan led by `initiator`, outside the current
    /// entity update.
    ///
    /// ### Arguments
    /// - `initiator`: Window whose quit request leads the plan, even when
    ///   another window resumes the quit after its saves resolve
    /// - `cx`: The application context
    pub(crate) fn start_application_close_plan(initiator: WindowId, cx: &mut App) {
        let plan = ClosePlan::new(initiator, CloseScope::Application);
        cx.defer(move |cx| Self::drive_close_plan(plan, cx));
    }

    /// Describe one tab if it currently needs a large-file close warning.
    ///
    /// ### Arguments
    /// - `tab_id`: Stable id of the tab to inspect
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some(LargeFileCloseTarget)`: Stable window/tab identity and current revision
    /// - `None`: The tab is absent or does not need a warning
    fn large_file_close_target(&self, tab_id: TabId, cx: &App) -> Option<LargeFileCloseTarget> {
        let tab = self.tab_entity_of(tab_id, cx)?;
        let tab = tab.read(cx);
        let editor_tab = tab.as_editor()?;
        self.editor_needs_large_file_close_warning(editor_tab, cx)
            .then(|| LargeFileCloseTarget {
                window_id: self.window_id,
                tab_id,
                revision: editor_tab.content_revision(cx),
            })
    }

    /// Collect every tab in this window whose buffer is too large to persist.
    ///
    /// ### Arguments
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<LargeFileCloseTarget>`: Warning targets in tab order
    fn large_file_close_targets(&self, cx: &App) -> Vec<LargeFileCloseTarget> {
        self.tabs
            .iter()
            .filter_map(|tab| self.large_file_close_target(tab.read(cx).id(), cx))
            .collect()
    }

    /// Continue a close plan outside any entity update.
    ///
    /// The plan is revalidated whenever its current queue is exhausted. A
    /// discarded revision is exempted only while that exact content remains.
    ///
    /// ### Arguments
    /// - `plan`: Close decisions and warning targets collected so far
    /// - `cx`: The application context
    fn drive_close_plan(mut plan: ClosePlan, cx: &mut App) {
        while let Some(candidate) = plan.remaining.first().copied() {
            plan.remaining.remove(0);
            let Some((entity, handle, target)) =
                Self::resolve_close_target(candidate.window_id, candidate.tab_id, cx)
            else {
                continue;
            };
            let dispatched_plan = plan.clone();
            if handle
                .update(cx, |_, window, cx| {
                    entity.update(cx, |this, cx| {
                        if let Some(index) = this.tab_index_of(target.tab_id, cx) {
                            this.set_active_tab(index, window, cx);
                        }
                        this.show_large_file_close_dialog(target, dispatched_plan, window, cx);
                    });
                    window.activate_window();
                })
                .is_ok()
            {
                return;
            }
        }

        let unresolved = Self::collect_close_targets(&plan, cx)
            .into_iter()
            .filter(|target| !plan.discarded.contains(target))
            .collect::<Vec<_>>();
        if !unresolved.is_empty() {
            plan.remaining = unresolved;
            Self::drive_close_plan(plan, cx);
            return;
        }

        Self::finish_close_plan(plan, cx);
    }

    /// List the registered windows a close plan covers, the initiating window first.
    ///
    /// ### Arguments
    /// - `plan`: The plan whose scope selects the windows
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<WindowId>`: Window ids in prompt order
    fn close_plan_window_ids(plan: &ClosePlan, cx: &App) -> Vec<WindowId> {
        let mut window_ids = cx.global::<WindowManager>().get_all_window_ids();
        if plan.scope == CloseScope::Window {
            window_ids.retain(|window_id| *window_id == plan.initiator_window_id);
        }
        window_ids
            .sort_by_key(|window_id| (*window_id != plan.initiator_window_id, window_id.as_u64()));
        window_ids
    }

    /// Collect warning targets from every live window the plan covers.
    ///
    /// ### Arguments
    /// - `plan`: The plan whose scope selects the windows
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Vec<LargeFileCloseTarget>`: All current warning targets, grouped by window
    fn collect_close_targets(plan: &ClosePlan, cx: &App) -> Vec<LargeFileCloseTarget> {
        let manager = cx.global::<WindowManager>();
        let live_window_ids = cx
            .windows()
            .into_iter()
            .map(|handle| handle.window_id())
            .collect::<Vec<_>>();
        Self::close_plan_window_ids(plan, cx)
            .into_iter()
            .filter(|window_id| live_window_ids.contains(window_id))
            .filter_map(|window_id| manager.get_window(window_id)?.upgrade())
            .flat_map(|entity| entity.read(cx).large_file_close_targets(cx))
            .collect()
    }

    /// Resolve a live window and refresh a queued tab's content revision.
    ///
    /// ### Arguments
    /// - `window_id`: Stable id of the owning window
    /// - `tab_id`: Stable id of the tab
    /// - `cx`: The application context
    ///
    /// ### Returns
    /// - `Some((Entity, AnyWindowHandle, LargeFileCloseTarget))`: Live warning target
    /// - `None`: The window/tab disappeared or no longer needs a warning
    fn resolve_close_target(
        window_id: WindowId,
        tab_id: TabId,
        cx: &App,
    ) -> Option<(
        gpui_kit::Entity<Fulgur>,
        gpui_kit::AnyWindowHandle,
        LargeFileCloseTarget,
    )> {
        let entity = cx
            .global::<WindowManager>()
            .get_window(window_id)?
            .upgrade()?;
        let target = entity.read(cx).large_file_close_target(tab_id, cx)?;
        let handle = cx
            .windows()
            .into_iter()
            .find(|handle| handle.window_id() == window_id)?;
        Some((entity, handle, target))
    }
}
