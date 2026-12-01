//! One conversation on its own thread, the same arrangement as the page's writer: the UI sends
//! questions, the thread does the network and tool I/O, results come back as events through a
//! callback. Blocking HTTP (`ureq`, with macOS's TLS and trust store) on a plain thread: one request
//! at a time needs no async runtime.
//!
//! Stopping (`stop`) is checked between streamed lines and before each tool call. The UI treats
//! the answer as stopped at once; the thread lets go of the connection at the next line.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::json;

use crate::endpoint::Endpoint;
use crate::message::{Message, ToolCall};
use crate::run::{Next, Run};
use crate::sse::{self, Delta};
use crate::store::ThreadFile;
use crate::tools::{self, Tools};

/// Where the agent's earlier replies start and end in the note it's sent: pile knows who wrote
/// what from its edit log, never from the note's text, and these marks exist only in the request.
const AGENT_OPEN: &str = "<pile-agent>";
const AGENT_CLOSE: &str = "</pile-agent>";

/// A thread, sent as it is now: the note is the conversation.
#[derive(Clone, Debug)]
pub struct Question {
    /// The thread note, relative to the pile (e.g. `threads/2026-10-14 1502.md`).
    pub note: String,
    /// The note's text, as on screen.
    pub note_text: String,
    /// The byte ranges of `note_text` the agent wrote (from pile's edit log), in order.
    pub agent: Vec<std::ops::Range<usize>>,
    /// The page the thread is about, relative to the pile.
    pub page: Option<String>,
    /// That page as it is on screen (it can be ahead of the disk by up to a save).
    pub page_text: Option<String>,
}

/// `text` with the byte ranges the agent wrote (in order, not overlapping) marked.
fn mark(text: &str, agent: &[std::ops::Range<usize>]) -> String {
    let mut out = String::with_capacity(text.len() + agent.len() * 27);
    let mut at = 0;
    for range in agent {
        out.push_str(&text[at..range.start]);
        out.push_str(AGENT_OPEN);
        out.push_str(&text[range.clone()]);
        out.push_str(AGENT_CLOSE);
        at = range.end;
    }
    out.push_str(&text[at..]);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// More of the answer.
    Text(String),
    /// A tool started: its name and a short description of the call.
    Tool { name: String, detail: String },
    /// The answer is complete.
    Done,
    /// The person stopped it; what arrived stays.
    Stopped,
    /// It failed; what arrived stays.
    Failed(String),
}

enum Command {
    Ask(Question),
    Barrier(Sender<()>),
}

pub struct Session {
    commands: Sender<Command>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Where the conversation runs and what it can reach.
#[derive(Clone, Debug)]
pub struct Config {
    pub endpoint: Endpoint,
    /// The pile folder.
    pub root: PathBuf,
    /// Where thread files go (`.pile/threads`).
    pub threads: PathBuf,
    /// pile's manual, for the `manual` tool.
    pub manual: Arc<tools::Manual>,
}

impl Session {
    pub fn spawn(config: Config, events: impl FnMut(Event) + Send + 'static) -> Session {
        let (commands, inbox) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("pile-agent".into())
            .spawn(move || Worker::new(config, flag, events).run(inbox))
            .expect("spawn the agent thread");
        Session {
            commands,
            stop,
            thread: Some(thread),
        }
    }

