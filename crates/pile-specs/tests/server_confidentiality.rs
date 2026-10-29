//! `specs/server.qnt` `confidentiality` (S3) through pile's real client and server: pile-sync's
//! `ServerStore` invites (`invite`), joins (`ServerStore::join`, on its own thread, as the new
//! device runs it), confirms (`confirm`: the claim's proof checked, the key sealed) and puts a
//! page sealed by pile-sync's `Keys`, over HTTP to the real `Gateway` (`pile_specs::front`),
//! which may forge the claim it shows the inviting device. After every step, everything the
//! server was sent or holds is searched for the pile's key, the invite's secret, the page's
//! text and its name (as bytes, base64 and hex), and the server, holding its own one-time key
//! and even given the invite's secret, tries to open every sealed key it holds.

use std::thread::JoinHandle;
use std::time::Duration;

use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::Invite;
use pile_protocol::{handover, unb64};
use pile_specs::front::Front;
use pile_specs::itf::{Step, load, numbered, pick_str, trace};
use pile_specs::server::{PILE_KEY, Pile, device_key};
use pile_sync::server::{Invitation, ServerStore};
use pile_sync::{Keys, Store};
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct Term {
    f: String,
    x: String,
}

#[derive(Deserialize, Debug)]
struct Claim {
    who: String,
    proof: Term,
}

#[derive(Deserialize, Debug)]
struct State {
    stage: String,
    claim: Claim,
    #[serde(rename = "sealedTo")]
    sealed_to: String,
    #[serde(rename = "deviceHasKey")]
    device_has_key: bool,
}

const PAGE: &str = "page:Notes/2026-10-29 diary.md";
const TEXT: &[u8] = b"Dear diary: the server must never read this.";

/// The server's own one-time key, which it puts in the claims it forges.
fn servers_one_time() -> KeyPair {
    KeyPair::from_secret([0xee; 32])
}

type Joined = std::io::Result<Option<[u8; 32]>>;

struct Real {
    front: Front,
    a: ServerStore,
    invitation: Option<Invitation>,
    /// "N"'s `ServerStore::join`, running until it's confirmed (or gives up).
    joining: Option<JoinHandle<Joined>>,
    stage: String,
    sealed_to: String,
    device_has_key: bool,
}

impl Real {
    fn new() -> Real {
        let mut pile = Pile::new();
        let server = pile.server.take().unwrap();
        let front = Front::start(server, pile.bucket.clone());
        let a = ServerStore::new(&front.base, device_key("A")).unwrap();
        Real { front, a, invitation: None, joining: None, stage: "start".into(), sealed_to: String::new(), device_has_key: false }
    }

    fn invite(&self) -> &Invite {
        &self.invitation.as_ref().unwrap().invite
    }

    /// Whether the server holds a claim on the invite yet.
    fn claimed(&self) -> bool {
        let id = pile_protocol::hex(&self.invite().id);
        self.front.bucket.memory.contents().iter().any(|(n, _)| *n == format!("s/i/{id}.claim.json"))
    }

