//! Reading a Quint trace. `quint run --mbt --out-itf` writes one per run in the Informal Trace
//! Format: every state carries the action Quint took to reach it (`mbt::actionTaken`) and its
//! nondeterministic picks (`mbt::nondetPicks`), beside the model's variables, named with the
//! instance's path (`serverRegistryBuilt::registry::acked`). `load` keeps the last part of each
//! name, takes the action and picks out, and decodes the rest with the `itf` crate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;

/// Where `scripts/check-specs.sh` puts the traces it generates (`<dir>/<spec>/…`); when unset,
/// the traces checked in under `fixtures/` are used.
pub const TRACES: &str = "PILE_SPECS_TRACES";

/// One state of a trace: the action that led to it, its picks (`None` picks left out), and the
/// model's variables after it.
pub struct Step<S> {
    pub action: String,
    pub picks: BTreeMap<String, serde_json::Value>,
    pub state: S,
}

/// The traces of `spec` whose file names start with `prefix`, sorted: the generated ones if
/// `PILE_SPECS_TRACES` is set, else the fixtures. Panics if there are none, so a test can't pass
/// on nothing.
pub fn traces(spec: &str, prefix: &str) -> Vec<PathBuf> {
    let dir = match std::env::var_os(TRACES) {
        Some(dir) => PathBuf::from(dir).join(spec),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(spec),
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix) && n.ends_with(".itf.json")))
        .collect();
    found.sort();
    assert!(!found.is_empty(), "no traces {prefix}* in {}", dir.display());
    found
}

/// The random traces of `spec` named `name` followed by a number (`traces` in
/// scripts/check-specs.sh writes `<name>0.itf.json`, `<name>1.itf.json`, …).
pub fn numbered(spec: &str, name: &str) -> Vec<PathBuf> {
    let found: Vec<PathBuf> = traces(spec, name)
        .into_iter()
        .filter(|p| {
            let file = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let n = &file[name.len()..file.len() - ".itf.json".len()];
            !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        })
        .collect();
    assert!(!found.is_empty(), "no traces {spec}/{name}N");
    found
}

/// The one trace of `spec` named `name` (without `.itf.json`).
pub fn trace(spec: &str, name: &str) -> PathBuf {
    let file = format!("{name}.itf.json");
    traces(spec, name).into_iter().find(|p| p.file_name().is_some_and(|n| n == file.as_str())).unwrap_or_else(|| panic!("no trace {spec}/{file}"))
}

/// A trace, decoded into `S` state by state.
pub fn load<S: DeserializeOwned>(path: &Path) -> Vec<Step<S>> {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut taken = Vec::new();
    for state in json["states"].as_array_mut().expect("an ITF trace") {
        let map = state.as_object_mut().expect("an ITF state");
        let renamed: serde_json::Map<_, _> = std::mem::take(map).into_iter().map(|(k, v)| (last(&k).to_owned(), v)).collect();
        *map = renamed;
        let action = map.remove("actionTaken").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        let picks = match map.remove("nondetPicks") {
            Some(serde_json::Value::Object(picks)) => {
                picks.into_iter().filter(|(_, v)| v["tag"] == "Some").map(|(k, v)| (last(&k).to_owned(), v["value"].clone())).collect()
            }
            _ => BTreeMap::new(),
        };
        taken.push((action, picks));
    }
    if let Some(vars) = json["vars"].as_array_mut() {
        for var in vars.iter_mut() {
            let name = last(var.as_str().expect("a variable's name")).to_owned();
            *var = name.into();
        }
    }
    let decoded: itf::Trace<S> = itf::trace_from_value(json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    decoded.states.into_iter().zip(taken).map(|(state, (action, picks))| Step { action, picks, state: state.value }).collect()
}

fn last(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

pub fn pick_str<'a>(picks: &'a BTreeMap<String, serde_json::Value>, name: &str) -> &'a str {
    picks.get(name).and_then(|v| v.as_str()).unwrap_or_else(|| panic!("pick {name} in {picks:?}"))
}

pub fn pick_bool(picks: &BTreeMap<String, serde_json::Value>, name: &str) -> bool {
    picks.get(name).and_then(|v| v.as_bool()).unwrap_or_else(|| panic!("pick {name} in {picks:?}"))
}

/// An integer pick: ITF writes integers as `{"#bigint": "…"}`.
pub fn pick_int(picks: &BTreeMap<String, serde_json::Value>, name: &str) -> i64 {
    let value = picks.get(name).unwrap_or_else(|| panic!("pick {name} in {picks:?}"));
    value
        .as_i64()
        .or_else(|| value["#bigint"].as_str().and_then(|s| s.parse().ok()))
        .unwrap_or_else(|| panic!("pick {name} isn't an integer: {value}"))
}
