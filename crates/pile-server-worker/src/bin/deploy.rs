//! `cargo run -p pile-server-worker --bin deploy -- <command>`: the proof of concept's Worker
//! on the Cloudflare account `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN` name (from the
//! environment, else `~/.config/pile-poc/cloudflare.env`). Only ever `pile-poc-*` things; see
//! `pile_server_worker::deploy::guard`.
//!
//! - `deploy`: a new Worker and its bucket; prints its address and the first
//!   device's setup code, as text and as a QR code. The phase 0 build is never deployed
//!   from here, only by the Phase 0 suite (crates/pile-sync/tests/worker.rs);
//! - `bucket`: a bare `pile-poc-*` bucket, for a scratch pile to sync straight to before it
//!   moves onto pile's server (`docs/research/migration.md`'s rehearsal);
//! - `onto <pile-poc-bucket>`: a new Worker in front of that bucket as it is (it must hold a
//!   pile), and the first device's setup code, for `pile sync server move`; `undo <Worker>`
//!   takes the Worker back alone;
//! - `undo [<name>]`: takes one back (the last deploy's, from `target/pile-poc/last.json`);
//! - `cleanup`: takes back every `pile-poc-*` Worker and bucket the account has;
//! - `status`: what's there;
//! - `bundle <file>`: builds the Worker (release, default features) and writes it as the one
//!   file pile.app carries (`Bundle::pack`, `scripts/bundle.sh`); no Cloudflare, no credentials.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    native::main()
}

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::process::ExitCode;

    use pile_server_worker::deploy::guard::{Credentials, Guarded};
    use pile_server_worker::deploy::{self, Account, Record, bundle};

    const USAGE: &str = "usage: deploy -- deploy | bucket | onto <pile-poc-bucket> | undo [<name>] | cleanup | status | bundle <file>";

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        if let ["bundle", file] = args.as_slice() {
            return run_bundle(file);
        }
        if !matches!(args.as_slice(), ["deploy"] | ["bucket"] | ["onto", _] | ["undo"] | ["undo", _] | ["cleanup"] | ["status"]) {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
        let credentials = match Credentials::load() {
            Ok(credentials) => credentials,
            Err(missing) => {
                eprintln!("{missing}");
                return ExitCode::FAILURE;
            }
        };
        let account = Account::new(Guarded::new(credentials));
        let ok = match args.as_slice() {
            ["deploy"] => run_deploy(&account, None),
            ["bucket"] => run_bucket(&account),
            ["onto", bucket] => run_deploy(&account, Some(bucket)),
            ["undo", rest @ ..] => run_undo(&account, rest.first().copied()),
            ["cleanup"] => run_cleanup(&account),
            _ => run_status(&account),
        };
        println!(
            "Cloudflare API calls: {}; requests to the Worker: {}.",
            account.guarded.calls(),
            account.worker_requests()
        );
        if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }

    fn run_bundle(file: &str) -> ExitCode {
        match bundle::build(true, &[]).and_then(|built| {
            std::fs::write(file, built.pack()).map_err(|e| format!("{file}: {e}"))?;
            Ok(built)
        }) {
            Ok(built) => {
                let js: usize = built.modules.iter().filter(|m| m.name.ends_with(".js")).map(|m| m.bytes.len()).sum();
                println!("{file}: wasm {} bytes ({} gzipped), JS {js} bytes", built.wasm_size, built.wasm_gzip_size);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        }
    }

    /// The plain build only: the phase 0 build (its routes past the gate) is the suite's alone.
    /// `onto`: in front of that POC bucket, as it is.
    fn run_deploy(account: &Account, onto: Option<&str>) -> bool {
        let deployed = match onto {
            None => deploy::deploy(account, false, || bundle::build(true, &[])),
            Some(bucket) => deploy::deploy_onto(account, bucket, || bundle::build(true, &[])),
        };
        match deployed {
            Ok(deployed) => {
                let code = deployed.setup.code();
                match onto {
                    None => println!("The Worker {} is up at {}", deployed.name, deployed.url),
                    Some(bucket) => println!("The Worker {} is up at {}, in front of {bucket} as it is", deployed.name, deployed.url),
                }
                println!(
                    "wasm: {} bytes, {} gzipped; took {:.1} s",
                    deployed.wasm_size,
                    deployed.wasm_gzip_size,
                    deployed.took.as_secs_f64()
                );
                println!("The first device's setup code (for {} minutes):\n{code}", deploy::SETUP_LIFETIME / 60);
                if let Some((version, qr)) = pile_protocol::qr::terminal(&code) {
                    println!("{qr}(QR version {version})");
                }
                println!("Take it back with: cargo run -p pile-server-worker --bin deploy -- undo {}", deployed.name);
                true
            }
            Err(stopped) => {
                eprintln!("{stopped}");
                false
            }
        }
    }

    fn run_bucket(account: &Account) -> bool {
        match deploy::bucket(account) {
            Ok(name) => {
                println!("The bucket {name} is made, with nothing in front of it.");
                println!("Take it back with: cargo run -p pile-server-worker --bin deploy -- undo {name}");
                true
            }
            Err(stopped) => {
                eprintln!("{stopped}");
                false
            }
        }
    }

    fn run_undo(account: &Account, name: Option<&str>) -> bool {
        let name = match name.map(str::to_owned).or_else(|| Record::read(account).map(|r| r.name)) {
            Some(name) => name,
            None => {
                eprintln!("Nothing to undo: {} names no deploy. Name one: undo <pile-poc-…>", account.record.display());
                return false;
            }
        };
        match deploy::undo(account, &name) {
            Ok(undone) => {
                println!("{name}: {undone}");
                undone.left.is_empty()
            }
            Err(refused) => {
                eprintln!("{refused}");
                false
            }
        }
    }

    fn run_cleanup(account: &Account) -> bool {
        match deploy::cleanup(account) {
            Ok(undone) if undone.is_empty() => {
                println!("No pile-poc-* Worker or bucket on this account.");
                true
            }
            Ok(undone) => {
                for one in &undone {
                    println!("{}: {one}", one.name);
                }
                undone.iter().all(|u| u.left.is_empty())
            }
            Err(e) => {
                eprintln!("{e}");
                false
            }
        }
    }

    fn run_status(account: &Account) -> bool {
        match deploy::status(account) {
            Ok(status) => {
                match &status.subdomain {
                    Some(sub) => println!("workers.dev subdomain: {sub}.workers.dev"),
                    None => println!("workers.dev subdomain: none (pick one in the dashboard before deploying)"),
                }
                println!("pile-poc-* Workers: {}", list(&status.scripts));
                println!("pile-poc-* buckets: {}", list(&status.buckets));
                match &status.last {
                    Some(r) => println!("last deploy: {} at {}{}", r.name, r.url, if r.phase0 { " (phase0)" } else { "" }),
                    None => println!("last deploy: none recorded"),
                }
                true
            }
            Err(e) => {
                eprintln!("{e}");
                false
            }
        }
    }

    fn list(names: &[String]) -> String {
        if names.is_empty() { "none".into() } else { names.join(", ") }
    }
}
