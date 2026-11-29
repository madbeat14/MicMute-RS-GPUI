//! Main-thread UI events.
//!
//! Background threads (audio worker, hotkey loop, tray callbacks) never touch
//! GPUI. They send [`UiEvent`]s through an [`EventSink`]; one `cx.spawn` task
//! drains the receiver on the main thread and applies the events to
//! [`crate::model::MicModel`] and the tray.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

/// A tray command, routed to `crate::tray::handle` on the main thread.
#[derive(Clone, Debug)]
pub enum TrayCmd {
    /// Left mouse button released on the icon.
    LeftClick,
    /// A menu item id (e.g. `"toggle_mute"`, `"mic_default"`, `"mic_<id>"`).
    Menu(String),
}

/// Everything background threads can ask the main thread to do.
#[derive(Clone, Debug)]
pub enum UiEvent {
    /// Periodic state poll from the audio worker (~10 Hz).
    State { muted: bool, peak: f32 },
    /// The audio worker finished a mute change.
    MuteChanged { muted: bool },
    /// The config was written; reload from `AppState`.
    ConfigChanged,
    /// The cached device list was refreshed.
    DevicesChanged,
    /// Keep overlay windows on top (hotkey loop tick).
    ReassertTopmost,
    /// A tray icon/menu interaction.
    Tray(TrayCmd),
}

/// Cloneable, thread-safe sender for [`UiEvent`]s.
///
/// Sending on a closed channel is ignored: the app is already shutting down.
#[derive(Clone)]
pub struct EventSink(UnboundedSender<UiEvent>);

impl EventSink {
    pub fn send(&self, event: UiEvent) {
        if let Err(error) = self.0.unbounded_send(event) {
            tracing::debug!(%error, "UI event channel closed; dropping event");
        }
    }
}

/// Create the event channel. The receiver is drained on the GPUI main thread.
pub fn channel() -> (EventSink, UnboundedReceiver<UiEvent>) {
    let (tx, rx) = unbounded();
    (EventSink(tx), rx)
}
