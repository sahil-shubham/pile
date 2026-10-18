//! Which OpenRouter models a thread can use. Requests are pinned to zero-data-retention endpoints
//! that support tools (`endpoint`), so a model with none fails when asked; any model id is allowed,
//! and this says which ones will.

use std::collections::HashMap;
use std::io;
use std::time::Duration;

use serde::Deserialize;

use crate::endpoint::OPENROUTER;

/// What a model's zero-retention endpoints allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A zero-retention endpoint that supports tools.
    Ok,
    /// Zero-retention endpoints, but none that supports tools.
    NoTools,
    /// No zero-retention endpoint.
    None,
}

/// OpenRouter's zero-data-retention endpoints, by model: whether any of them supports tools.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZeroRetention {
    tools: HashMap<String, bool>,
}

#[derive(Deserialize)]
struct Endpoints {
    data: Vec<ZdrEndpoint>,
}

#[derive(Deserialize)]
struct ZdrEndpoint {
    model_id: String,
    #[serde(default)]
    supported_parameters: Vec<String>,
}

impl ZeroRetention {
    /// The body of `GET /api/v1/endpoints/zdr`.
    pub fn parse(json: &[u8]) -> io::Result<ZeroRetention> {
        let endpoints: Endpoints = serde_json::from_slice(json).map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("OpenRouter's list of zero-retention endpoints didn't make sense: {error}"),
            )
        })?;
        let mut tools = HashMap::new();
        for endpoint in endpoints.data {
            let has_tools = endpoint.supported_parameters.iter().any(|p| p == "tools");
            *tools
                .entry(endpoint.model_id.trim().to_string())
                .or_insert(false) |= has_tools;
        }
        Ok(ZeroRetention { tools })
    }

    pub fn verdict(&self, model: &str) -> Verdict {
        match self.tools.get(model.trim()) {
            Some(true) => Verdict::Ok,
            Some(false) => Verdict::NoTools,
            None => Verdict::None,
        }
    }
}

/// Asks OpenRouter which endpoints keep nothing. Blocking, at most 15 s; needs no key.
pub fn fetch() -> io::Result<ZeroRetention> {
    let failed = |error: ureq::Error| {
        io::Error::other(format!(
            "Couldn't get OpenRouter's list of zero-retention endpoints: {error}"
        ))
    };
    let http: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(crate::session::tls())
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let mut response = http
        .get(format!("{OPENROUTER}/endpoints/zdr"))
        .call()
        .map_err(failed)?;
    let body = response
        .body_mut()
        .with_config()
        .limit(64 * 1024 * 1024)
        .read_to_vec()
        .map_err(failed)?;
    ZeroRetention::parse(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{"data": [
        {"model_id": "z-ai/glm-4.7", "provider_name": "A", "supported_parameters": ["temperature"]},
        {"model_id": "z-ai/glm-4.7", "provider_name": "B", "supported_parameters": ["tools", "tool_choice"]},
        {"model_id": "acme/chatty", "provider_name": "C", "supported_parameters": ["temperature", "top_p"]},
        {"model_id": "acme/terse", "provider_name": "D"}
    ]}"#;

    fn fixture() -> ZeroRetention {
        ZeroRetention::parse(FIXTURE.as_bytes()).unwrap()
    }

    #[test]
    fn a_model_with_a_zero_retention_endpoint_that_supports_tools_is_ok() {
        // Its other endpoint has no tools; one with them is enough.
        assert_eq!(fixture().verdict("z-ai/glm-4.7"), Verdict::Ok);
        assert_eq!(fixture().verdict("  z-ai/glm-4.7\n"), Verdict::Ok);
    }

    #[test]
    fn a_model_whose_zero_retention_endpoints_lack_tools_says_so() {
        assert_eq!(fixture().verdict("acme/chatty"), Verdict::NoTools);
        assert_eq!(fixture().verdict("acme/terse"), Verdict::NoTools);
    }

    #[test]
    fn a_model_without_a_zero_retention_endpoint_has_none() {
        assert_eq!(fixture().verdict("openai/gpt-5"), Verdict::None);
        // Ids compare exactly.
        assert_eq!(fixture().verdict("Z-AI/GLM-4.7"), Verdict::None);
        assert_eq!(fixture().verdict("z-ai/glm-4.7:free"), Verdict::None);
        assert_eq!(fixture().verdict(""), Verdict::None);
    }

    #[test]
    fn malformed_lists_are_errors() {
        for json in [
            "",
            "not json",
            "{}",
            r#"{"data": {}}"#,
            r#"{"data": [{"provider_name": "A"}]}"#,
        ] {
            let error = ZeroRetention::parse(json.as_bytes()).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData, "{json:?}");
        }
    }

    #[test]
    #[ignore = "asks openrouter.ai"]
    fn openrouter_lists_zero_retention_models_with_tools() {
        let zdr = fetch().unwrap();
        assert!(zdr.tools.len() > 50, "{} models", zdr.tools.len());
        assert!(zdr.tools.values().any(|&tools| tools));
    }
}
