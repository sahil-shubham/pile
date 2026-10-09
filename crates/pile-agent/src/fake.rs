//! A fake OpenAI-compatible model server for tests: scripted streamed answers, one per request,
//! and every request body it received.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};

use parking_lot::Mutex;
use serde_json::{Value, json};

/// One scripted reply.
pub enum Reply {
    /// Streams these pieces of text, then `[DONE]`.
    Text(Vec<&'static str>),
    /// Streams a tool call (arguments split in two fragments), then `[DONE]`.
    Tool {
        name: &'static str,
        arguments: Value,
    },
    /// Answers with an HTTP error status and body.
    Status(u16, &'static str),
    /// Streams the text, then holds the connection open until the test releases it.
    Hang(&'static str),
}

pub struct FakeModel {
    pub url: String,
    requests: Arc<Mutex<Vec<Value>>>,
    release: Sender<()>,
}

impl FakeModel {
    /// Serves `replies` in order, one per request.
    pub fn start(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        let (release, hold) = mpsc::channel::<()>();
        std::thread::spawn(move || {
            let mut replies = replies.into_iter();
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 {
                        break;
                    }
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                let _ = reader.read_exact(&mut body);
                seen.lock()
                    .push(serde_json::from_slice(&body).unwrap_or(Value::Null));
                let reply = replies
                    .next()
                    .unwrap_or(Reply::Text(vec!["(no more replies)"]));
                let sse = |chunks: Vec<Value>| -> String {
                    let mut out = String::from(": OPENROUTER PROCESSING\n\n");
                    for chunk in chunks {
                        out.push_str(&format!("data: {chunk}\n\n"));
                    }
                    out
                };
                let text_chunk =
                    |t: &str| json!({"choices": [{"index": 0, "delta": {"content": t}}]});
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let out = match reply {
                    Reply::Text(pieces) => {
                        let mut chunks: Vec<Value> = pieces.into_iter().map(text_chunk).collect();
                        chunks.push(json!({"choices": [], "usage": {"prompt_tokens": 7, "completion_tokens": 3}}));
                        format!("{head}{}data: [DONE]\n\n", sse(chunks))
                    }
                    Reply::Tool { name, arguments } => {
                        let args = arguments.to_string();
                        let (a, b) = args.split_at(args.len() / 2);
                        let call = |id: &str, name: &str, args: &str| json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": id, "function": {"name": name, "arguments": args}}]}}]});
                        format!(
                            "{head}{}data: [DONE]\n\n",
                            sse(vec![call("call_1", name, a), call("", "", b)])
                        )
                    }
                    Reply::Status(code, body) => format!(
                        "HTTP/1.1 {code} Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    ),
                    Reply::Hang(text) => {
                        let _ = stream
                            .write_all(format!("{head}{}", sse(vec![text_chunk(text)])).as_bytes());
                        let _ = stream.flush();
                        let _ = hold.recv();
                        let _ =
                            stream.write_all(sse(vec![text_chunk(" (after release)")]).as_bytes());
                        continue;
                    }
                };
                let _ = stream.write_all(out.as_bytes());
            }
        });
        FakeModel {
            url,
            requests,
            release,
        }
    }

    /// The request bodies received so far.
    pub fn requests(&self) -> Vec<Value> {
        self.requests.lock().clone()
    }

    /// Lets a `Hang` reply continue.
    pub fn release(&self) {
        let _ = self.release.send(());
    }
}
