//! The recovery kit: one self-contained HTML page (no script, nothing loaded from elsewhere)
//! with the 24 recovery words and where the bucket is, saved through the Save panel and printed
//! from the browser (`docs/research/recovery-kit.md` §3.5, §5). It never holds a token, a
//! secret or the key in any other form.

use pile_sync::connection::Connection;
use pile_sync::phrase;

/// The name the Save panel suggests.
pub const FILE_NAME: &str = "pile Recovery Kit.html";

/// `YYYY-MM-DD` as people write it: `27 Oct 2026`. Anything else comes back as it was.
pub fn day(date: &str) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut parts = date.splitn(3, '-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(year), Some(month), Some(d)) => {
            match (month.parse::<usize>(), d.parse::<u32>()) {
                (Ok(m @ 1..=12), Ok(d)) => format!("{d} {} {year}", MONTHS[m - 1]),
                _ => date.to_owned(),
            }
        }
        _ => date.to_owned(),
    }
}

/// Where the pile is, as the kit says it, and how to get back to it.
struct Place {
    /// "Cloudflare R2. Account ID … Bucket …"
    where_: String,
    /// What to do on a new device.
    recover: &'static str,
}

fn place(connection: &Connection) -> Place {
    if let Some(server) = &connection.server {
        // The address without its scheme: the kit loads nothing, and holds no link.
        let host = connection.place();
        let bucket = match (&server.bucket, &server.account) {
            (Some(bucket), Some(account)) => format!(" Its bucket: Cloudflare R2, account ID {account}, bucket {bucket}."),
            (Some(bucket), None) => format!(" Its bucket: {bucket}."),
            _ => String::new(),
        };
        let on_cloudflare = pile_sync::cloudflare::worker_of(&server.url).is_some();
        return Place {
            where_: format!("pile's server: {host}.{bucket}"),
            recover: if on_cloudflare {
                "Install pile on a Mac. In Terminal, run pile sync server recover, give it the server's address \
                 above, allow pile in Cloudflare with the login above, and type the words. pile brings back your \
                 notes and their history. If the server is gone, choose Recover with your recovery words… in \
                 Settings → Sync instead, and pick the bucket above."
            } else {
                "On the computer that runs pile-server, run pile-server --setup: it prints a setup code. Install \
                 pile on a new device and run pile sync server setup with that code and these words. pile brings \
                 back your notes and their history."
            },
        };
    }
    let account = connection
        .minted
        .as_ref()
        .map(|m| m.account.clone())
        .or_else(|| {
            connection
                .endpoint
                .strip_prefix("https://")
                .and_then(|host| host.strip_suffix(".r2.cloudflarestorage.com"))
                .map(str::to_owned)
        });
    let folder = connection.endpoint.strip_prefix("file://");
    if let (Some(path), None) = (folder, &connection.minted) {
        return Place {
            where_: format!("A folder: {path}."),
            recover: "Install pile and connect it to the folder above with these words. pile \
                      brings back your notes and their history.",
        };
    }
    match (account, connection.minted.is_some()) {
        (Some(account), true) => Place {
            where_: format!(
                "Cloudflare R2. Account ID {account}. Bucket {}.",
                connection.bucket
            ),
            recover: "Install pile on a Mac. In Settings → Sync, choose Recover with your \
                      recovery words…, type the words, sign in with the Cloudflare account \
                      above, and pick the bucket above. pile brings back your notes and their \
                      history.",
        },
        (Some(account), false) => Place {
            where_: format!(
                "Cloudflare R2. Account ID {account}. Bucket {}. To recover, make a new access \
                 key for this bucket in Cloudflare's dashboard (R2 → Manage API tokens).",
                connection.bucket
            ),
            recover: "Install pile. In Settings → Sync, choose Recover with your recovery \
                      words…, type the words, then choose Another S3 bucket… and enter the \
                      bucket above with the new key. pile brings back your notes and their \
                      history.",
        },
        (None, _) => Place {
            where_: format!(
                "Endpoint {}, region {}, bucket {}. To recover, make a new access key for this \
                 bucket in your provider's dashboard.",
                connection.endpoint,
                connection.region(),
                connection.bucket
            ),
            recover: "Install pile. In Settings → Sync, choose Recover with your recovery \
                      words…, type the words, then choose Another S3 bucket… and enter the \
                      bucket above with the new key. pile brings back your notes and their \
                      history.",
        },
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// The kit for `connection`, whose words are `words`, made on `device` on `date`
/// (`YYYY-MM-DD`).
pub fn page(
    connection: &Connection,
    words: &[&str; phrase::COUNT],
    device: &str,
    date: &str,
) -> String {
    let place = place(connection);
    let grid: String = words
        .iter()
        .enumerate()
        .map(|(i, word)| {
            format!(
                "<li><span class=\"n\">{}</span><span class=\"w\">{}</span></li>",
                i + 1,
                escape(word)
            )
        })
        .collect();
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>pile Recovery Kit</title>
<style>
@page {{ size: auto; margin: 14mm; }}
* {{ box-sizing: border-box; }}
body {{ margin: 0 auto; max-width: 46rem; padding: 2rem 1.5rem; color: #111; background: #fff;
  font: 11pt/1.45 -apple-system, "Helvetica Neue", Helvetica, Arial, sans-serif; }}
h1 {{ font-size: 20pt; margin: 0 0 .2rem; }}
.made {{ color: #555; margin: 0 0 1.2rem; }}
h2 {{ font-size: 11pt; margin: 1.1rem 0 .3rem; }}
p {{ margin: 0 0 .5rem; }}
.blank {{ display: inline-block; min-width: 18rem; border-bottom: 1px solid #333; height: 1.1em; }}
ol {{ list-style: none; padding: 0; margin: .4rem 0 0; display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: .35rem 1rem; border: 1.5px solid #111; border-radius: 6px; padding: .8rem 1rem; }}
li {{ display: flex; gap: .5rem; align-items: baseline; }}
.n {{ color: #666; width: 1.4rem; text-align: right; font-size: 9.5pt; }}
.w {{ font: 13pt/1.3 ui-monospace, "SF Mono", Menlo, monospace; font-weight: 600; }}
.keep {{ border-top: 1px solid #bbb; margin-top: 1.1rem; padding-top: .6rem; }}
@media print {{ body {{ padding: 0; max-width: none; }} }}
</style>
</head>
<body>
<h1>pile Recovery Kit</h1>
<p class="made">Made {made} on {device}.</p>

<h2>Where your pile is</h2>
<p>{where_}</p>
<p>Cloudflare login email: <span class="blank"></span></p>

<h2>Your 24 recovery words</h2>
<ol>{grid}</ol>

<h2>What these words do</h2>
<p>They are the key to your notes. The words alone can't reach your bucket, and your Cloudflare login alone can't read your notes. With both, you can get everything back on a new device. Keep your Cloudflare login working, including its two-step backup codes.</p>

<h2>To get your pile back</h2>
<p>{recover} Your pictures and other files come back too.</p>

<div class="keep">
<h2>Keep it safe</h2>
<p>Print it, or write the words by hand. Keep it with your passport or important papers, and give a copy to someone you trust. Don't keep it only on your computer, don't photograph it, and don't write your Cloudflare password here. These are not a crypto wallet's words: never type them anywhere but pile. Nobody can recover them for you, including whoever helped you set up pile.</p>
<p>Other copy kept at: <span class="blank"></span></p>
</div>
</body>
</html>
"#,
        made = escape(&day(date)),
        device = escape(device),
        where_ = escape(&place.where_),
        recover = escape(place.recover),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pile_sync::connection::Minted;

    #[test]
    fn the_page_holds_the_words_and_the_place_and_nothing_secret() {
        let master = [0x5au8; 32];
        let connection = Connection {
            endpoint: "https://0123456789abcdef0123456789abcdef.r2.cloudflarestorage.com".into(),
            bucket: "pile-k3f9abcd".into(),
            key_id: "token-id-5f2e".into(),
            secret: "secret-9c41d7".into(),
            minted: Some(Minted {
                account: "0123456789abcdef0123456789abcdef".into(),
                name: "pile · Mac · 2026-10-27 · k3f9".into(),
            }),
            ..Connection::default()
        }
        .with_master(&master);
        let words = phrase::words(&master);
        let html = page(&connection, &words, "Sahil's MacBook Pro", "2026-10-27");

        let mut at = 0;
        for (i, word) in words.iter().enumerate() {
            let cell = format!("<span class=\"n\">{}</span><span class=\"w\">{word}</span>", i + 1);
            let found = html[at..].find(&cell).unwrap_or_else(|| panic!("word {}", i + 1));
            at += found + cell.len();
        }
        for there in ["pile-k3f9abcd", "0123456789abcdef0123456789abcdef", "27 Oct 2026"] {
            assert!(html.contains(there), "{there}");
        }
        assert!(html.contains("Your pictures and other files come back too."));
        assert!(!html.contains("snapshots"), "files travel through sync now");
        for secret in [
            connection.key_id.as_str(),
            connection.secret.as_str(),
            connection.key.as_str(),
            "pile · Mac",
        ] {
            assert!(!html.contains(secret), "{secret}");
        }
        for loads in ["<script", "src=", "href=", "url(", "@import", "http://", "https://"] {
            assert!(!html.contains(loads), "{loads}");
        }
    }

    #[test]
    fn a_server_pile_s_kit_names_the_server_and_its_bucket_and_how_to_recover_through_it() {
        let master = [0x5au8; 32];
        let key = pile_protocol::device::DeviceKey::from_seed(&[7; 32]);
        let mut connection = Connection::on_server("https://pile-k3f9abcd.someone.workers.dev", &key, &master);
        let server = connection.server.as_mut().unwrap();
        server.bucket = Some("pile-j0urnal1".into());
        server.account = Some("0123456789abcdef0123456789abcdef".into());
        let words = phrase::words(&master);
        let html = page(&connection, &words, "Sahil's MacBook Pro", "2026-10-31");
        for there in [
            "pile's server: pile-k3f9abcd.someone.workers.dev.",
            "Its bucket: Cloudflare R2, account ID 0123456789abcdef0123456789abcdef, bucket pile-j0urnal1.",
            "pile sync server recover",
        ] {
            assert!(html.contains(&escape(there)), "{there}");
        }
        for secret in [connection.key.as_str(), connection.server.as_ref().unwrap().device_key.as_str()] {
            assert!(!html.contains(secret), "{secret}");
        }
        for loads in ["<script", "src=", "href=", "url(", "@import", "http://", "https://"] {
            assert!(!html.contains(loads), "{loads}");
        }

        // Its own pile-server: a setup code from it.
        let own = Connection::on_server("https://pile.example.net", &key, &master);
        let html = page(&own, &words, "Sahil's MacBook Pro", "2026-10-31");
        assert!(html.contains("pile-server --setup"), "{html}");
    }
}
