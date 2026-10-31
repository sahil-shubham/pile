//! The request budget (`docs/research/sync-server.md`, "The request budget"): what syncing two
//! devices costs, counted request by request, before (today: each device straight to the bucket
//! with a key of its own, looking for news every 30 s while pile is open) and after (pile's own
//! server, the doorbell open while pile is, looking every 5 minutes as a safety net).
//!
//! What's measured here is each kind of sync's cost, by counting: requests to the bucket
//! (before), and requests to the server and the bucket operations it made (after). A day is
//! those costs times how often each happens on that day (`Day`); the assumptions are written
//! next to each. `cargo test -p pile-sync --test budget -- --nocapture` prints the table the
//! doc carries.
//!
//! On Cloudflare: every request to the server is a Worker request and one Durable Object
//! request (its check, which for a manifest written or removed also begins the change before
//! the bucket's part), plus one more for a manifest written or removed (the change finished
//! after it); opening the doorbell is a Worker request and
//! two Durable Object requests (the check, then the socket handed to the object); the
//! doorbell's pings are free and an idle socket costs no duration
//! (https://developers.cloudflare.com/durable-objects/platform/pricing/). An R2 write or listing
//! is Class A, a read Class B, a removal free (https://developers.cloudflare.com/r2/pricing/).

mod common;

use std::sync::atomic::{AtomicU64, Ordering};

use common::{Device, MAC, PHONE};
use pile_server_native::Tally;
use pile_sync::server::ServerStore;
use pile_sync::{FolderStore, Keys, Report, Store, Sync};

/// A store that counts what goes through it.
struct Counting<S> {
    inner: S,
    puts: AtomicU64,
    gets: AtomicU64,
    lists: AtomicU64,
    deletes: AtomicU64,
    /// Writes and removals under `m/`, taken or not: each costs the server two more Durable
    /// Object requests.
    manifest_changes: AtomicU64,
}

impl<S> Counting<S> {
    fn new(inner: S) -> Self {
        Counting {
            inner,
            puts: AtomicU64::new(0),
            gets: AtomicU64::new(0),
            lists: AtomicU64::new(0),
            deletes: AtomicU64::new(0),
            manifest_changes: AtomicU64::new(0),
        }
    }

    fn take(&self) -> [u64; 5] {
        [&self.puts, &self.gets, &self.lists, &self.deletes, &self.manifest_changes].map(|n| n.swap(0, Ordering::Relaxed))
    }
}

fn bump(n: &AtomicU64) {
    n.fetch_add(1, Ordering::Relaxed);
}

impl<S: Store> Store for Counting<S> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
        bump(&self.puts);
        if name.starts_with("m/") {
            bump(&self.manifest_changes);
        }
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        bump(&self.gets);
        self.inner.get(name)
    }
    fn list(&self, prefix: &str) -> std::io::Result<Vec<String>> {
        bump(&self.lists);
        self.inner.list(prefix)
    }
    fn list_tagged(&self, prefix: &str) -> std::io::Result<Vec<(String, Option<String>)>> {
        bump(&self.lists);
        self.inner.list_tagged(prefix)
    }
    fn delete(&self, name: &str) -> std::io::Result<()> {
        bump(&self.deletes);
        if name.starts_with("m/") {
            bump(&self.manifest_changes);
        }
        self.inner.delete(name)
    }
}

/// What something cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Cost {
    /// Before: requests to the bucket. After: Worker requests.
    requests: f64,
    /// After: Durable Object requests.
    objects: f64,
    class_a: f64,
    class_b: f64,
}

impl std::ops::Add for Cost {
    type Output = Cost;
    fn add(self, o: Cost) -> Cost {
        Cost {
            requests: self.requests + o.requests,
            objects: self.objects + o.objects,
            class_a: self.class_a + o.class_a,
            class_b: self.class_b + o.class_b,
        }
    }
}

impl std::ops::Mul<f64> for Cost {
    type Output = Cost;
    fn mul(self, n: f64) -> Cost {
        Cost { requests: self.requests * n, objects: self.objects * n, class_a: self.class_a * n, class_b: self.class_b * n }
    }
}

/// The bucket's requests, as S3 bills them: writes and listings Class A, reads Class B.
fn before_cost([puts, gets, lists, deletes, _]: [u64; 5]) -> Cost {
    Cost {
        requests: (puts + gets + lists + deletes) as f64,
        objects: 0.0,
        class_a: (puts + lists) as f64,
        class_b: gets as f64,
    }
}

/// The server's requests and the bucket operations they made.
fn after_cost(spent: Tally, manifest_changes: u64) -> Cost {
    Cost {
        requests: spent.requests as f64,
        // One check per request but `hello` (a manifest's also begins its change); one more per
        // manifest written or removed (finished); one more per doorbell opened (its socket,
        // handed to the object).
        objects: (spent.requests - spent.hello + manifest_changes + spent.sockets) as f64,
        class_a: spent.class_a() as f64,
        class_b: spent.class_b() as f64,
    }
}

