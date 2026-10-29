//! pile-server: the gateway's name rules, on the real `Gateway::handle`, for any request.
//!
//! The bucket and the control plane are spies: the bucket records every name it's asked to
//! touch, the control plane every permission asked for, and both answer anything (`kani::any`).
//! The signature check is stubbed to answer either way: Ed25519 is not what's checked here
//! (`request::verify`'s header parsing is checked in `protocol.rs`), and symbolic curve
//! arithmetic would swamp the model checker.

use std::cell::RefCell;
use std::io;

use pile_protocol::api::Gen;
use pile_protocol::device::{DeviceId, DevicePublic};
use pile_protocol::names;
use pile_protocol::request::{Signed, Unsigned};
use pile_server::control::{Call, Change, Control, Grant};
use pile_server::registry::{Op, Refused};
use pile_server::{Bucket, Gateway, Object, Page, Put, PutError, Request};

use crate::any_ascii;

#[derive(Debug, PartialEq)]
enum Touch {
    Get(String),
    Put(String),
    Delete(String),
    List(String),
}

#[derive(Default)]
struct SpyBucket {
    touched: RefCell<Vec<Touch>>,
}

impl Bucket for SpyBucket {
    type Body = Vec<u8>;

    fn kind(&self) -> &'static str {
        "spy"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<Vec<u8>>>> {
        self.touched.borrow_mut().push(Touch::Get(name.to_owned()));
        Ok(None)
    }

    async fn put_new(&self, name: &str, _: Vec<u8>, _: u64, _: [u8; 32]) -> Result<Put, PutError> {
        self.touched.borrow_mut().push(Touch::Put(name.to_owned()));
        Ok(if kani::any() { Put::Written { etag: "e".into() } } else { Put::Taken })
    }

    async fn list(&self, prefix: &str, _: Option<&str>, _: usize) -> io::Result<Page> {
        self.touched.borrow_mut().push(Touch::List(prefix.to_owned()));
        Ok(Page { names: Vec::new(), next: None })
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        self.touched.borrow_mut().push(Touch::Delete(name.to_owned()));
        Ok(())
    }
}

/// What a request was let through for: `Op` with its prefix owned.
#[derive(Debug, PartialEq)]
enum Asked {
    Any,
    WriteManifest(String),
    RemoveManifest(String),
}

#[derive(Default)]
struct SpyControl {
    asked: RefCell<Vec<Asked>>,
}

impl Control for SpyControl {
    async fn auth(&self, _: &Signed, op: Op<'_>, _: i64) -> Result<Grant, Refused> {
        self.asked.borrow_mut().push(match op {
            Op::Any => Asked::Any,
            Op::WriteManifest(p) => Asked::WriteManifest(p.to_owned()),
            Op::RemoveManifest(p) => Asked::RemoveManifest(p.to_owned()),
        });
        if kani::any() {
            Ok(Grant { device: DeviceId([0; 16]), generation: Gen { epoch: 0, count: 0 }, pending: kani::any() })
        } else {
            Err(Refused::new(pile_protocol::api::Code::Forbidden, ""))
        }
    }

    async fn manifest_begin(&self, _: DeviceId, _: &str, _: Change, _: i64) -> Result<(), Refused> {
        Ok(())
    }

    async fn manifests_changed(&self, _: DeviceId, _: &str, _: bool, _: i64) -> Option<Gen> {
        None
    }

    async fn call(&self, _: &Call, _: &Signed, _: &[u8], _: i64) -> Result<(u16, Vec<u8>), Refused> {
        Ok((200, Vec::new()))
    }
}

/// The signature check, answering either way.
fn verify_either<'a>(_: &str, _: &str, _: impl Fn(&str) -> Option<&'a str>) -> Result<Signed, Unsigned> {
    if kani::any() {
        // Never looked at by the gateway or the spies: any key will do.
        let key: DevicePublic = unsafe { std::mem::zeroed() };
        Ok(Signed { key, time: 0, nonce: [0; 16], content_sha256: kani::any() })
    } else {
        Err(Unsigned::BadSignature)
    }
}

