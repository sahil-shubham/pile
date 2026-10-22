//! One answer as a state machine that does no I/O: the caller sends the request it's given, feeds
//! the streamed deltas back, runs the tool calls it's handed and reports their results, until the
//! run is done. Tool-call fragments are accumulated by index, which covers OpenRouter's fragments,
//! LM Studio's empty-id continuations and Ollama's whole calls.

use crate::message::{Message, ToolCall};
use crate::sse::Delta;

/// Model calls that may ask for tools. When they're used up the model gets one more call, told to
/// answer with what it has found (`WRAP_UP`), so a long search ends in an answer, not an error.
pub const MAX_STEPS: u32 = 15;

/// The last call's instruction, after `MAX_STEPS`.
const WRAP_UP: &str = "You have used every step you have for this question. Don't call any more \
    tools: answer now with what you've found, and say briefly what you didn't get to check.";

/// What the caller should do next.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Send these messages to the model and stream the answer into `feed`.
    CallModel(Vec<Message>),
    /// Run these tools, report each with `tool_result`, then ask `step` again.
    CallTools(Vec<ToolCall>),
    /// The answer is complete.
    Done,
    /// The run can't continue; the partial answer stays in the messages.
    Failed(String),
}

#[derive(Default, Debug)]
struct Partial {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug)]
pub struct Run {
    messages: Vec<Message>,
    steps: u32,
    text: String,
    calls: Vec<Partial>,
    streaming: bool,
    awaiting_tools: Vec<String>,
    failed: Option<String>,
    done: bool,
    /// The last call, after `MAX_STEPS`: told to answer, with no more tools.
    wrapping_up: bool,
}

impl Run {
    /// `messages`: the system prompt, the thread so far and the new user message.
    pub fn new(messages: Vec<Message>) -> Self {
        Self {
            messages,
            steps: 0,
            text: String::new(),
            calls: Vec::new(),
            streaming: false,
            awaiting_tools: Vec::new(),
            failed: None,
            done: false,
            wrapping_up: false,
        }
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn step(&mut self) -> Next {
        if let Some(error) = &self.failed {
            return Next::Failed(error.clone());
        }
        if self.done {
            return Next::Done;
        }
        assert!(
            !self.streaming,
            "step() while a stream is open; call end_stream() first"
        );
        if !self.awaiting_tools.is_empty() {
            let pending: Vec<ToolCall> = self
                .messages
                .iter()
                .rev()
                .find(|m| !m.tool_calls.is_empty())
                .map(|m| m.tool_calls.clone())
                .unwrap_or_default()
                .into_iter()
                .filter(|c| self.awaiting_tools.contains(&c.id))
                .collect();
            return Next::CallTools(pending);
        }
        if self.steps >= MAX_STEPS {
            self.messages.push(Message::user(WRAP_UP));
            self.wrapping_up = true;
        }
        self.steps += 1;
        self.streaming = true;
        Next::CallModel(self.messages.clone())
    }

    pub fn feed(&mut self, delta: Delta) {
        match delta {
            Delta::Text(text) => self.text.push_str(&text),
            Delta::ToolCall {
                index,
                id,
                name,
                arguments,
            } => {
                if self.calls.len() <= index {
                    self.calls.resize_with(index + 1, Partial::default);
                }
                let call = &mut self.calls[index];
                if let Some(id) = id {
                    call.id = id;
                }
                if let Some(name) = name {
                    call.name.push_str(&name);
                }
                call.arguments.push_str(&arguments);
            }
            Delta::Error(error) => self.failed = Some(error),
            Delta::Usage { .. } | Delta::Done => {}
        }
    }

    /// The stream ended (normally or not). Records the assistant's message.
    pub fn end_stream(&mut self) {
        self.streaming = false;
        let calls: Vec<ToolCall> = std::mem::take(&mut self.calls)
            .into_iter()
            .filter(|c| !c.name.is_empty())
            .enumerate()
            .map(|(i, c)| ToolCall {
                id: if c.id.is_empty() {
                    format!("call_{}_{i}", self.steps)
                } else {
                    c.id
                },
                name: c.name,
                arguments: if c.arguments.trim().is_empty() {
                    "{}".into()
                } else {
                    c.arguments
                },
            })
            .collect();
        let text = std::mem::take(&mut self.text);
        if text.is_empty() && calls.is_empty() {
            if self.failed.is_none() {
                self.done = true;
            }
            return;
        }
        if self.wrapping_up && !calls.is_empty() {
            // Told to answer, it asked for more tools: keep what it said, and end it there.
            if !text.is_empty() {
                self.messages.push(Message::assistant(text, Vec::new()));
            }
            self.failed = Some(format!(
                "The agent was still looking after {MAX_STEPS} rounds of reading your pile and \
                 didn't answer. A narrower question may get one"
            ));
            return;
        }
        self.awaiting_tools = calls.iter().map(|c| c.id.clone()).collect();
        let has_calls = !calls.is_empty();
        self.messages.push(Message::assistant(text, calls));
        if !has_calls && self.failed.is_none() {
            self.done = true;
        }
    }

    pub fn tool_result(&mut self, call_id: &str, content: String) {
        self.awaiting_tools.retain(|id| id != call_id);
        self.messages.push(Message::tool(call_id, content));
    }

    /// Stopped by the person: keeps what arrived; the run ends.
    pub fn stop(&mut self) {
        if self.streaming {
            self.end_stream();
        }
        for id in std::mem::take(&mut self.awaiting_tools) {
            self.messages
                .push(Message::tool(id, "Stopped before this ran."));
        }
        self.done = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Role;

    fn fragment(index: usize, id: Option<&str>, name: Option<&str>, args: &str) -> Delta {
        Delta::ToolCall {
            index,
            id: id.map(Into::into),
            name: name.map(Into::into),
            arguments: args.into(),
        }
    }

    #[test]
    fn text_then_tools_then_answer() {
        let mut run = Run::new(vec![Message::user("what did I write?")]);
        assert!(matches!(run.step(), Next::CallModel(m) if m.len() == 1));
        run.feed(Delta::Text("Let me look.".into()));
        run.feed(fragment(0, Some("a"), Some("read_file"), "{\"path\":"));
        run.feed(fragment(0, None, None, "\"days/x.md\"}"));
        run.feed(fragment(1, Some("b"), Some("list"), ""));
        run.end_stream();
        let Next::CallTools(calls) = run.step() else {
            panic!()
        };
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].arguments, "{\"path\":\"days/x.md\"}");
        assert_eq!(calls[1].arguments, "{}");
        run.tool_result("a", "hello".into());
        // Still waiting on b.
        assert!(matches!(run.step(), Next::CallTools(c) if c.len() == 1 && c[0].id == "b"));
        run.tool_result("b", "x.md".into());
        let Next::CallModel(messages) = run.step() else {
            panic!()
        };
        let roles: Vec<&Role> = messages.iter().map(|m| &m.role).collect();
        assert_eq!(
            roles,
            [&Role::User, &Role::Assistant, &Role::Tool, &Role::Tool]
        );
        run.feed(Delta::Text("You wrote hello.".into()));
        run.end_stream();
        assert_eq!(run.step(), Next::Done);
        assert_eq!(run.messages().last().unwrap().content, "You wrote hello.");
    }

