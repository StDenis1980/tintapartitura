//! macOS open-documents and quit Apple events.
//!
//! Finder double-clicks, Open With, drops on the Dock icon and `open -a "Tinta Partitura" file`
//! don't pass paths on the command line: LaunchServices sends the running (or just-launched) app
//! a `kAEOpenDocuments` Apple event. winit doesn't handle it, and handling it ourselves needs
//! `unsafe`, so the audited `fmv-macos-events` crate registers the handler before Finder's launch
//! event and leaves winit's delegate alone. The window polls [`AppleEvents::drain`] every frame.

use fmv_macos_events::{Event, Inbox, Registration};

/// Keeps the Apple-event handlers registered; hold it until the event loop returns.
pub struct AppleEvents {
    _registration: Registration,
    inbox: Inbox,
}

impl AppleEvents {
    /// Registers the handlers. Call on the main thread before the event loop starts, so the event
    /// that launched the app (a Finder double-click) is caught too.
    pub fn install() -> Self {
        let (registration, inbox) = Registration::install();
        Self {
            _registration: registration,
            inbox,
        }
    }

    /// Wakes the window when an event arrives while it is idle.
    pub fn connect(&self, ctx: &eframe::egui::Context) {
        let wake = ctx.clone();
        self.inbox.set_wake(move || wake.request_repaint());
    }

    pub fn drain(&self) -> Vec<Event> {
        self.inbox.drain()
    }
}
