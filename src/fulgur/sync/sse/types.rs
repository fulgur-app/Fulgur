use crate::fulgur::utils::worker::Worker;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use serde::Serialize;
use std::time::Duration;

/// Maximum time a dropped SSE worker is joined before being detached.
pub const SSE_WORKER_JOIN_TIMEOUT: Duration = Duration::from_secs(5);

/// Server-Sent Events state for sync functionality
pub struct SseState {
    pub sse_events: Option<UnboundedReceiver<SseEvent>>,
    pub sse_event_tx: Option<UnboundedSender<SseEvent>>,
    pub worker: Option<Worker>,
}

impl Default for SseState {
    /// Create a new `SseState` with all fields initialized to default/empty values
    ///
    /// ### Returns
    /// `Self`: A new `SseState`
    fn default() -> Self {
        Self::new()
    }
}

impl SseState {
    /// Create a new `SseState` with all fields initialized to None
    ///
    /// ### Returns
    /// `Self`: a new `SseState`
    #[must_use]
    pub fn new() -> Self {
        Self {
            sse_events: None,
            sse_event_tx: None,
            worker: None,
        }
    }

    /// Create a new `SseState` that already owns a live event channel.
    ///
    /// ### Returns
    /// `Self`: a new `SseState` with `sse_event_tx`/`sse_events` wired up.
    #[must_use]
    pub fn with_channel() -> Self {
        let (sse_tx, sse_rx) = unbounded();
        Self {
            sse_events: Some(sse_rx),
            sse_event_tx: Some(sse_tx),
            worker: None,
        }
    }
}

/// Heartbeat event data sent by SSE to keep connection alive
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HeartbeatData {
    pub timestamp: String,
}

/// Lightweight share notification carried over SSE.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ShareNotification {
    pub share_id: String,
}

/// SSE Event types that can be received from the server
#[derive(Debug, Clone)]
pub enum SseEvent {
    /// Heartbeat event to keep connection alive (sent every ~30s)
    Heartbeat { timestamp: String },
    /// File share notification with full share details
    ShareAvailable(ShareNotification),
    /// Snapshot of pending shares the server sends right after the handshake.
    PendingSharesSnapshot,
    /// The worker changed the profile's connection status.
    ConnectionStatusChanged,
    /// Shares were queued outside a doorbell (initial sync, reconnect catch-up)
    /// or a decryption pass ended: share delivery has work to look at.
    ShareQueueChanged,
    /// Error event for connection or parsing errors
    Error(String),
}

impl SseEvent {
    /// Parse an SSE event from the event type and data
    ///
    /// ### Arguments
    /// - `event_type`: The SSE event type (e.g., "heartbeat", "`share_available`")
    /// - `data`: The JSON data for the event
    ///
    /// ### Returns
    /// - `SseEvent`: The parsed event
    #[must_use]
    pub fn parse(event_type: &str, data: &str) -> Self {
        match event_type {
            "heartbeat" => match serde_json::from_str::<HeartbeatData>(data) {
                Ok(hb) => SseEvent::Heartbeat {
                    timestamp: hb.timestamp,
                },
                Err(e) => {
                    log::warn!("Failed to parse heartbeat: {e}");
                    SseEvent::Heartbeat {
                        timestamp: String::new(),
                    }
                }
            },
            "share_available" => match serde_json::from_str::<ShareNotification>(data) {
                Ok(notification) => SseEvent::ShareAvailable(notification),
                Err(e) => {
                    log::error!("Failed to parse share notification: {e}");
                    SseEvent::Error(format!("Invalid share notification: {e}"))
                }
            },
            "pending_shares" => SseEvent::PendingSharesSnapshot,
            "" => {
                log::error!("Unknown event with no event type");
                SseEvent::Error("Unknown event with no event type".to_string())
            }
            _ => {
                log::warn!("Unknown SSE event type: {event_type}");
                SseEvent::Error(format!("Unknown event type: {event_type}"))
            }
        }
    }
}
