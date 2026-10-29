//! The pile's Durable Object (one per pile, named `pile`): the control plane, `LocalControl`,
//! exactly as the native server runs it in its process, and the doorbell's sockets.
//!
//! **The registry.** Its notes live in the bucket (`s/`, `pile_server::registry`), which is
//! what they are: the bucket takes each note before the object's storage does. Every new
//! instance of the object lists `s/` once and reads only the notes its storage's copy lacks
//! (`LocalControl::load_reconciled`), so a note whose copy was lost (the object reset between
//! the two writes) still counts: a device removed then stays removed. The copy is each note as
//! its own key, `registry/<note>` (a Durable Object's value is at most 128 KiB, which a pile's
//! invites could outgrow, and a new note then writes one row, not them all), and the manifest
//! changes begun and not finished (`pending`). Every request is answered only once the copy
//! holds what it changed, and fails if it can't be stored.
//!
//! **The doorbell.** `/events` takes the socket with the hibernation API
//! (`accept_websocket_with_tags`, tagged with the device, never `accept()`), so an open socket
//! costs nothing while nothing happens, and `ping` is answered `pong` by the runtime without
//! waking the object. The device must still be on the list as the socket is taken. A ring
//! sends the event to every socket but the one whose device caused it; a removed device's
//! sockets are closed (4003, "removed").
//!
//! With the `phase0` feature, `/instance` says which instance answered (made as it's
//! constructed), so the suite can tell an evicted, hibernated object from one kept in memory.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use js_sys::{Object, Reflect, Uint8Array};
use pile_protocol::api::Event;
use pile_protocol::device::DeviceId;
use pile_server::control::{Pending, wire};
use pile_server::registry::Setup;
use pile_server::{Bell, LocalControl};
use wasm_bindgen::{JsCast, JsValue};
use worker::{
    DurableObject, Env, ListOptions, Request, Response, Result, State, WebSocket, WebSocketIncomingMessage,
    WebSocketPair, WebSocketRequestResponsePair, console_error, durable_object,
};

use crate::fetch::now;
use crate::r2::R2;

/// Where each note's copy is kept in the object's storage.
const NOTES: &str = "registry/";
/// Where the manifest changes begun and not yet finished are kept (`Pending`, as JSON).
const PENDING: &str = "pending";
/// The most keys one `put` of the storage takes.
const PUT_AT_ONCE: usize = 128;

type Control = LocalControl<R2, DoBell>;

#[durable_object(websocket)]
pub struct Doorbell {
    inner: Rc<Inner>,
}

struct Inner {
    state: State,
    env: Env,
    /// This instance of the object, made when it's constructed: another instance (after it
    /// was evicted, hibernating) has another.
    #[cfg_attr(not(feature = "phase0"), allow(dead_code))]
    instance: String,
    control: OnceCell<Control>,
    /// Held while the control plane is being loaded, so two requests don't load it twice.
    loading: futures::lock::Mutex<()>,
    /// The notes whose copies are in storage.
    stored: RefCell<BTreeSet<String>>,
    /// The pending changes as storage last took them.
    stored_pending: RefCell<String>,
}

fn state_of(state: &State) -> State {
    State::from(AsRef::<JsValue>::as_ref(state.as_raw()).clone().unchecked_into::<worker_sys::DurableObjectState>())
}

impl Inner {
    /// The control plane, loaded once per instance: the bucket's `s/` is what it is (one
    /// listing), with only the notes the storage's copy lacks read from it, so a note whose
    /// copy was lost (the object reset between the bucket's write and the storage's) still
    /// counts; the pending manifest changes put back (still pending: a Worker's write may yet
    /// land, so each is finished by its end or once the bucket shows it done);
    /// and the setup invite (`PILE_SETUP`) put in if it isn't there.
    async fn control(&self) -> std::result::Result<&Control, String> {
        if let Some(control) = self.control.get() {
            return Ok(control);
        }
        let _one = self.loading.lock().await;
        if let Some(control) = self.control.get() {
            return Ok(control);
        }
        let now = now();
        // Every start of the object is a new epoch of the manifests' generation: a device's
        // generation from before can't be taken for one of this run's.
        let epoch = worker::Date::now().as_millis();
        let bucket = R2::of(&self.env).map_err(|e| e.to_string())?;
        let bell = DoBell(state_of(&self.state));
        let known = self.snapshot().await?;
        let (control, problems) = LocalControl::load_reconciled(bucket, bell, now, epoch, known)
            .await
            .map_err(|e| format!("the bucket's notes didn't load: {e}"))?;
        for problem in problems {
            console_error!("pile: {problem}");
        }
        control.restore_pending(self.pending().await?);
        if let Ok(text) = self.env.secret("PILE_SETUP") {
            match Setup::parse(&text.to_string()) {
                Some(setup) => {
                    if let Err(refused) = control.add_setup(&setup, now).await {
                        return Err(format!("the setup invite didn't go in: {}", refused.message));
                    }
                }
                None => console_error!("pile: PILE_SETUP isn't a setup invite"),
            }
        }
        self.keep(&control).await?;
        Ok(self.control.get_or_init(|| control))
    }

