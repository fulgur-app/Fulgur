use gpui_kit::{Entity, Subscription};

/// A bar stored on its editor tab, with the subscription routing its events to the window
pub(crate) struct OwnedBar<B> {
    pub(crate) bar: Entity<B>,
    _events: Subscription,
}

impl<B> OwnedBar<B> {
    /// Pair a bar with the subscription delivering its events
    ///
    /// ### Arguments
    /// - `bar`: The tab's bar
    /// - `events`: The subscription routing the bar's events to the owning window
    ///
    /// ### Returns
    /// - `OwnedBar`: The bar ready to be stored on its tab
    pub(crate) fn new(bar: Entity<B>, events: Subscription) -> Self {
        Self {
            bar,
            _events: events,
        }
    }
}
