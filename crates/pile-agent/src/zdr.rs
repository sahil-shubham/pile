//! Which OpenRouter models a thread can use. Requests are pinned to zero-data-retention endpoints
//! that support tools (`endpoint`), so a model with none fails when asked; any model id is allowed,
//! and this says which ones will.

use std::collections::HashMap;
use std::io::{self, Read};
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

/// The most of OpenRouter's list read. The list is a few hundred endpoints, well under 1 MiB; a
/// longer answer is refused rather than held in memory.
const LIMIT: u64 = 4 * 1024 * 1024;

/// Asks OpenRouter which endpoints keep nothing. Blocking, at most 15 s; needs no key.
///
/// The answer only informs Settings and is unauthenticated; `Endpoint::request` pins every
/// request to zero-retention endpoints whatever this says, and that is the enforcement.
pub fn fetch() -> io::Result<ZeroRetention> {
    let failed = |error: ureq::Error| {
        io::Error::other(format!(
            "Couldn't get OpenRouter's list of zero-retention endpoints: {error}"
        ))
    };
    let http: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(crate::session::tls())
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = http
        .get(format!("{OPENROUTER}/endpoints/zdr"))
        .call()
        .map_err(failed)?;
    let status = response.status().as_u16();
    answer(status, response.body_mut().as_reader())
}

/// Reads a response with `status` and `body`: a 200 of at most `LIMIT` bytes, parsed.
fn answer(status: u16, body: impl Read) -> io::Result<ZeroRetention> {
    if status != 200 {
        return Err(io::Error::other(format!(
            "OpenRouter answered {status} when asked for its zero-retention endpoints"
        )));
    }
    let mut json = Vec::new();
    body.take(LIMIT + 1)
        .read_to_end(&mut json)
        .map_err(|error| {
            io::Error::other(format!(
                "Couldn't get OpenRouter's list of zero-retention endpoints: {error}"
            ))
        })?;
    if json.len() as u64 > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "OpenRouter's list of zero-retention endpoints is over {} MiB",
                LIMIT / 1024 / 1024
            ),
        ));
    }
    ZeroRetention::parse(&json)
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
    fn only_a_bounded_successful_answer_is_read() {
        assert_eq!(answer(200, FIXTURE.as_bytes()).unwrap(), fixture());
        for status in [204, 301, 404, 429, 500] {
            let error = answer(status, FIXTURE.as_bytes()).unwrap_err();
            assert!(error.to_string().contains(&status.to_string()), "{error}");
        }
        // Valid JSON padded past the limit with whitespace: refused before parsing.
        let mut big = FIXTURE.as_bytes().to_vec();
        big.resize(LIMIT as usize + 1, b' ');
        let error = answer(200, big.as_slice()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("over 4 MiB"), "{error}");
        // Exactly the limit is fine.
        big.truncate(LIMIT as usize);
        assert_eq!(answer(200, big.as_slice()).unwrap(), fixture());
    }

    #[test]
    #[ignore = "asks openrouter.ai"]
    fn openrouter_lists_zero_retention_models_with_tools() {
        let zdr = fetch().unwrap();
        assert!(zdr.tools.len() > 50, "{} models", zdr.tools.len());
        assert!(zdr.tools.values().any(|&tools| tools));
    }
}
