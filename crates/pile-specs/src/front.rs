//! The real gateway behind plain HTTP on 127.0.0.1, so pile-sync's real client
//! (`ServerStore`) can talk to it, with the server playing the adversary when asked: it can
//! show the inviting device a claim carrying a one-time key of its own (`forge`). Every request
//! it was sent is kept (`received`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use futures::executor::block_on;
use pile_protocol::{api, b64};
use pile_server::Request;

use crate::server::{Server, Shared, within};

pub struct Front {
    /// `http://127.0.0.1:<port>`, for an invite's server.
    pub base: String,
    pub bucket: Shared,
    /// The one-time key the server puts into every claim it shows, if it forges them.
    pub forge: Arc<Mutex<Option<[u8; 32]>>>,
    pub received: Arc<Mutex<Vec<Vec<u8>>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Front {
    pub fn start(server: Server, bucket: Shared) -> Front {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let forge: Arc<Mutex<Option<[u8; 32]>>> = Arc::default();
        let received: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (forge, received, stop) = (forge.clone(), received.clone(), stop.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(stream) = stream {
                        serve(&server, stream, &forge, &received);
                    }
                }
            })
        };
        Front { base, bucket, forge, received, stop, thread: Some(thread) }
    }

    /// Whether `secret` is anywhere the server could read it (`server::within`): in a request
    /// it was sent, or in its bucket.
    pub fn server_has(&self, secret: &[u8]) -> bool {
        self.received.lock().unwrap().iter().any(|r| within(r, secret))
            || self.bucket.memory.contents().iter().any(|(n, b)| within(n.as_bytes(), secret) || within(b, secret))
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

/// One request on `stream`, answered, then the connection closed.
fn serve(server: &Server, stream: TcpStream, forge: &Mutex<Option<[u8; 32]>>, received: &Mutex<Vec<Vec<u8>>>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or("").to_owned(), parts.next().unwrap_or("").to_owned());
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((n, v)) = header.split_once(':') {
            headers.push((n.trim().to_owned(), v.trim().to_owned()));
        }
    }
    let len: usize = headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    let mut body = vec![0; len];
    reader.read_exact(&mut body).unwrap();
    let mut shown = format!("{method} {target}\n").into_bytes();
    for (n, v) in &headers {
        shown.extend_from_slice(format!("{n}: {v}\n").as_bytes());
    }
    shown.extend_from_slice(&body);
    received.lock().unwrap().push(shown);

    let looks_at_invite = method == "GET" && target.starts_with("/v1/invites/");
    let response = block_on(server.handle(Request { method, target, headers, body }, now()));
    let mut body = response.body.unwrap_or_default();
    if let (true, 200, Some(hpke)) = (looks_at_invite, response.status, *forge.lock().unwrap()) {
        let mut status: api::InviteStatus = serde_json::from_slice(&body).unwrap();
        if let Some(claim) = status.claim.as_mut() {
            claim.hpke = b64(&hpke);
        }
        body = serde_json::to_vec(&status).unwrap();
    }
    let mut out = format!("HTTP/1.1 {} X\r\nConnection: close\r\nContent-Length: {}\r\n", response.status, body.len());
    for (n, v) in response.headers.iter().filter(|(n, _)| !n.eq_ignore_ascii_case("content-length")) {
        out.push_str(&format!("{n}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let mut stream = reader.into_inner();
    let _ = stream.write_all(out.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}