    #[test]
    fn missing_ids_get_stable_ones_and_errors_fail_the_run() {
        let mut run = Run::new(vec![Message::user("q")]);
        run.step();
        run.feed(fragment(0, None, Some("list"), "{}"));
        run.end_stream();
        let Next::CallTools(calls) = run.step() else {
            panic!()
        };
        assert_eq!(calls[0].id, "call_1_0");

        let mut run = Run::new(vec![Message::user("q")]);
        run.step();
        run.feed(Delta::Text("partial".into()));
        run.feed(Delta::Error("provider went away".into()));
        run.end_stream();
        assert_eq!(run.step(), Next::Failed("provider went away".into()));
        assert_eq!(run.messages().last().unwrap().content, "partial");
    }

    /// Runs `MAX_STEPS` rounds that each ask for a tool.
    fn use_every_step(run: &mut Run) {
        for step in 0..MAX_STEPS {
            assert!(matches!(run.step(), Next::CallModel(_)), "step {step}");
            run.feed(fragment(0, Some(&format!("c{step}")), Some("list"), "{}"));
            run.end_stream();
            let Next::CallTools(calls) = run.step() else {
                panic!()
            };
            run.tool_result(&calls[0].id, "".into());
        }
    }

    #[test]
    fn after_every_step_the_model_is_asked_to_answer_with_what_it_has() {
        let mut run = Run::new(vec![Message::user("q")]);
        use_every_step(&mut run);
        let Next::CallModel(messages) = run.step() else {
            panic!("one more call, to answer")
        };
        let last = messages.last().unwrap();
        assert_eq!((&last.role, last.content.as_str()), (&Role::User, WRAP_UP));
        run.feed(Delta::Text("From what I read: …".into()));
        run.end_stream();
        assert_eq!(run.step(), Next::Done);
        assert_eq!(run.messages().last().unwrap().content, "From what I read: …");
    }

    #[test]
    fn a_model_that_still_calls_tools_when_told_to_answer_is_stopped() {
        let mut run = Run::new(vec![Message::user("q")]);
        use_every_step(&mut run);
        assert!(matches!(run.step(), Next::CallModel(_)));
        run.feed(Delta::Text("Let me check one more".into()));
        run.feed(fragment(0, Some("again"), Some("list"), "{}"));
        run.end_stream();
        assert!(
            matches!(run.step(), Next::Failed(e) if e.contains("15 rounds") && e.contains("narrower"))
        );
        // What it said is kept, with no call left unanswered.
        let last = run.messages().last().unwrap();
        assert_eq!(
            (last.content.as_str(), last.tool_calls.is_empty()),
            ("Let me check one more", true)
        );
    }

    #[test]
    fn stop_keeps_the_partial_answer_and_answers_open_calls() {
        let mut run = Run::new(vec![Message::user("q")]);
        run.step();
        run.feed(Delta::Text("half an ans".into()));
        run.stop();
        assert_eq!(run.step(), Next::Done);
        assert_eq!(run.messages().last().unwrap().content, "half an ans");

        let mut run = Run::new(vec![Message::user("q")]);
        run.step();
        run.feed(fragment(0, Some("a"), Some("list"), "{}"));
        run.end_stream();
        run.stop();
        // Every tool call has an answer, so the thread stays valid for the next question.
        assert_eq!(
            run.messages().last().unwrap().tool_call_id.as_deref(),
            Some("a")
        );
        assert_eq!(run.step(), Next::Done);
    }
}
