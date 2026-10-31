//! `specs/server.qnt` `shares` (S6) against the real gateway: device "A" shares a page (its
//! page, an image, its manifest, the indexing flag), each write signed when the model sends it
//! and delivered when the model says it lands (a write signed before the takedown landing after
//! it), removes files, takes the share down (`DELETE /v1/shares/<id>`); anyone asks for any
//! name through the public route, or the pile's own names unsigned. After every step the
//! bucket and every public answer are the model's.

use std::collections::{BTreeMap, BTreeSet};

use pile_server::Request;
use pile_specs::itf::{Step, load, numbered, pick_str, trace};
use pile_specs::server::Pile;
use serde::Deserialize;

const H: &str = "0123456789abcdef0123456789abcdef";
const ID: &str = "abcdefghijklmnopqrstuvwxyz";

#[derive(Deserialize, Debug)]
struct State {
    bucket: BTreeSet<String>,
    unshared: bool,
    served: String,
}

/// The share's file the model calls `f`.
fn file(f: &str) -> String {
    match f {
        "page" => "index.html".into(),
        "img" => format!("{H}.png"),
        "manifest" => "manifest.json".into(),
        "indexable" => "indexable".into(),
        "gone" => "gone".into(),
        other => panic!("not a share's file: {other}"),
    }
}

/// How anyone would ask for the name the model calls `n`, unsigned.
fn public_path(n: &str) -> String {
    match n {
        "page" => format!("/p/{ID}/"),
        "c" => format!("/v1/o/c/{H}"),
        "m" => format!("/p/{ID}/../../v1/o/m/{H}/000000000001"),
        "s" => "/p/s/d/x.json".into(),
        "other" => format!("/p/{ID}/other.html"),
        f => format!("/p/{ID}/{}", file(f)),
    }
}

struct Real {
    pile: Pile,
    late: BTreeMap<String, Request<Vec<u8>>>,
    served: Option<String>,
}

impl Real {
    fn new() -> Real {
        let mut pile = Pile::new();
        // The pile's own names: a chunk, a manifest (and the server's notes, there already).
        assert_eq!(pile.send("A", "PUT", &format!("/v1/o/c/{H}"), b"sealed", &[("If-None-Match", "*")]).status, 201);
        assert_eq!(pile.send("A", "PUT", &format!("/v1/o/m/{H}/000000000001"), b"sealed", &[("If-None-Match", "*")]).status, 201);
        Real { pile, late: BTreeMap::new(), served: None }
    }

    fn step(&mut self, step: &Step<State>) {
        let p = &step.picks;
        self.served = None;
        match step.action.as_str() {
            "init" => {}
            "send" => {
                let f = pick_str(p, "f");
                let target = format!("/v1/o/p/{ID}/{}", file(f));
                let body: &[u8] = match f {
                    "page" => b"<p>shared</p>",
                    "img" => b"png",
                    "manifest" => b"{}",
                    _ => b"",
                };
                // Images write once; the page's own files are written in place.
                let extra: &[(&str, &str)] = if f == "img" { &[("If-None-Match", "*")] } else { &[] };
                let request = self.pile.sign("A", "PUT", &target, body, extra);
                self.late.insert(f.to_owned(), request);
            }
            "land" => {
                let f = pick_str(p, "f");
                let request = self.late.remove(f).expect("a write on its way");
                let status = self.pile.deliver(request).status;
                assert!(status == 201 || status == 412, "{f} landed: {status}");
            }
            "delete" => {
                let f = pick_str(p, "f");
                assert_eq!(self.pile.send("A", "DELETE", &format!("/v1/o/p/{ID}/{}", file(f)), b"", &[]).status, 204);
            }
            "unshare" => assert_eq!(self.pile.send("A", "DELETE", &format!("/v1/shares/{ID}"), b"", &[]).status, 204),
            "read" => {
                let n = pick_str(p, "n");
                let answer = self.pile.public("GET", &public_path(n));
                self.served = Some(if answer.status == 200 { n.to_owned() } else { String::new() });
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
    }

    fn differs(&self, state: &State) -> Option<String> {
        let mut real = BTreeSet::new();
        for name in self.pile.names("") {
            let model = if name == format!("c/{H}") {
                "c"
            } else if name.starts_with("m/") {
                "m"
            } else if name.starts_with("s/") {
                "s"
            } else {
                match name.strip_prefix(&format!("p/{ID}/")) {
                    Some("index.html") => "page",
                    Some("manifest.json") => "manifest",
                    Some("indexable") => "indexable",
                    Some("gone") => "gone",
                    Some(f) if f == format!("{H}.png") => "img",
                    _ => return Some(format!("a name the model doesn't have: {name}")),
                }
            };
            real.insert(model.to_owned());
        }
        if real != state.bucket {
            return Some(format!("the bucket: real {real:?}, model {:?}", state.bucket));
        }
        if let Some(served) = &self.served
            && *served != state.served
        {
            return Some(format!("served: real {served:?}, model {:?}", state.served));
        }
        None
    }
}

fn replay(real: &mut Real, steps: &[Step<State>]) -> Option<(usize, String, String)> {
    for (i, step) in steps.iter().enumerate() {
        real.step(step);
        if let Some(diff) = real.differs(&step.state) {
            return Some((i, step.action.clone(), diff));
        }
    }
    None
}

/// Random traces of the design as built (`sharesBuilt`): the bucket and every public answer
/// are the model's at every step.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "shares-built");
    let (mut served, mut after) = (0, 0);
    for path in &random {
        let steps = load::<State>(path);
        if let Some((i, action, diff)) = replay(&mut Real::new(), &steps) {
            panic!("{}: step {i} ({action}): {diff}", path.display());
        }
        served += steps.iter().filter(|s| s.action == "read" && !s.state.served.is_empty()).count();
        after += steps.iter().filter(|s| s.action == "read" && s.state.unshared).count();
    }
    eprintln!("{} traces of sharesBuilt replayed: {served} reads served, {after} reads after a takedown", random.len());
}

/// Taking a share down by removing its files (`sharesNoTombstone`): a write signed before the
/// takedown lands after it and the model serves it. The real code parts from it there: 404.
#[test]
fn a_write_landing_after_the_takedown_is_not_served() {
    let steps = load::<State>(&trace("server", "shares-no-tombstone"));
    let mut real = Real::new();
    let (i, action, diff) = replay(&mut real, &steps).expect("the real code parts from the model without a tombstone");
    // The model has no tombstone in the bucket: the real code parts at the takedown itself, and
    // from there on serves nothing of the share; replay the rest and check every read.
    assert_eq!(action, "unshare", "step {i}: {diff}");
    for step in &steps[i + 1..] {
        real.step(step);
        if step.action == "read" {
            let n = pick_str(&step.picks, "n");
            assert_eq!(real.served.as_deref(), Some(""), "{n} served after the takedown");
        }
    }
    let last = &steps.last().unwrap().state;
    assert!(last.unshared && !last.served.is_empty(), "the model serves the share after its takedown");
}
