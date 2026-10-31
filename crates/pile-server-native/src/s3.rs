//! Any S3 bucket that honours `If-None-Match: *` as the server's bucket (R2 by its S3 API,
//! AWS, MinIO), with a key kept on the server's machine, never on a device. Requests are
//! signed with SigV4 (`rusty-s3`) and sent with the same HTTP client pile-sync uses, on the
//! runtime's blocking threads.
//!
//! A write is spooled to a temporary file while its length and SHA-256 are checked, and only
//! then sent: a body that isn't the one signed never reaches the bucket under a name that can
//! be written only once. Reads stream.

use std::io::{self, Read, Write};
use std::time::Duration;

use futures::StreamExt;
use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket as S3Bucket, Credentials, S3Action, UrlStyle};
use sha2::{Digest, Sha256};

use crate::Body;
use pile_server::{Bucket, Listed, Object, Page, Put, PutError};

const SIGNED_FOR: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub struct S3 {
    bucket: S3Bucket,
    credentials: Credentials,
    http: ureq::Agent,
}

impl S3 {
    /// `endpoint` is `https://…` (or `http://` for a local MinIO).
    pub fn new(endpoint: &str, region: &str, bucket: &str, key_id: &str, secret: &str, style: UrlStyle) -> io::Result<S3> {
        let url = endpoint.parse().map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("endpoint: {e}")))?;
        let bucket = S3Bucket::new(url, style, bucket.to_owned(), region.to_owned())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("bucket: {e}")))?;
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let http = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(300)))
            .build()
            .into();
        Ok(S3 { bucket, credentials: Credentials::new(key_id, secret), http })
    }
}

fn failed(what: &str, status: u16) -> io::Error {
    io::Error::other(format!("{what}: the bucket answered HTTP {status}"))
}

fn unquoted(etag: &str) -> String {
    etag.trim_matches('"').to_owned()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> io::Result<T> + Send + 'static) -> io::Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(io::Error::other)?
}

impl Bucket for S3 {
    type Body = Body;

    fn kind(&self) -> &'static str {
        "s3"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<Body>>> {
        let url = self.bucket.get_object(Some(&self.credentials), name).sign(SIGNED_FOR);
        let (http, name) = (self.http.clone(), name.to_owned());
        let (meta_tx, meta_rx) = tokio::sync::oneshot::channel();
        let (tx, rx) = tokio::sync::mpsc::channel::<io::Result<Vec<u8>>>(4);
        tokio::task::spawn_blocking(move || {
            let response = match http.get(url.as_str()).call() {
                Ok(r) => r,
                Err(e) => {
                    let _ = meta_tx.send(Err(io::Error::other(format!("can't reach the bucket ({e})"))));
                    return;
                }
            };
            let status = response.status().as_u16();
            if status != 200 {
                let _ = meta_tx.send(if status == 404 { Ok(None) } else { Err(failed(&format!("reading {name}"), status)) });
                return;
            }
            let len = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok()).unwrap_or(0u64);
            let etag = response.headers().get("etag").and_then(|v| v.to_str().ok()).map(unquoted).unwrap_or_default();
            let _ = meta_tx.send(Ok(Some((len, etag))));
            let mut reader = response.into_body().into_reader();
            let mut buf = vec![0u8; 64 << 10];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        if tx.blocking_send(Ok(buf[..n].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.blocking_send(Err(e));
                        return;
                    }
                }
            }
        });
        let Some((len, etag)) = meta_rx.await.map_err(|_| io::Error::other("the bucket's read stopped"))?? else {
            return Ok(None);
        };
        let stream = futures::stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|chunk| (chunk, rx)) });
        Ok(Some(Object { body: Body(axum::body::Body::from_stream(stream)), len, etag }))
    }

    async fn put_new(&self, name: &str, body: Body, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        let mut spool = tempfile::tempfile().map_err(PutError::Io)?;
        let mut hash = Sha256::new();
        let mut seen = 0u64;
        let mut stream = body.0.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| PutError::Io(io::Error::other(format!("reading the body: {e}"))))?;
            seen += chunk.len() as u64;
            if seen > len {
                return Err(PutError::Mismatch);
            }
            hash.update(&chunk);
            spool.write_all(&chunk).map_err(PutError::Io)?;
        }
        if seen != len || <[u8; 32]>::from(hash.finalize()) != sha256 {
            return Err(PutError::Mismatch);
        }
        let url = self.bucket.put_object(Some(&self.credentials), name).sign(SIGNED_FOR);
        let (http, name) = (self.http.clone(), name.to_owned());
        blocking(move || {
            use std::io::Seek;
            spool.rewind()?;
            let response = http
                .put(url.as_str())
                .header("If-None-Match", "*")
                .header("Content-Length", len.to_string())
                .send(ureq::SendBody::from_owned_reader(spool))
                .map_err(|e| io::Error::other(format!("can't reach the bucket ({e})")))?;
            match response.status().as_u16() {
                200..=299 => {
                    let etag = response.headers().get("etag").and_then(|v| v.to_str().ok()).map(unquoted).unwrap_or_default();
                    Ok(Put::Written { etag })
                }
                412 | 409 => Ok(Put::Taken),
                status => Err(failed(&format!("writing {name}"), status)),
            }
        })
        .await
        .map_err(PutError::Io)
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        let mut action = self.bucket.list_objects_v2(Some(&self.credentials));
        action.with_prefix(prefix);
        if let Some(after) = after {
            action.with_start_after(after);
        }
        action.with_max_keys(limit);
        let url = action.sign(SIGNED_FOR);
        let http = self.http.clone();
        blocking(move || {
            let response = http.get(url.as_str()).call().map_err(|e| io::Error::other(format!("can't reach the bucket ({e})")))?;
            let status = response.status().as_u16();
            let text = response.into_body().read_to_string().map_err(|e| io::Error::other(format!("listing: {e}")))?;
            if status != 200 {
                return Err(failed("listing", status));
            }
            let page = ListObjectsV2::parse_response(&text).map_err(|e| io::Error::other(format!("listing: {e}")))?;
            let names: Vec<Listed> =
                page.contents.into_iter().map(|o| Listed { etag: unquoted(&o.etag), name: o.key, size: o.size }).collect();
            let next = page.next_continuation_token.and(names.last().map(|l| l.name.clone()));
            Ok(Page { names, next })
        })
        .await
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        let url = self.bucket.delete_object(Some(&self.credentials), name).sign(SIGNED_FOR);
        let (http, name) = (self.http.clone(), name.to_owned());
        blocking(move || {
            let response = http.delete(url.as_str()).call().map_err(|e| io::Error::other(format!("can't reach the bucket ({e})")))?;
            match response.status().as_u16() {
                200..=299 | 404 => Ok(()),
                status => Err(failed(&format!("removing {name}"), status)),
            }
        })
        .await
    }
}
