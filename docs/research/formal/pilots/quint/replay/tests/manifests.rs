//! `manifests.qnt`'s counterexample for the design as built (`--main manifestsBuilt --step
//! stepNative --invariant NotStuck`), against the real control plane and gateway: a manifest
//! change finished by the grace while its write is still on its way, the write landing, its end
//! lost. The reader that listed in between is answered 304 from then on.

use std::collections::BTreeMap;

use futures::executor::block_on;
use pile_quint_replay::{Pile, Step, pick_bool, pick_str, trace};
use pile_server::Control;
use pile_server::control::{Change, PENDING_GRACE};
use serde::Deserialize;

const H: &str = "0123456789abcdef0123456789abcdef";

#[derive(Deserialize, Debug)]
struct State {
    written: i64,
    pending: std::collections::BTreeSet<i64>,
    seen: BTreeMap<String, i64>,
}

struct Real {
    pile: Pile,
    /// Each reader's ETag, as `ServerStore` keeps it between syncs.
    etag: BTreeMap<String, String>,
    seen: BTreeMap<String, i64>,
    /// The writer's request in flight: its manifest's name, whether the bucket took it.
    writing: Option<(String, bool)>,
    written: i64,
    last_list: Option<(String, u16)>,
}

impl Real {
    fn name(n: i64) -> String {
        format!("m/{H}/{n:012}")
    }

    /// A reader's listing of `m/`, as `ServerStore` asks it: the status.
    fn list(&mut self, d: &str) -> u16 {
        let etag = self.etag.get(d).cloned();
        let extra: Vec<(&str, &str)> = etag.iter().map(|e| ("If-None-Match", e.as_str())).collect();
        let answer = self.pile.send(d, "GET", "/v1/list?prefix=m/", b"", &extra);
        if answer.status == 200 {
            let page: serde_json::Value = serde_json::from_slice(&answer.body).unwrap();
            self.seen.insert(d.to_owned(), page["names"].as_array().unwrap().len() as i64);
            self.etag.insert(d.to_owned(), answer.header("ETag").unwrap().to_owned());
        }
        answer.status
    }

    fn step(&mut self, step: &Step<State>) {
        let p = &step.picks;
        let a = self.pile.id("A");
        self.last_list = None;
        match step.action.as_str() {
            "init" => {}
            "begin" => {
                let name = Real::name(self.written + 1);
                block_on(self.pile.server().control.manifest_begin(a, &name, Change::Write, self.pile.now)).unwrap();
                self.writing = Some((name, false));
            }
            "write" => {
                let (name, _) = self.writing.take().expect("a write begun");
                assert!(block_on(pile_server::put_note(&self.pile.bucket, &name, b"manifest".to_vec())).unwrap());
                self.written += 1;
                self.writing = Some((name, true));
            }
            "finish" => {
                let (name, wrote) = self.writing.take().expect("a write done");
                if pick_bool(p, "ok") {
                    block_on(self.pile.server().control.manifests_changed(a, &name, wrote, self.pile.now));
                }
                // else: the request was dropped (a client hanging up), the end never comes.
            }
            "finishStale" => {
                // Past the grace; any request finishes what's pending (finish_stale).
                self.pile.now += PENDING_GRACE + 1;
                assert_eq!(self.pile.send("A", "GET", "/v1/devices", b"", &[]).status, 200);
            }
            "listNow" => {
                let d = pick_str(p, "d").to_owned();
                let status = self.list(&d);
                self.last_list = Some((d, status));
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
        self.pile.now += 1;
    }

    fn check(&self, i: usize, state: &State) {
        assert_eq!(self.written, state.written, "step {i}: manifests in the bucket");
        assert_eq!(self.pile.names("m/").len() as i64, state.written, "step {i}: the bucket's m/");
        let pending = self.pile.server().control.pending();
        assert_eq!(pending.len(), state.pending.len(), "step {i}: changes pending");
        for (d, n) in &state.seen {
            assert_eq!(self.seen.get(d).copied().unwrap_or(0), *n, "step {i}: what {d} has listed");
        }
    }
}

#[test]
fn a_change_finished_by_the_grace_then_losing_its_end_leaves_a_reader_on_304() {
    let steps = trace::<State>("../traces/manifests-built.itf.json");
    let mut real = Real {
        pile: Pile::new(),
        etag: BTreeMap::new(),
        seen: BTreeMap::new(),
        writing: None,
        written: 0,
        last_list: None,
    };
    for (i, step) in steps.iter().enumerate() {
        real.step(step);
        real.check(i, &step.state);
    }
    // The model stops where a reader is stuck. The real server: that reader is told "nothing
    // new" on every listing, though the bucket holds a manifest it hasn't listed, and no grace
    // or later request changes that (until another manifest changes or the server restarts).
    let last = steps.last().unwrap();
    let stuck: Vec<String> = last.state.seen.iter().filter(|(_, n)| **n < last.state.written).map(|(d, _)| d.clone()).collect();
    assert!(!stuck.is_empty());
    for d in &stuck {
        if !real.etag.contains_key(d) {
            continue;
        }
        for _ in 0..3 {
            real.pile.now += PENDING_GRACE + 1;
            assert_eq!(real.list(d), 304, "{d} is told nothing is new");
        }
        assert!(real.seen[d] < real.pile.names("m/").len() as i64, "{d} never lists the manifest");
        eprintln!("{d}: 304 three times past the grace; it has listed {} of {} manifests", real.seen[d], real.written);
    }
}
