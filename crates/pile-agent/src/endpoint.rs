//! Where requests go, and what they carry. `Endpoint::request` is the only place a request body is
//! built, so the privacy promise lives in one function (and a test pins it):
//!
//! - OpenRouter: every request carries `provider: {zdr: true, data_collection: "deny",
//!   require_parameters: true}`, so it is routed only to zero-data-retention endpoints that support
//!   the tools it sends. No plugins, no server tools, no identifiers.
//! - A local endpoint (loopback): goes to a program on this Mac at that port. Where it goes from
//!   there is up to that program (a proxy such as LiteLLM forwards it to the cloud), so nothing
//!   here promises it stays on this Mac.
//! - Any other OpenAI-compatible endpoint: goes to that host under its terms; plain `http://` is
//!   refused unless the host is loopback.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::message::Message;

pub const OPENROUTER: &str = "https://openrouter.ai/api/v1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    OpenRouter,
    Local,
    Custom,
}

/// An OpenAI-compatible chat-completions endpoint and the model to use there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    /// e.g. `https://openrouter.ai/api/v1`, `http://localhost:11434/v1`.
    pub base_url: String,
    pub model: String,
    /// Kept in the keychain, never in settings; filled in at runtime.
    #[serde(skip)]
    pub key: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Value,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EndpointError {
    /// `http://` to a host that isn't this machine.
    Insecure(String),
    BadUrl(String),
    NoKey,
}

impl std::fmt::Display for EndpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EndpointError::Insecure(host) => {
                write!(f, "{host} isn't this machine, so it needs https://")
            }
            EndpointError::BadUrl(url) => write!(f, "not a URL: {url}"),
            EndpointError::NoKey => write!(f, "this endpoint needs an API key"),
        }
    }
}