/// One edit's worth of typing: a paragraph added to a page that has some history.
fn burst(device: &Device, n: usize) {
    device.write("journal.md", |b| format!("{b}Paragraph {n}: the river was low and gold, and we walked home after.\n"));
}

fn sync(device: &Device, store: &dyn Store, keys: &Keys) -> Report {
    let report = Sync::new(&device.pile, store, keys, device.name).run(&common::now()).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    report
}

/// What each kind of sync costs.
#[derive(Debug)]
struct Costs {
    /// A look for news that finds none.
    idle: Cost,
    /// One device sending a burst of writing.
    push: Cost,
    /// The other taking it in.
    pull: Cost,
    /// The Mac's first sync of a 20 MB pile.
    first: Cost,
    /// A phone joining that pile: becoming a device, then its first pull.
    join: Cost,
    /// Opening the doorbell.
    bell: Cost,
}

/// Pages for a pile of `bytes`, about 50 KB each.
fn big_pile(device: &Device, bytes: usize) {
    let page = "The river was low and gold, and we walked home after. ".repeat(900);
    let mut written = 0;
    let mut i = 0;
    while written < bytes {
        let rel = format!("notes/page-{i:04}.md");
        std::fs::create_dir_all(device.path("notes")).unwrap();
        std::fs::write(device.path(&rel), format!("# Page {i}\n\n{page}\n")).unwrap();
        written += page.len();
        i += 1;
    }
}

const PILE_BYTES: usize = 20 << 20;

fn measure_before() -> Costs {
    let dir = tempfile::tempdir().unwrap();
    let keys = Keys::new(&[0x42; 32]);
    let store = Counting::new(FolderStore::new(dir.path()));
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    big_pile(&mac, PILE_BYTES);
    store.take();
    sync(&mac, &store, &keys);
    let first = before_cost(store.take());
    // Joining today: the link's claim note (one write), the connection check, the first pull.
    store.put_new("j/00000000000000000000000000000001", &keys.seal("j/claim", b"claim").unwrap()).unwrap();
    pile_sync::check_store(&store, &keys).unwrap();
    sync(&phone, &store, &keys);
    let join = before_cost(store.take());
    measure_steady(&mac, &phone, &store, &store, &keys, &|| before_cost(store.take()), &|| {}, first, join)
}

/// Each kind of steady sync, measured; `elapse` is a look's worth of time passing (the server's
/// `BUCKET_CHECK`: a look for news every 5 minutes always finds its look at the bucket due).
#[allow(clippy::too_many_arguments)]
fn measure_steady(
    mac: &Device,
    phone: &Device,
    mac_store: &dyn Store,
    phone_store: &dyn Store,
    keys: &Keys,
    spent: &dyn Fn() -> Cost,
    elapse: &dyn Fn(),
    first: Cost,
    join: Cost,
) -> Costs {
    // The page the bursts go to exists on both; then what's left to say is said.
    mac.write("journal.md", |_| "# Journal\n".into());
    elapse();
    for _ in 0..3 {
        sync(mac, mac_store, keys);
        sync(phone, phone_store, keys);
    }
    spent();
    let (mut push, mut pull) = (Cost::default(), Cost::default());
    const N: usize = 5;
    for n in 0..N {
        burst(mac, n);
        assert!(sync(mac, mac_store, keys).sent > 0);
        push = push + spent();
        assert_eq!(sync(phone, phone_store, keys).updated.len(), 1);
        pull = pull + spent();
    }
    let report = sync(phone, phone_store, keys);
    assert_eq!((report.sent, report.updated.len()), (0, 0));
    spent();
    elapse();
    let report = sync(phone, phone_store, keys);
    assert_eq!((report.sent, report.updated.len()), (0, 0));
    let idle = spent();
    Costs { idle, push: push * (1.0 / N as f64), pull: pull * (1.0 / N as f64), first, join, bell: Cost::default() }
}

