//! The doorbell in one process: every open device's socket listens on one broadcast.

use pile_protocol::api::Event;
use pile_protocol::device::DeviceId;
use tokio::sync::broadcast;

#[derive(Clone, Debug)]
pub(crate) enum Signal {
    /// An event for everyone but the device it names.
    Event(Event, Option<DeviceId>),
    /// The device was removed: its sockets close.
    HangUp(DeviceId),
}

#[derive(Clone)]
pub struct Hub(broadcast::Sender<Signal>);

impl Hub {
    pub fn new() -> Hub {
        // A socket this far behind is closed; its device reconnects and syncs.
        Hub(broadcast::channel(256).0)
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Signal> {
        self.0.subscribe()
    }
}

impl Default for Hub {
    fn default() -> Self {
        Hub::new()
    }
}

impl pile_server::Bell for Hub {
    fn ring(&self, event: &Event, except: Option<DeviceId>) {
        // Nobody listening is fine.
        let _ = self.0.send(Signal::Event(event.clone(), except));
    }

    fn hang_up(&self, device: DeviceId) {
        let _ = self.0.send(Signal::HangUp(device));
    }
}
