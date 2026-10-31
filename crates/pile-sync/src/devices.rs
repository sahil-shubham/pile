//! The devices that sync through a bucket, for Settings: each one the bucket knows from its
//! manifests (this one, and the others `Sync` took writing from), with the token pile minted
//! for it when it has one (the note each leaves as it joins, `Connection::claim`), and the
//! devices this one added that haven't joined yet (`Connection::invites`).

use std::io;

use pile_core::PileDir;

use crate::Sync;
use crate::connection::{Claim, Connection, open_claim};

/// A device that syncs through the bucket, or was added to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    /// Its writer id; `None` for a device added that hasn't joined yet.
    pub writer: Option<String>,
    /// Its name, as it last said (its manifest), or as it was added.
    pub name: String,
    /// This device.
    pub this: bool,
    pub key: Key,
    /// Removing it from here is possible: a token of its own (not this device's, nor shared),
    /// and this device's own token is pile's, so this device knows the account it's in.
    pub removable: bool,
}

/// The key a device reaches the bucket with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Key {
    /// A token pile minted for it alone: removing it cuts off that device only.
    Own { token: String, name: String },
    /// Added here and not joined yet: the token its link holds.
    Invited { token: String, name: String },
    /// A key it shares with others: it joined with a link that carried another device's key
    /// (before devices had their own, or a bucket whose key was entered by hand). It can't be
    /// cut off alone.
    Shared,
    /// A device on pile's own server, by its id there: removing it there refuses it from its
    /// next request. When it was added (and by which device), and removed if it was (seconds
    /// since 1970).
    Server { id: String, added: i64, by: Option<String>, removed: Option<i64> },
}

impl Key {
    /// The token's id and its name in Cloudflare, when it's one pile minted.
    pub fn token(&self) -> Option<(&str, &str)> {
        match self {
            Key::Own { token, name } | Key::Invited { token, name } => Some((token, name)),
            Key::Shared | Key::Server { .. } => None,
        }
    }
}

/// The devices on pile's own server (`store`), this one (named `name`) first, then the others by
/// name, removed ones last: each named as the device that added it sealed its name (`keys`
/// open it; the server can't); one whose name doesn't open, as its id's start.
pub fn on_server(store: &crate::server::ServerStore, keys: &crate::Keys, name: &str) -> io::Result<Vec<Device>> {
    let me = store.device().to_string();
    let listed = store.devices()?;
    let mut out: Vec<Device> = listed
        .devices
        .iter()
        .map(|d| {
            let this = d.id == me;
            Device {
                writer: None,
                name: if this {
                    name.to_owned()
                } else {
                    crate::server::ServerStore::device_name(keys, d).unwrap_or_else(|| format!("Device {}", &d.id[..d.id.len().min(8)]))
                },
                this,
                key: Key::Server { id: d.id.clone(), added: d.added, by: d.by.clone(), removed: d.removed.as_ref().map(|r| r.at) },
                removable: !this && d.removed.is_none(),
            }
        })
        .collect();
    out.sort_by(|a, b| {
        let gone = |d: &Device| matches!(d.key, Key::Server { removed: Some(_), .. });
        (!a.this, gone(a), a.name.to_lowercase()).cmp(&(!b.this, gone(b), b.name.to_lowercase()))
    });
    Ok(out)
}

/// The devices syncing through `connection`'s bucket, this one (named `name`) first, the rest
/// by name. Reads the devices' notes in the bucket (`j/`); which devices sent writing comes
/// from this device's record of its last sync, so one that has only just joined shows from
/// its note, and one that never syncs with a key of its own shows once its writing arrives.
/// A device whose token was removed is left out (its writing stays in the pile).
pub fn list(pile: &PileDir, connection: &Connection, name: &str) -> io::Result<Vec<Device>> {
    if let Some(server) = &connection.server {
        return on_server(&server.store()?, &connection.keys()?, name);
    }
    let (store, keys) = (connection.store()?, connection.keys()?);
    let seen = Sync::new(pile, store.as_ref(), &keys, name)
        .load_state()
        .seen;
    let mut notes: Vec<Claim> = Vec::new();
    for stored in store.list("j/")? {
        let Some(sealed) = store.get(&stored)? else {
            continue;
        };
        match open_claim(&keys, &stored, &sealed) {
            Ok(note) => notes.push(note),
            // The bucket isn't trusted: a note that doesn't open names no device.
            Err(e) => eprintln!("pile: a device's note in the bucket doesn't open: {e}"),
        }
    }
    let gone = |token: &str| {
        notes
            .iter()
            .any(|n| n.removed.is_some() && n.token == token)
    };
    // Each device that took a token, removed ones included: a device cut off isn't one that
    // shares a key.
    let took = |writer: &str| {
        notes
            .iter()
            .any(|n| n.removed.is_none() && n.writer == writer)
    };
    let claims: Vec<&Claim> = notes
        .iter()
        .filter(|n| n.removed.is_none() && !gone(&n.token))
        .collect();
    let me = pile.writer();
    // Only a device whose own token pile minted knows the account to remove another's from.
    let here = connection.minted.is_some();
    let mut out = vec![Device {
        writer: Some(me.to_owned()),
        name: name.to_owned(),
        this: true,
        key: match &connection.minted {
            Some(minted) => Key::Own {
                token: connection.key_id.clone(),
                name: minted.name.clone(),
            },
            None => Key::Shared,
        },
        removable: false,
    }];
    let mut others = Vec::new();
    for claim in &claims {
        let shares = claim.token == connection.key_id;
        if claim.writer == me && shares {
            continue;
        }
        others.push(Device {
            name: seen
                .get(&claim.writer)
                .map_or_else(|| claim.device.clone(), |s| s.name.clone()),
            this: false,
            // Another device that took this one's token (a link copied from here before
            // devices had their own) shares it.
            key: if shares {
                Key::Shared
            } else {
                Key::Own {
                    token: claim.token.clone(),
                    name: claim.name.clone(),
                }
            },
            removable: here && !shares,
            writer: Some(claim.writer.clone()),
        });
    }
    for (writer, seen) in &seen {
        if writer != me && !took(writer) {
            others.push(Device {
                writer: Some(writer.clone()),
                name: seen.name.clone(),
                this: false,
                key: Key::Shared,
                removable: false,
            });
        }
    }
    for invite in &connection.invites {
        if !gone(&invite.token) && !claims.iter().any(|c| c.token == invite.token) {
            others.push(Device {
                writer: None,
                name: invite.device.clone(),
                this: false,
                key: Key::Invited {
                    token: invite.token.clone(),
                    name: invite.name.clone(),
                },
                removable: here,
            });
        }
    }
    others.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(others);
    Ok(out)
}