fn measure_after() -> Costs {
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let (server, mut stores) = common::server_with(dir.path(), &master, 1);
    let mac_store = Counting::new(stores.remove(0));
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    big_pile(&mac, PILE_BYTES);
    let mut mark = server.counts();
    let mut tally = || {
        let now = server.counts();
        let spent = now - mark;
        mark = now;
        spent
    };
    tally();
    mac_store.take();
    sync(&mac, &mac_store, &keys);
    let first = after_cost(tally(), mac_store.take()[4]);
    // Joining: the invite, the join, the confirm and the waiting for it, the connection check
    // (it runs unchanged through the server), then the first pull.
    let phone_store = Counting::new(common::invited(&mac_store.inner, "iPhone", pile_protocol::device::DeviceKey::generate().unwrap(), &master));
    pile_sync::check_store(&phone_store, &keys).unwrap();
    sync(&phone, &phone_store, &keys);
    let join = after_cost(tally(), phone_store.take()[4]);
    let tally = std::cell::RefCell::new(tally);
    let spent = || after_cost((tally.borrow_mut())(), mac_store.take()[4] + phone_store.take()[4]);
    let elapse = || server.started.clock.advance(pile_server::control::BUCKET_CHECK);
    let mut costs = measure_steady(&mac, &phone, &mac_store, &phone_store, &keys, &spent, &elapse, first, join);
    let bell = pile_sync::server::Doorbell::open(&phone_store.inner);
    while !bell.is_open() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    costs.bell = spent();
    drop(bell);
    let _: &ServerStore = &phone_store.inner;
    costs
}

/// A day of syncing for two devices.
struct Day {
    name: &'static str,
    /// Hours each device has pile open (a Mac's app open is pile open).
    mac_hours: f64,
    phone_hours: f64,
    /// Times the phone's pile comes to the front that day.
    phone_sessions: f64,
    /// Bursts of writing, each a sync that sends.
    mac_bursts: f64,
    phone_bursts: f64,
}

const DAYS: [Day; 2] = [
    Day { name: "A normal writing day", mac_hours: 8.0, phone_hours: 1.0, phone_sessions: 8.0, mac_bursts: 30.0, phone_bursts: 10.0 },
    Day { name: "A heavy day", mac_hours: 14.0, phone_hours: 4.0, phone_sessions: 25.0, mac_bursts: 300.0, phone_bursts: 60.0 },
];

impl Day {
    /// Today: every 30 s while open; each burst is sent once and taken in once by the other.
    fn before(&self, c: &Costs) -> Cost {
        let looks = (self.mac_hours + self.phone_hours) * 120.0 + self.phone_sessions;
        let bursts = self.mac_bursts + self.phone_bursts;
        c.idle * (looks - 2.0 * bursts).max(0.0) + c.push * bursts + c.pull * bursts
    }

    /// With the server: every 5 minutes while open and once at each coming to the front; the
    /// doorbell opened at each (the Mac's once); each burst rings the other, which takes it in
    /// (now if it's open, at its next opening if not: the same cost).
    fn after(&self, c: &Costs) -> Cost {
        let looks = (self.mac_hours + self.phone_hours) * 12.0 + self.phone_sessions + 1.0;
        let bursts = self.mac_bursts + self.phone_bursts;
        c.idle * looks + c.push * bursts + c.pull * bursts + c.bell * (self.phone_sessions + 1.0)
    }
}

fn row(name: &str, before: Cost, after: Cost) -> String {
    format!(
        "| {name} | {:.0} | {:.0} / {:.0} | {:.0} | {:.0} | {:.0} / {:.0} |",
        before.requests, before.class_a, before.class_b, after.requests, after.objects, after.class_a, after.class_b
    )
}

#[test]
fn the_request_budget() {
    let (before, after) = (measure_before(), measure_after());
    println!("measured, before: {before:?}\nmeasured, after: {after:?}\n");
    println!("| | Before: bucket requests | Before: R2 Class A / B | After: Worker requests | After: DO requests | After: R2 Class A / B |");
    println!("|---|---|---|---|---|---|");
    println!("{}", row("One look for news, nothing new", before.idle, after.idle));
    println!("{}", row("Sending one burst of writing", before.push, after.push));
    println!("{}", row("Taking it in on the other device", before.pull, after.pull));
    for day in &DAYS {
        println!("{}", row(day.name, day.before(&before), day.after(&after)));
    }
    println!("{}", row("First sync of a 20 MB pile", before.first, after.first));
    println!("{}", row("A phone joining it", before.join, after.join));

    // What the server is for: a look for news that finds none costs at most one bucket
    // operation, the server's own look at `m/` for writing that went straight to the bucket
    // (one a pile per BUCKET_CHECK, which a look every 5 minutes always finds due), where a
    // device on the bucket lists twice; and a normal day costs a small part of the free plan's
    // day.
    assert_eq!((after.idle.class_a, after.idle.class_b), (1.0, 0.0), "{after:?}");
    assert!(before.idle.class_a >= 2.0, "{before:?}");
    let normal = DAYS[0].after(&after);
    assert!(normal.requests < 2_000.0 && normal.objects < 2_500.0, "{normal:?}");
    assert!(normal.class_a < DAYS[0].before(&before).class_a / 5.0, "{normal:?}");
    // A first sync and a join are one request per object, and well inside a day's free plan.
    assert!(after.first.requests < 10_000.0 && after.join.requests < 10_000.0, "{after:?}");
}