    pub fn ask(&self, question: Question) {
        self.stop.store(false, Ordering::SeqCst);
        let _ = self.commands.send(Command::Ask(question));
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// Blocks until every question sent so far is answered and its events delivered. For tests.
    pub fn settle(&self) {
        let (done, wait) = mpsc::channel();
        if self.commands.send(Command::Barrier(done)).is_ok() {
            let _ = wait.recv();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.commands, closed));
        // A stream blocked on the network would hold this up; the thread ends on its own.
        drop(self.thread.take());
    }
}

/// macOS's own TLS and trust store, for every request to a model server or OpenRouter.
pub(crate) fn tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

struct Worker<F> {
    config: Config,
    stop: Arc<AtomicBool>,
    events: F,
    http: ureq::Agent,
    file: Option<ThreadFile>,
}

impl<F: FnMut(Event)> Worker<F> {
    fn new(config: Config, stop: Arc<AtomicBool>, events: F) -> Self {
        let http = ureq::Agent::config_builder()
            .tls_config(tls())
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(120)))
            .build()
            .into();
        Self {
            config,
            stop,
            events,
            http,
            file: None,
        }
    }

    fn run(mut self, inbox: Receiver<Command>) {
        for command in &inbox {
            match command {
                Command::Ask(question) => self.answer(question),
                Command::Barrier(done) => {
                    let _ = done.send(());
                }
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn record(&mut self, kind: &str, record: serde_json::Value) {
        if self.file.is_none() {
            self.file = ThreadFile::create(&self.config.threads).ok();
        }
        if let Some(file) = &mut self.file {
            let _ = file.append(kind, record);
        }
    }

    /// One answer. Nothing is carried over from earlier ones: what the agent knows of the thread
    /// is the note it's sent.
    fn answer(&mut self, question: Question) {
        self.record(
            "user",
            json!({ "note": question.note, "page": question.page }),
        );
        let messages = vec![
            Message::system(system_prompt(&self.config.root)),
            Message::user(user_message(&question)),
        ];

        // The page last: feedback says where it was said from.
        let mut tools = Tools::new(&self.config.root)
            .with_manual(self.config.manual.clone())
            .with_open(
                &self.config.root.join(&question.note),
                question.note_text.clone(),
            );
        if let (Some(page), Some(text)) = (&question.page, &question.page_text) {
            tools = tools.with_open(&self.config.root.join(page), text.clone());
        }
        let mut run = Run::new(messages);
        let end = loop {
            if self.stopped() {
                run.stop();
            }
            match run.step() {
                Next::CallModel(messages) => self.stream(&mut run, &messages),
                Next::CallTools(calls) => {
                    for call in calls {
                        if self.stopped() {
                            break;
                        }
                        self.call_tool(&mut run, &tools, &call);
                    }
                }
                Next::Done if self.stopped() => break Event::Stopped,
                Next::Done => break Event::Done,
                Next::Failed(error) => break Event::Failed(error),
            }
        };
        match &end {
            Event::Stopped => self.record("stopped", json!({})),
            Event::Failed(error) => self.record("error", json!({ "text": error })),
            _ => {}
        }
        (self.events)(end);
    }

    /// One model call: send, stream deltas into the run and out as events, then close the stream.
    fn stream(&mut self, run: &mut Run, messages: &[Message]) {
        let result = self.request(run, messages);
        if let Err(error) = result {
            run.feed(Delta::Error(error));
        }
        run.end_stream();
        if let Some(last) = run
            .messages()
            .last()
            .filter(|m| m.role == crate::message::Role::Assistant)
        {
            let calls: Vec<_> = last
                .tool_calls
                .iter()
                .map(|c| json!({"id": c.id, "name": c.name, "arguments": c.arguments}))
                .collect();
            let record = json!({ "text": last.content, "tool_calls": calls });
            self.record("assistant", record);
        }
    }

    fn request(&mut self, run: &mut Run, messages: &[Message]) -> Result<(), String> {
        let request = self
            .config
            .endpoint
            .request(messages, &Tools::definitions())
            .map_err(|e| e.to_string())?;
        self.record(
            "request",
            json!({ "url": request.url, "body": request.body }),
        );
        let mut builder = self.http.post(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(*name, value);
        }
        let host = request
            .url
            .split('/')
            .nth(2)
            .unwrap_or("the endpoint")
            .to_owned();
        let response = builder
            .send(request.body.to_string())
            .map_err(|e| format!("Can't reach {host} ({e})"))?;
        let status = response.status().as_u16();
        let mut body = response.into_body();
        if status >= 400 {
            let text = body.read_to_string().unwrap_or_default();
            return Err(http_error(status, &text));
        }
        let reader = BufReader::new(body.into_reader());
        for line in reader.lines() {
            if self.stopped() {
                run.stop();
                return Ok(());
            }
            let line = line.map_err(|e| format!("The answer was cut off ({e})"))?;
            for delta in sse::parse_line(&line) {
                match &delta {
                    Delta::Text(text) => (self.events)(Event::Text(text.clone())),
                    Delta::Usage { prompt_tokens, completion_tokens } => self.record(
                        "usage",
                        json!({ "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens }),
                    ),
                    Delta::Done => return Ok(()),
                    _ => {}
                }
                run.feed(delta);
            }
        }
        Ok(())
    }

    fn call_tool(&mut self, run: &mut Run, tools: &Tools, call: &ToolCall) {
        (self.events)(Event::Tool {
            name: call.name.clone(),
            detail: describe(call),
        });
        let result = tools.call(&call.name, &call.arguments);
        self.record("tool", json!({ "id": call.id, "name": call.name, "arguments": call.arguments, "result": result }));
        run.tool_result(&call.id, result);
    }
}

/// A short, human description of a tool call for the thread ("days/2026-10-09.md", "\"apples\"").
fn describe(call: &ToolCall) -> String {
    let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    let pick = |k: &str| args.get(k).and_then(|v| v.as_str()).map(str::to_owned);
    match call.name.as_str() {
        "search" => pick("query").map(|q| format!("\"{q}\"")),
        "read_skill" => pick("name"),
        "manual" => pick("section").or(Some("contents".to_owned())),
        "note_feedback" => pick("about").or(Some(tools::FEEDBACK.to_owned())),
        _ => pick("path").map(|p| {
            if p.is_empty() {
                "the pile".to_owned()
            } else {
                p
            }
        }),
    }
    .unwrap_or_default()
}

fn http_error(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_owned))
        .unwrap_or_else(|| body.chars().take(200).collect());
    match status {
        401 | 403 => format!("The key was rejected ({message})"),
        402 => "Out of credits on this account".to_owned(),
        404 if message.contains("No endpoints") => {
            "No zero-retention provider serves this model right now; pick another model".to_owned()
        }
        429 => "Rate limited; try again in a moment".to_owned(),
        _ => format!("The endpoint said {status}: {message}"),
    }
}

/// The system prompt: what pile is, the agent's character (`agent/SOUL.md`) and its skills.
pub fn system_prompt(root: &std::path::Path) -> String {
    let today = jiff::Zoned::now()
        .strftime("%A %-d %B %Y, %H:%M")
        .to_string();
    let mut prompt = format!(
        "You are the agent in pile, a calm place where one person writes a page a day (days/YYYY-MM-DD.md) \
         and keeps notes in markdown. It is now {today}.\n\
         You talk with them in a thread: a markdown note in threads/ that they write in, and your \
         replies are added to it. You can read their pile with your tools, but you cannot change it; \
         they copy what they want. Paths are relative to the pile folder.\n\
         When they tell you something about pile itself (how it looks, feels, works or fails), call \
         note_feedback with it, then say briefly that you noted it.\n\
         When they ask what pile can do or how to do something in it (a key, a menu command, a \
         setting, sync, history, the command line), read pile's manual with the manual tool and \
         answer from it rather than guessing.\n\
         Be brief and concrete. Write in markdown."
    );
    if let Ok(soul) = std::fs::read_to_string(root.join("agent/SOUL.md"))
        && !soul.trim().is_empty()
    {
        prompt.push_str("\n\n# Your character (agent/SOUL.md, written by the person)\n\n");
        prompt.push_str(soul.trim());
    }
    let skills = tools::skill_index(root);
    if !skills.is_empty() {
        prompt.push_str("\n\n# Skills (read one with read_skill before using it)\n");
        for (name, description) in skills {
            prompt.push_str(&format!("\n- {name}: {description}"));
        }
    }
    prompt
}

fn user_message(q: &Question) -> String {
    let mut message = String::new();
    if let (Some(page), Some(text)) = (&q.page, &q.page_text) {
        message.push_str(&format!(
            "The thread is about {page}. That page, as it is on screen:\n<page>\n{text}\n</page>\n\n"
        ));
    }
    message.push_str(&format!(
        "The thread, {note}, as it is now. Your earlier replies are between {AGENT_OPEN} and \
         {AGENT_CLOSE} (the person may have edited them); everything else is theirs. Reply to what \
         they wrote last.\n<note>\n{text}\n</note>",
        note = q.note,
        text = mark(&q.note_text, &q.agent),
    ));
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agents_parts_are_marked() {
        assert_eq!(mark("abcdef", &[]), "abcdef");
        assert_eq!(
            mark("ask; answer; more", &[5..12, 17..17]),
            "ask; <pile-agent>answer;</pile-agent> more<pile-agent></pile-agent>"
        );
    }
}