    /// The registry's notes as the storage holds them.
    async fn snapshot(&self) -> std::result::Result<Vec<(String, Vec<u8>)>, String> {
        let listed = self.state.storage().list_with_options(ListOptions::new().prefix(NOTES)).await.map_err(|e| e.to_string())?;
        let mut notes = Vec::new();
        for entry in listed.entries() {
            let entry: js_sys::Array = entry.map_err(|e| format!("{e:?}"))?.unchecked_into();
            let Some(name) = entry.get(0).as_string().and_then(|k| k.strip_prefix(NOTES).map(str::to_owned)) else {
                continue;
            };
            let bytes = Uint8Array::new(&entry.get(1)).to_vec();
            notes.push((name, bytes));
        }
        *self.stored.borrow_mut() = notes.iter().map(|(name, _)| name.clone()).collect();
        Ok(notes)
    }

    /// The pending manifest changes as the storage holds them.
    async fn pending(&self) -> std::result::Result<Vec<Pending>, String> {
        let text: Option<String> = self.state.storage().get(PENDING).await.map_err(|e| e.to_string())?;
        let text = text.unwrap_or_else(|| "[]".into());
        let pending = serde_json::from_str(&text).map_err(|e| format!("the stored pending changes don't read: {e}"))?;
        *self.stored_pending.borrow_mut() = text;
        Ok(pending)
    }

    /// Brings the storage's copy up to the control plane: the notes it doesn't have yet (and
    /// none it has that the registry doesn't: a copy of a note the bucket never took), and the
    /// pending changes as they are. Every request waits for this before it's answered, and
    /// fails if it can't be done: an answer the copy doesn't back would be forgotten by the
    /// next instance.
    async fn keep(&self, control: &Control) -> std::result::Result<(), String> {
        let storage = self.state.storage();
        let failed = |e: worker::Error| format!("the device list's copy wasn't stored: {e}");
        let notes = control.notes().await;
        let (fresh, stale): (Vec<(String, Vec<u8>)>, Vec<String>) = {
            let stored = self.stored.borrow();
            let names: BTreeSet<&String> = notes.iter().map(|(name, _)| name).collect();
            let stale = stored.iter().filter(|name| !names.contains(name)).cloned().collect();
            (notes.into_iter().filter(|(name, _)| !stored.contains(name)).collect(), stale)
        };
        for batch in fresh.chunks(PUT_AT_ONCE) {
            let values = Object::new();
            for (name, bytes) in batch {
                let key = JsValue::from(format!("{NOTES}{name}"));
                Reflect::set(&values, &key, &Uint8Array::from(&bytes[..])).expect("setting a property of a plain object");
            }
            storage.put_multiple_raw(values).await.map_err(failed)?;
            self.stored.borrow_mut().extend(batch.iter().map(|(name, _)| name.clone()));
        }
        for batch in stale.chunks(PUT_AT_ONCE) {
            let keys: Vec<String> = batch.iter().map(|name| format!("{NOTES}{name}")).collect();
            storage.delete_multiple(keys).await.map_err(failed)?;
            let mut stored = self.stored.borrow_mut();
            for name in batch {
                stored.remove(name);
            }
        }
        let pending = serde_json::to_string(&control.pending()).expect("pending changes serialize");
        if *self.stored_pending.borrow() != pending {
            storage.put(PENDING, &pending).await.map_err(failed)?;
            *self.stored_pending.borrow_mut() = pending;
        }
        Ok(())
    }
}

