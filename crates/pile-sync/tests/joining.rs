//! Devices joining a bucket with tokens of their own, on a folder carrier: who took which
//! token, the devices list every Settings shows, and removing one.

mod common;

use common::{Device, MAC, PHONE};
use pile_sync::connection::{Connection, Invite, Minted};
use pile_sync::devices::{self, Key};

const OLD_PHONE: &str = "01JA0000000000000000000009";

fn minted(bucket: &std::path::Path, token: &str, name: &str) -> Connection {
    Connection {
        endpoint: format!("file://{}", bucket.display()),
        key_id: token.into(),
        key: "07".repeat(32),
        minted: Some(Minted {
            account: "acct".into(),
            name: name.into(),
        }),
        ..Connection::default()
    }
}

#[test]
fn every_device_shows_with_its_own_token_and_a_removed_one_goes() {
    let bucket = tempfile::tempdir().unwrap();
    let mut mac_link = minted(bucket.path(), "mac-token", "pile · Mac · 2026-10-25");
    mac_link.invites = vec![
        Invite {
            token: "phone-token".into(),
            name: "pile · iPhone · 2026-10-26".into(),
            device: "iPhone".into(),
        },
        Invite {
            token: "ipad-token".into(),
            name: "pile · iPad · 2026-10-26".into(),
            device: "iPad".into(),
        },
    ];
    let phone_link = minted(bucket.path(), "phone-token", "pile · iPhone · 2026-10-26");
    // A phone that joined with a link carrying the Mac's own key, before devices had their
    // own: it shares the Mac's key and leaves no note.
    let old_link = Connection {
        minted: None,
        invites: Vec::new(),
        ..mac_link.clone()
    };
    let (mac, phone, old) = (
        Device::new(MAC, "Mac"),
        Device::new(PHONE, "iPhone"),
        Device::new(OLD_PHONE, "Old phone"),
    );
    mac_link.claim(MAC, "Mac", "2026-10-25").unwrap();
    phone_link.claim(PHONE, "iPhone", "2026-10-26").unwrap();
    old_link
        .claim(OLD_PHONE, "Old phone", "2026-10-26")
        .unwrap();
    // The iPhone's link used again, on another device: refused.
    assert!(
        phone_link
            .claim(OLD_PHONE, "Old phone", "2026-10-26")
            .is_err()
    );

    let store = mac_link.store().unwrap();
    let keys = mac_link.keys().unwrap();
    mac.write("days/2026-10-26.md", |_| "from the Mac\n".into());
    mac.sync(store.as_ref(), &keys);
    phone.write("notes/phone.md", |_| "from the phone\n".into());
    phone.sync(store.as_ref(), &keys);
    old.write("notes/old.md", |_| "from the old phone\n".into());
    old.sync(store.as_ref(), &keys);
    mac.sync(store.as_ref(), &keys);

    let shown = |connection: &Connection| {
        devices::list(&mac.pile, connection, "Mac")
            .unwrap()
            .into_iter()
            .map(|d| {
                let removes = d
                    .removable
                    .then(|| d.key.token().map(|(t, _)| t.to_owned()))
                    .flatten();
                (d.name, d.this, d.key, removes)
            })
            .collect::<Vec<_>>()
    };
    let own = |token: &str, name: &str| Key::Own {
        token: token.into(),
        name: name.into(),
    };
    assert_eq!(
        shown(&mac_link),
        [
            (
                "Mac".into(),
                true,
                own("mac-token", "pile · Mac · 2026-10-25"),
                None
            ),
            ("Old phone".into(), false, Key::Shared, None),
            (
                "iPad".into(),
                false,
                Key::Invited {
                    token: "ipad-token".into(),
                    name: "pile · iPad · 2026-10-26".into()
                },
                Some("ipad-token".into())
            ),
            (
                "iPhone".into(),
                false,
                own("phone-token", "pile · iPhone · 2026-10-26"),
                Some("phone-token".into())
            ),
        ]
    );

    // The iPhone and the iPad removed (their tokens deleted in Cloudflare): both go from
    // every device's list; the old phone still shares the Mac's key.
    mac_link
        .removed("phone-token", "pile · iPhone · 2026-10-26", "2026-10-28")
        .unwrap();
    mac_link
        .removed("ipad-token", "pile · iPad · 2026-10-26", "2026-10-28")
        .unwrap();
    let names: Vec<String> = shown(&mac_link).into_iter().map(|d| d.0).collect();
    assert_eq!(names, ["Mac", "Old phone"]);
    // Nothing the devices wrote went anywhere.
    mac.sync(store.as_ref(), &keys);
    assert_eq!(
        mac.read("notes/phone.md").as_deref(),
        Some("from the phone\n")
    );
    assert_eq!(
        mac.read("notes/old.md").as_deref(),
        Some("from the old phone\n")
    );

    // On a bucket whose key was entered by hand, every device shares it: none is removable.
    let by_hand = Connection {
        minted: None,
        invites: Vec::new(),
        ..mac_link.clone()
    };
    for device in devices::list(&mac.pile, &by_hand, "Mac").unwrap() {
        assert!(!device.removable, "{device:?}");
    }
}
