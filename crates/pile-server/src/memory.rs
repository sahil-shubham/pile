//! A bucket in memory: for tests of the rules, and for counting what reaches a bucket.

use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Bucket, Object, Page, Put, PutError};

#[derive(Default)]
pub struct Memory {
    objects: Mutex<BTreeMap<String, (Vec<u8>, String)>>,
    written: AtomicU64,
}

impl Memory {
    pub fn new() -> Memory {
        Memory::default()
    }

    /// Every object's name and bytes, as the bucket holds them.
    pub fn contents(&self) -> Vec<(String, Vec<u8>)> {
        self.objects
            .lock()
            .unwrap()
            .iter()
            .map(|(n, (b, _))| (n.clone(), b.clone()))
            .collect()
    }
}

impl Bucket for Memory {
    type Body = Vec<u8>;

    fn kind(&self) -> &'static str {
        "memory"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<Vec<u8>>>> {
        Ok(self.objects.lock().unwrap().get(name).map(|(bytes, etag)| Object {
            body: bytes.clone(),
            len: bytes.len() as u64,
            etag: etag.clone(),
        }))
    }

    async fn put_new(
        &self,
        name: &str,
        body: Vec<u8>,
        len: u64,
        sha256: [u8; 32],
    ) -> Result<Put, PutError> {
        if body.len() as u64 != len || pile_protocol::sha256(&body) != sha256 {
            return Err(PutError::Mismatch);
        }
        let mut objects = self.objects.lock().unwrap();
        if objects.contains_key(name) {
            return Ok(Put::Taken);
        }
        let n = self.written.fetch_add(1, Ordering::Relaxed);
        let etag = format!("{}-{n}", pile_protocol::hex(&sha256[..8]));
        objects.insert(name.to_owned(), (body, etag.clone()));
        Ok(Put::Written { etag })
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        use std::ops::Bound::{Excluded, Included, Unbounded};
        let objects = self.objects.lock().unwrap();
        let start = match after {
            Some(after) if after >= prefix => Excluded(after),
            _ => Included(prefix),
        };
        let mut names: Vec<(String, String)> = objects
            .range::<str, _>((start, Unbounded))
            .take_while(|(n, _)| n.starts_with(prefix))
            .map(|(n, (_, etag))| (n.clone(), etag.clone()))
            .take(limit + 1)
            .collect();
        let next = if names.len() > limit {
            names.truncate(limit);
            names.last().map(|(n, _)| n.clone())
        } else {
            None
        };
        Ok(Page { names, next })
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        self.objects.lock().unwrap().remove(name);
        Ok(())
    }
}