impl DurableObject for Doorbell {
    fn new(state: State, env: Env) -> Self {
        // Answered by the runtime itself, without waking the object: a client's keep-alive.
        match WebSocketRequestResponsePair::new("ping", "pong") {
            Ok(pair) => state.set_websocket_auto_response(&pair),
            Err(e) => console_error!("pile: no ping answer: {e:?}"),
        }
        let instance = format!("{:x}-{:08x}", worker::Date::now().as_millis(), (js_sys::Math::random() * f64::from(u32::MAX)) as u32);
        let inner = Rc::new(Inner {
            state,
            env,
            instance,
            control: OnceCell::new(),
            loading: futures::lock::Mutex::new(()),
            stored: RefCell::new(BTreeSet::new()),
            stored_pending: RefCell::new(String::new()),
        });
        // Loaded before any request is let in. A load that fails (the bucket didn't answer)
        // isn't the object's end: the first request tries again, and fails if it can't.
        let loading = inner.clone();
        let _gate = inner.state.block_concurrency_while(async move {
            if let Err(e) = loading.control().await {
                console_error!("pile: {e}");
            }
            Ok(())
        });
        Doorbell { inner }
    }

    async fn fetch(&self, mut request: Request) -> Result<Response> {
        let url = request.url()?;
        #[cfg(feature = "phase0")]
        if url.path() == "/instance" {
            return Response::ok(self.inner.instance.clone());
        }
        let control = match self.inner.control().await {
            Ok(control) => control,
            Err(e) => return Response::error(format!("the device list didn't load: {e}"), 503),
        };
        if url.path() == "/events" {
            let device = url.query_pairs().find(|(k, _)| k == "device").and_then(|(_, v)| DeviceId::parse(&v));
            let Some(device) = device else {
                return Response::error("which device's doorbell?", 400);
            };
            // Asked here, with nothing awaited between it and the socket's taking: a device
            // removed after the Worker's check and before this is refused, not left listening.
            if !control.is_active(device).await {
                return Response::error("this device isn't one of the pile's", 403);
            }
            let pair = WebSocketPair::new()?;
            self.inner.state.accept_websocket_with_tags(&pair.server, &[&device.to_string()]);
            return Response::from_websocket(pair.client);
        }
        let bytes = request.bytes().await?;
        let answer = wire::answer(control, url.path(), &bytes).await;
        if let Err(e) = self.inner.keep(control).await {
            return Response::error(e, 503);
        }
        match answer {
            Ok(json) => {
                let headers = worker::Headers::new();
                headers.set("Content-Type", "application/json")?;
                Ok(Response::from_bytes(json)?.with_headers(headers))
            }
            Err(e) => Response::error(e, 400),
        }
    }

    /// Devices say nothing on the doorbell but `ping`, which the runtime answers.
    async fn websocket_message(&self, _: WebSocket, _: WebSocketIncomingMessage) -> Result<()> {
        Ok(())
    }

    /// Closes this end too, for runtimes that don't on their own; one already closed refuses,
    /// which is fine.
    async fn websocket_close(&self, socket: WebSocket, _: usize, _: String, _: bool) -> Result<()> {
        let _ = socket.close(Some(1000), Some("bye"));
        Ok(())
    }

    async fn websocket_error(&self, _: WebSocket, _: worker::Error) -> Result<()> {
        Ok(())
    }
}

/// The doorbell: the object's hibernating sockets, each tagged with its device.
pub struct DoBell(State);

impl Bell for DoBell {
    fn ring(&self, event: &Event, except: Option<DeviceId>) {
        let text = serde_json::to_string(event).expect("an event serializes");
        let except = except.map(|d| d.to_string());
        for socket in self.0.get_websockets() {
            if let Some(except) = &except
                && self.0.get_tags(&socket).iter().any(|tag| tag == except)
            {
                continue;
            }
            // A socket that's closing refuses; its device pulls when it connects again.
            let _ = socket.send_with_str(&text);
        }
    }

    fn hang_up(&self, device: DeviceId) {
        for socket in self.0.get_websockets_with_tag(&device.to_string()) {
            let _ = socket.close(Some(4003), Some("removed"));
        }
    }
}