impl Endpoint {
    fn host(&self) -> Option<&str> {
        let rest = self.base_url.split_once("://")?.1;
        let authority = rest.split('/').next()?;
        let host = authority.rsplit_once(':').map_or(authority, |(h, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) {
                h
            } else {
                authority
            }
        });
        Some(host.trim_start_matches('[').trim_end_matches(']'))
    }

    pub fn kind(&self) -> Kind {
        match self.host() {
            Some("openrouter.ai") => Kind::OpenRouter,
            Some("localhost") => Kind::Local,
            Some(host) if host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) => Kind::Local,
            _ => Kind::Custom,
        }
    }

    /// The one place request bodies are built. `tools` are the function definitions to offer.
    pub fn request(&self, messages: &[Message], tools: &[Value]) -> Result<Request, EndpointError> {
        let host = self
            .host()
            .ok_or_else(|| EndpointError::BadUrl(self.base_url.clone()))?;
        let kind = self.kind();
        if self.base_url.starts_with("http://") && kind != Kind::Local {
            return Err(EndpointError::Insecure(host.to_owned()));
        }
        if kind == Kind::OpenRouter && self.key.is_none() {
            return Err(EndpointError::NoKey);
        }
        let mut body = json!({
            "model": self.model,
            "messages": messages.iter().map(Message::to_wire).collect::<Vec<_>>(),
            "stream": true,
        });
        if !tools.is_empty() {
            body["tools"] = Value::Array(tools.to_vec());
        }
        let mut headers = vec![("Content-Type", "application/json".to_owned())];
        if let Some(key) = &self.key {
            headers.push(("Authorization", format!("Bearer {key}")));
        }
        if kind == Kind::OpenRouter {
            body["provider"] = json!({
                "zdr": true,
                "data_collection": "deny",
                "require_parameters": true,
            });
            body["stream_options"] = json!({ "include_usage": true });
            headers.push(("HTTP-Referer", "https://pile.quest".to_owned()));
            headers.push(("X-OpenRouter-Title", "pile".to_owned()));
        }
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        Ok(Request { url, headers, body })
    }

    /// A short label for the model chip: the model and what the endpoint promises. A loopback
    /// endpoint promises nothing: pile knows only the port a program on this Mac listens on.
    pub fn label(&self) -> String {
        let promise = match self.kind() {
            Kind::OpenRouter => "zero retention".to_owned(),
            Kind::Local => format!(
                "{} on this Mac; pile can't tell where it sends your words",
                self.authority().unwrap_or("?")
            ),
            Kind::Custom => self.host().unwrap_or("?").to_owned(),
        };
        format!("{} · {promise}", self.model)
    }

    /// Where threads go, as a sentence's end ("Threads go to …"): what the endpoint promises and
    /// no more.
    pub fn destination(&self) -> String {
        match self.kind() {
            Kind::OpenRouter => {
                "OpenRouter, and only to providers that keep nothing (zero data retention)".into()
            }
            Kind::Local => format!(
                "a program on this Mac at {}; pile can't tell where it sends your words",
                self.authority().unwrap_or("?")
            ),
            Kind::Custom => format!("{}, under its terms", self.host().unwrap_or("?")),
        }
    }

    /// `host:port` (or the host alone) as the URL names it.
    fn authority(&self) -> Option<&str> {
        self.base_url.split_once("://")?.1.split('/').next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoint(base_url: &str, key: Option<&str>) -> Endpoint {
        Endpoint {
            base_url: base_url.into(),
            model: "m".into(),
            key: key.map(Into::into),
        }
    }

    #[test]
    fn kinds_come_from_the_host() {
        assert_eq!(endpoint(OPENROUTER, None).kind(), Kind::OpenRouter);
        assert_eq!(
            endpoint("http://localhost:11434/v1", None).kind(),
            Kind::Local
        );
        assert_eq!(
            endpoint("http://127.0.0.1:1234/v1", None).kind(),
            Kind::Local
        );
        assert_eq!(endpoint("http://[::1]:8080/v1", None).kind(), Kind::Local);
        assert_eq!(
            endpoint("https://llm.example.com/v1", None).kind(),
            Kind::Custom
        );
        assert_eq!(
            endpoint("https://openrouter.ai.evil.com/v1", None).kind(),
            Kind::Custom
        );
    }

    #[test]
    fn a_loopback_endpoint_is_named_by_its_port_and_promised_nothing() {
        // A proxy on this Mac (LiteLLM, a sign-in gateway) forwards to the cloud: pile says only
        // what it knows.
        let label = endpoint("http://127.0.0.1:4000/v1", None).label();
        assert_eq!(
            label,
            "m · 127.0.0.1:4000 on this Mac; pile can't tell where it sends your words"
        );
        assert!(!label.to_lowercase().contains("never leaves"));
        assert_eq!(
            endpoint("http://localhost:11434/v1", None).label(),
            "m · localhost:11434 on this Mac; pile can't tell where it sends your words"
        );
        assert_eq!(endpoint(OPENROUTER, None).label(), "m · zero retention");
        assert_eq!(
            endpoint("http://127.0.0.1:4000/v1", None).destination(),
            "a program on this Mac at 127.0.0.1:4000; pile can't tell where it sends your words"
        );
        assert_eq!(
            endpoint("https://llm.example.com/v1", None).destination(),
            "llm.example.com, under its terms"
        );
    }

    #[test]
    fn openrouter_requests_are_pinned_to_zero_retention_and_carry_nothing_else() {
        let req = endpoint(OPENROUTER, Some("sk-or-x"))
            .request(&[Message::user("hi")], &[json!({"type": "function"})])
            .unwrap();
        assert_eq!(req.url, "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(
            req.body["provider"],
            json!({"zdr": true, "data_collection": "deny", "require_parameters": true})
        );
        let keys: Vec<&str> = req
            .body
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            keys.iter()
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            [
                "messages",
                "model",
                "provider",
                "stream",
                "stream_options",
                "tools"
            ]
            .into()
        );
        assert!(
            req.headers
                .contains(&("Authorization", "Bearer sk-or-x".into()))
        );
    }

    #[test]
    fn other_endpoints_never_get_the_openrouter_block() {
        for url in ["http://localhost:11434/v1", "https://llm.example.com/v1"] {
            let req = endpoint(url, None)
                .request(&[Message::user("hi")], &[])
                .unwrap();
            assert!(req.body.get("provider").is_none(), "{url}");
            assert!(
                !req.headers
                    .iter()
                    .any(|(h, _)| h.starts_with("HTTP-Referer")),
                "{url}"
            );
        }
    }

    #[test]
    fn plain_http_is_refused_unless_local_and_openrouter_needs_a_key() {
        assert_eq!(
            endpoint("http://llm.example.com/v1", None).request(&[], &[]),
            Err(EndpointError::Insecure("llm.example.com".into()))
        );
        assert_eq!(
            endpoint(OPENROUTER, None).request(&[], &[]),
            Err(EndpointError::NoKey)
        );
    }
}
