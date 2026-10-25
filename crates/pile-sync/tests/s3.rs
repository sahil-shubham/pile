//! The same scenario through a real S3-compatible bucket (R2, AWS, or MinIO locally), in a bucket
//! made for the run: `PILE_S3="<endpoint> <key id> <secret> [region]" cargo test -p pile-sync
//! --test s3 -- --ignored` (region `auto` if left out). The credentials must be allowed to make
//! buckets.

mod common;

use std::time::Duration;

use pile_sync::{Keys, S3Store, Store, check_store};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

#[test]
#[ignore = "needs a bucket: PILE_S3=\"<endpoint> <key id> <secret> [region]\""]
fn a_pile_travels_through_a_real_bucket() {
    let Ok(spec) = std::env::var("PILE_S3") else {
        eprintln!("PILE_S3 isn't set");
        return;
    };
    let parts: Vec<&str> = spec.split_whitespace().collect();
    let (endpoint, key, secret, region) = match parts.as_slice() {
        [endpoint, key, secret] => (*endpoint, *key, *secret, "auto"),
        [endpoint, key, secret, region] => (*endpoint, *key, *secret, *region),
        _ => panic!("PILE_S3 is \"<endpoint> <key id> <secret> [region]\""),
    };
    let name = format!("pile-test-{}", std::process::id());
    let bucket = Bucket::new(
        endpoint.parse().unwrap(),
        UrlStyle::Path,
        name.clone(),
        region.to_owned(),
    )
    .unwrap();
    let creds = Credentials::new(key, secret);
    let url = bucket.create_bucket(&creds).sign(Duration::from_secs(60));
    let made = ureq::put(url.as_str()).send_empty().unwrap();
    assert!(made.status().is_success(), "made the bucket");

    let store = S3Store::new(endpoint, region, UrlStyle::Path, &name, key, secret).unwrap();
    // Write-once, and listing past a page.
    assert!(store.put_new("probe/x", b"one").unwrap());
    assert!(
        !store.put_new("probe/x", b"two").unwrap(),
        "never overwritten"
    );
    assert_eq!(store.get("probe/x").unwrap().as_deref(), Some(&b"one"[..]));
    assert_eq!(store.get("probe/missing").unwrap(), None);
    store.delete("probe/x").unwrap();
    assert_eq!(store.list("probe/").unwrap(), Vec::<String>::new());
    // A connection's check: written, read back, removed.
    check_store(&store, &Keys::new(&[9; 32])).unwrap();
    assert_eq!(store.list("").unwrap(), Vec::<String>::new());

    common::travels(&store, &Keys::new(&[9; 32]), || {
        store
            .list("")
            .unwrap()
            .iter()
            .map(|n| store.get(n).unwrap().unwrap())
            .collect()
    });
}