    fn step(&mut self, step: &Step<State>) {
        match step.action.as_str() {
            "init" => {}
            "invite" => {
                self.invitation = Some(self.a.invite(false, "N's phone", &Keys::new(&PILE_KEY)).unwrap());
                self.stage = "invited".into();
            }
            "join" => {
                let invite = self.invite().clone();
                self.joining = Some(std::thread::spawn(move || {
                    ServerStore::join(&invite, device_key("N"), Duration::from_secs(4), |_| {}).map(|(_, key)| key)
                }));
                while !self.claimed() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                self.stage = "joined".into();
            }
            "forge" => {
                // The server shows "A" a claim with a one-time key of its own, or N's; the
                // confirm proof stays N's, the only one it can have (it can't make one).
                let proof: Term = serde_json::from_value(step.picks["proof"].clone()).unwrap();
                assert_eq!((proof.f.as_str(), proof.x.as_str()), ("confirm", "N"), "the server can make no other proof");
                *self.front.forge.lock().unwrap() = match pick_str(&step.picks, "who") {
                    "server" => Some(servers_one_time().public()),
                    _ => None,
                };
            }
            "confirm" => {
                let forged = self.front.forge.lock().unwrap().is_some();
                let confirmed = self.a.confirm(self.invitation.as_ref().unwrap(), Some(&PILE_KEY), Duration::from_secs(4), |_| true);
                match confirmed {
                    Ok(device) => {
                        assert_eq!(device, device_key("N").id());
                        self.sealed_to = if forged { "server" } else { "N" }.into();
                        self.stage = "confirmed".into();
                    }
                    Err(e) => {
                        assert!(forged, "only a forged claim is refused: {e}");
                        self.stage = "refused".into();
                    }
                }
            }
            "open" => {
                let key = self.joining.take().unwrap().join().unwrap().expect("N joins");
                assert_eq!(key, Some(PILE_KEY), "N opens the key");
                self.device_has_key = true;
            }
            "push" => {
                let keys = Keys::new(&PILE_KEY);
                let sealed = keys.seal(PAGE, TEXT).unwrap();
                assert!(self.a.put_new(&format!("o/{}", keys.name(PAGE)), &sealed).unwrap());
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
    }

    fn whose_claim(&self) -> &'static str {
        if self.front.forge.lock().unwrap().is_some() { "server" } else { "N" }
    }

    fn check(&self, i: usize, state: &State) {
        assert_eq!(self.stage, state.stage, "step {i}: the join");
        assert_eq!(self.sealed_to, state.sealed_to, "step {i}: whom the key was sealed to");
        assert_eq!(self.device_has_key, state.device_has_key, "step {i}: N has the key");
        if self.stage == "joined" {
            assert_eq!(self.whose_claim(), state.claim.who, "step {i}: whose one-time key A is shown");
            assert_eq!(state.claim.proof, Term { f: "confirm".into(), x: "N".into() }, "step {i}: the model's proof");
        }
        self.server_holds_nothing(i);
    }

    /// S3 on the real server: none of the secrets in anything it was sent or holds, and no
    /// sealed key it holds opens with its own one-time key, even given the invite's secret.
    fn server_holds_nothing(&self, i: usize) {
        let front = &self.front;
        assert!(!front.server_has(&PILE_KEY), "step {i}: the server has the key");
        assert!(!front.server_has(TEXT), "step {i}: the server has the text");
        assert!(!front.server_has(PAGE.as_bytes()), "step {i}: the server has the page's name");
        let Some(invitation) = &self.invitation else { return };
        assert!(!front.server_has(&invitation.invite.secret), "step {i}: the server has the invite's secret");
        let n = device_key("N").public();
        for (name, bytes) in front.bucket.memory.contents() {
            if !name.ends_with(".confirm.json") {
                continue;
            }
            let note: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let Some(sealed) = note["sealed"].as_str().and_then(unb64) else { continue };
            assert!(handover::open(&invitation.invite, &n, &servers_one_time(), &sealed).is_err(), "step {i}: {name} opens for the server");
        }
    }

    /// Lets "N"'s join finish (confirmed, or given up), for a run that ends before it opens.
    fn finish(mut self) -> Option<Joined> {
        self.joining.take().map(|j| j.join().unwrap())
    }
}

fn replay(steps: &[Step<State>]) -> Real {
    let mut real = Real::new();
    for (i, step) in steps.iter().enumerate() {
        real.step(step);
        real.check(i, &step.state);
    }
    real
}

/// Random traces of the design as built (`confidentialityBuilt`): the real client and server
/// agree with the model at every step, and the server never holds the key, the secret or the
/// text.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "confidentiality-built");
    for path in &random {
        eprintln!("replaying {}", path.display());
        replay(&load::<State>(path)).finish();
    }
    eprintln!("{} traces of confidentialityBuilt replayed", random.len());
}

/// With neither lock (`confidentialityNeither`: no confirm check, no PSK) the server learns
/// the key by showing "A" its own one-time key. Through the real client the same steps don't:
/// `ServerStore::confirm` refuses the forged claim, hands nothing over, and N is never let in.
/// And the second lock on its own: the key sealed to the server's one-time key doesn't open
/// without the invite's secret.
#[test]
fn the_server_that_forges_a_claim_gets_nothing_from_the_real_client() {
    let steps = load::<State>(&trace("server", "confidentiality-neither"));
    assert_eq!(steps.last().unwrap().state.sealed_to, "server", "the model's counterexample seals to the server");
    let mut real = Real::new();
    for (i, step) in steps.iter().enumerate() {
        real.step(step);
        real.server_holds_nothing(i);
    }
    assert_eq!(real.stage, "refused", "A refuses the server's claim");
    let invite = real.invite().clone();
    if let Some(joined) = real.finish() {
        assert!(joined.is_err(), "N isn't confirmed");
    }

    let n = device_key("N").public();
    let to_server = handover::seal(&invite, &n, &servers_one_time().public(), &KeyPair::from_secret([9; 32]), &PILE_KEY).unwrap();
    let guessed = Invite { secret: [0; 16], ..invite.clone() };
    assert!(handover::open(&guessed, &n, &servers_one_time(), &to_server).is_err(), "no secret, no key");
    assert_eq!(handover::open(&invite, &n, &servers_one_time(), &to_server).unwrap(), PILE_KEY, "the secret is what it takes");
}