/// `m/<32 lowercase hex>/`, the shape `names::kind` gives a manifest prefix.
fn manifest_prefix(p: &str) -> bool {
    p.len() == 35
        && p.starts_with("m/")
        && p.ends_with('/')
        && p.as_bytes()[2..34].iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// One request through the real gateway, then the rules checked on what reached the bucket.
fn check(method: &str, target: String) {
    let gateway = Gateway { bucket: SpyBucket::default(), control: SpyControl::default(), build: "kani" };
    let mut headers = vec![("Content-Length".to_owned(), "0".to_owned())];
    let write_once = kani::any();
    if write_once {
        headers.push(("If-None-Match".to_owned(), "*".to_owned()));
    }
    let request = Request { method: method.to_owned(), target, headers, body: Vec::new() };
    kani::block_on(gateway.handle(request, 0));

    let asked = gateway.control.asked.borrow();
    for touch in gateway.bucket.touched.borrow().iter() {
        match touch {
            // N1: no name the bucket is asked for is outside pile's names: no `..`, no `.`, no
            // empty part, no leading `/`, nothing to escape; never the server's own notes.
            Touch::Get(name) | Touch::Put(name) | Touch::Delete(name) => {
                assert!(names::valid(name));
                assert!(!name.starts_with("s/"));
            }
            Touch::List(prefix) => {
                assert!(names::valid_prefix(prefix));
                assert!(!prefix.starts_with("s/"));
            }
        }
        match touch {
            // N2 (G6): a write is write-once, and a manifest is written only with the device's
            // own prefix asked for, the name directly under it.
            Touch::Put(name) => {
                assert!(write_once);
                if name.starts_with("m/") {
                    let [Asked::WriteManifest(prefix)] = asked.as_slice() else { panic!("not asked") };
                    assert!(manifest_prefix(prefix) && name.starts_with(prefix.as_str()));
                    assert!(name[prefix.len()..].bytes().all(|b| b.is_ascii_digit()));
                } else {
                    assert_eq!(asked.as_slice(), [Asked::Any]);
                }
            }
            // N3 (G6): nothing is removed but a manifest, with the removing device's own prefix
            // asked for and the name directly under it, or a connection probe.
            Touch::Delete(name) => match asked.as_slice() {
                [Asked::RemoveManifest(prefix)] => {
                    assert!(manifest_prefix(prefix) && name.starts_with(prefix.as_str()));
                    let seq = &name[prefix.len()..];
                    assert!(!seq.is_empty() && seq.bytes().all(|b| b.is_ascii_digit()));
                }
                [Asked::Any] => {
                    assert!(name.starts_with("probe/") && name.len() == 6 + 32);
                }
                _ => panic!("removed without asking"),
            },
            Touch::Get(_) | Touch::List(_) => {}
        }
    }
}

fn any_method() -> &'static str {
    match kani::any::<u8>() % 4 {
        0 => "GET",
        1 => "PUT",
        2 => "DELETE",
        _ => "POST",
    }
}

/// N1-N3 for every request whose target is `/v1/` and up to 12 more bytes: every route, short
/// names, and the traversal shapes (`o/../s/x`, `o//x`, `o/./x`, `list?prefix=..`).
#[kani::proof]
#[kani::stub(pile_protocol::request::verify, verify_either)]
#[kani::unwind(18)]
fn gateway_rules_for_short_targets() {
    let rest: [u8; 12] = kani::any();
    check(any_method(), format!("/v1/{}", any_ascii(&rest)));
}

/// N1-N3 for every name of a manifest's length: `/v1/o/m/`, any 32 bytes, `/`, up to 3 more:
/// every manifest name with a sequence number of up to 3 digits, and every near miss of that
/// shape (a prefix that isn't hex, `..` where the hex goes, another device's prefix).
#[kani::proof]
#[kani::stub(pile_protocol::request::verify, verify_either)]
#[kani::unwind(40)]
fn gateway_rules_for_manifest_names() {
    let writer: [u8; 32] = kani::any();
    let seq: [u8; 3] = kani::any();
    let writer = any_ascii(&writer);
    kani::assume(writer.len() == 32);
    check(any_method(), format!("/v1/o/m/{writer}/{}", any_ascii(&seq)));
}
