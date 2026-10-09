//! The chat-completions streaming format: `data: {json}` lines, `data: [DONE]` at the end, `:` lines
//! are comments (OpenRouter sends `: OPENROUTER PROCESSING` while it waits).

use serde_json::Value;

/// One piece of a streamed response.
#[derive(Clone, Debug, PartialEq)]
pub enum Delta {
    Text(String),
    /// A fragment of tool call number `index`: the id and name arrive once, the arguments in pieces.
    ToolCall {
        index: usize,
        id: Option<String>,
        name: Option<String>,
        arguments: String,
    },
    Usage {
        prompt_tokens: u64,
        completion_tokens: u64,
    },
    Error(String),
    Done,
}

/// Parses one line of the stream. Returns nothing for blank lines, comments, and chunks with no
/// content (role announcements, empty deltas).
pub fn parse_line(line: &str) -> Vec<Delta> {
    let line = line.trim_end_matches(['\r', '\n']);
    let Some(data) = line.strip_prefix("data:") else {
        return Vec::new();
    };
    let data = data.trim_start();
    if data == "[DONE]" {
        return vec![Delta::Done];
    }
    let Ok(chunk) = serde_json::from_str::<Value>(data) else {
        return vec![Delta::Error(format!("unreadable stream data: {data}"))];
    };
    parse_chunk(&chunk)
}

pub fn parse_chunk(chunk: &Value) -> Vec<Delta> {
    let mut out = Vec::new();
    if let Some(error) = chunk.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("error");
        out.push(Delta::Error(message.to_owned()));
        return out;
    }
    if let Some(choice) = chunk.get("choices").and_then(|c| c.get(0)) {
        let delta = &choice["delta"];
        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            out.push(Delta::Text(text.to_owned()));
        }
        for call in delta
            .get("tool_calls")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let function = &call["function"];
            out.push(Delta::ToolCall {
                index: call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize,
                id: call
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(Into::into),
                name: function
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(Into::into),
                arguments: function
                    .get("arguments")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            });
        }
    }
    if let Some(usage) = chunk.get("usage").filter(|u| u.is_object()) {
        out.push(Delta::Usage {
            prompt_tokens: usage["prompt_tokens"].as_u64().unwrap_or(0),
            completion_tokens: usage["completion_tokens"].as_u64().unwrap_or(0),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_tool_fragments_usage_and_done() {
        assert_eq!(parse_line(": OPENROUTER PROCESSING"), vec![]);
        assert_eq!(parse_line(""), vec![]);
        assert_eq!(
            parse_line(
                r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"Hi"}}]}"#
            ),
            vec![Delta::Text("Hi".into())]
        );
        assert_eq!(
            parse_line(
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"c1","type":"function","function":{"name":"read_file","arguments":"{\"pa"}}]}}]}"#
            ),
            vec![Delta::ToolCall {
                index: 1,
                id: Some("c1".into()),
                name: Some("read_file".into()),
                arguments: r#"{"pa"#.into()
            }]
        );
        // LM Studio sends later fragments with empty ids and names.
        assert_eq!(
            parse_line(
                r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"","function":{"name":"","arguments":"th\"}"}}]}}]}"#
            ),
            vec![Delta::ToolCall {
                index: 1,
                id: None,
                name: None,
                arguments: "th\"}".into()
            }]
        );
        assert_eq!(
            parse_line(
                r#"data: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":3}}"#
            ),
            vec![Delta::Usage {
                prompt_tokens: 10,
                completion_tokens: 3
            }]
        );
        assert_eq!(parse_line("data: [DONE]"), vec![Delta::Done]);
        assert_eq!(
            parse_line(r#"data: {"error":{"message":"No endpoints found"}}"#),
            vec![Delta::Error("No endpoints found".into())]
        );
    }
}
