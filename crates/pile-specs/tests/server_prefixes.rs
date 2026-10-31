//! `specs/server.qnt` `prefixes` (S7) against the real registry and gateway: one writer's
//! devices ("D1".."D3", each a new join through the real invite flow by "A") publishing under
//! the writer's one prefix, removed by "A", and, refused (`prefix-held`), replacing the holder
//! they find in the devices list as `ServerStore::holder_of` does. After every step the
//! removed devices, the bound ones and the refused ones agree with the model.

use std::collections::{BTreeMap, BTreeSet};

use pile_protocol::api;
use pile_specs::itf::{Step, load, numbered, pick_str};
use pile_specs::server::Pile;
use serde::Deserialize;

/// The writer's prefix.
const PREFIX: &str = "m/0123456789abcdef0123456789abcdef/";

#[derive(Deserialize, Debug)]
struct State {
    joined: BTreeSet<String>,
    removed: BTreeSet<String>,
    bound: BTreeSet<String>,
    refused: BTreeSet<String>,
}

struct Real {
    pile: Pile,
    joined: BTreeSet<String>,
    refused: BTreeSet<String>,
    n: u64,
}

impl Real {
    fn devices(&mut self) -> api::Devices {
        let a = self.pile.send("A", "GET", "/v1/devices", b"", &[]);
        serde_json::from_slice(&a.body).unwrap()
    }

    fn step(&mut self, step: &Step<State>) {
        let p = &step.picks;
        match step.action.as_str() {
            "init" => {}
            "join" => {
                let d = pick_str(p, "d").to_owned();
                let secret = 20 + self.joined.len() as u8;
                self.pile.add("A", &d, secret);
                self.joined.insert(d);
            }
            "publish" => {
                let d = pick_str(p, "d").to_owned();
                self.n += 1;
                let name = format!("{PREFIX}{:012}", self.n);
                let answer = self.pile.send(&d, "PUT", &format!("/v1/o/{name}"), b"m", &[("If-None-Match", "*")]);
                match answer.status {
                    201 => drop(self.refused.remove(&d)),
                    409 => {
                        assert_eq!(answer.code().as_deref(), Some("prefix-held"));
                        self.refused.insert(d);
                    }
                    s => panic!("publish answered {s}"),
                }
            }
            "remove" => {
                let d = pick_str(p, "d").to_owned();
                let id = self.pile.id(&d);
                assert_eq!(self.pile.send("A", "POST", &format!("/v1/devices/{id}/remove"), b"", &[]).status, 200);
            }
            "replace" => {
                let d = pick_str(p, "d").to_owned();
                let me = self.pile.id(&d).to_string();
                // As `ServerStore::holder_of`: the active device other than this one bound to
                // the writer's prefix; then this device removes it.
                let list: api::Devices = serde_json::from_slice(&self.pile.send(&d, "GET", "/v1/devices", b"", &[]).body).unwrap();
                let holder = list.devices.iter().find(|x| x.id != me && x.removed.is_none() && x.prefix.as_deref() == Some(PREFIX)).expect("a holder");
                let expected = self.pile.id(pick_str(p, "h")).to_string();
                assert_eq!(holder.id, expected, "the holder the model replaces");
                let target = holder.id.clone();
                assert_eq!(self.pile.send(&d, "POST", &format!("/v1/devices/{target}/remove"), b"", &[]).status, 200);
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
    }

    fn differs(&mut self, state: &State) -> Option<String> {
        let names: BTreeMap<String, String> = state.joined.iter().map(|d| (self.pile.id(d).to_string(), d.clone())).collect();
        let devices = self.devices();
        let of = |f: &dyn Fn(&api::Device) -> bool| -> BTreeSet<String> {
            devices.devices.iter().filter(|x| f(x)).filter_map(|x| names.get(&x.id).cloned()).collect()
        };
        let removed = of(&|x| x.removed.is_some());
        let bound = of(&|x| x.prefix.as_deref() == Some(PREFIX));
        if self.joined != state.joined || removed != state.removed || bound != state.bound || self.refused != state.refused {
            return Some(format!(
                "real joined {:?} removed {removed:?} bound {bound:?} refused {:?}; model {state:?}",
                self.joined, self.refused
            ));
        }
        None
    }
}

/// Random traces of the design as built (`prefixesBuilt`): the real code agrees at every step.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "prefixes-built");
    for path in &random {
        let steps = load::<State>(path);
        let mut real = Real { pile: Pile::new(), joined: BTreeSet::new(), refused: BTreeSet::new(), n: 0 };
        for (i, step) in steps.iter().enumerate() {
            real.step(step);
            if let Some(diff) = real.differs(&step.state) {
                panic!("{}: step {i} ({}): {diff}", path.display(), step.action);
            }
        }
    }
    eprintln!("{} traces of prefixesBuilt replayed", random.len());
}
