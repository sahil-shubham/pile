//! The Worker's modules, built here without wrangler, Node or esbuild: the crate compiled to
//! wasm32 in the workspace's `target/`, `wasm-bindgen` run in-process (the library its CLI is),
//! and worker-build's shim around it.
//!
//! It does what worker-build 0.8.7 does for a module Worker (its `src/main.rs`, Apache-2.0;
//! <https://github.com/cloudflare/workers-rs>): wasm-bindgen with `--target module --out-name
//! index --no-typescript --experimental-reset-state-function --force-enable-abort-handler`, so
//! a panic resets the wasm instance rather than ending the isolate; `import source` made a
//! plain `import`, which the Workers runtime gives a `WebAssembly.Module` for
//! (`fix_wasm_import`); the shim's `$HANDLERS` from the exported functions
//! (`generate_handlers`), and each exported class (the Durable Object) re-exported through
//! `classProxyHooks` (`add_export_wrappers`). Where worker-build then bundles it all with
//! esbuild, this uploads the modules as they are, each its own part: `shim.js` (the main
//! module), `index.js`, `index_bg.wasm` and wasm-bindgen's `snippets/`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

/// worker-build's shim, with its licence note (`js/shim.js`).
const SHIM: &str = include_str!("../../js/shim.js");

/// One module of the Worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// Its path, as the others import it (`index.js`, `snippets/…/inline0.js`).
    pub name: String,
    pub content_type: &'static str,
    pub bytes: Vec<u8>,
}

/// The Worker, ready to upload; its main module first.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub modules: Vec<Module>,
    pub wasm_size: usize,
    pub wasm_gzip_size: usize,
}

impl Bundle {
    /// The bundle as one file, the one pile.app carries (`scripts/bundle.sh`; read back by
    /// `pile_sync::server_bundle`): each module, main module first, as a header line
    /// `<name>\t<content type>\t<length>\n` and then its bytes. Its SHA-256 is the bundle's hash,
    /// which the Worker is told it runs (`PILE_BUNDLE`) and Settings compares.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.modules.iter().map(|m| m.name.len() + 64 + m.bytes.len()).sum());
        for module in &self.modules {
            out.extend_from_slice(format!("{}\t{}\t{}\n", module.name, module.content_type, module.bytes.len()).as_bytes());
            out.extend_from_slice(&module.bytes);
        }
        out
    }
}

/// The workspace this crate is in.
pub fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).expect("crates/<crate> in a workspace").to_owned()
}

/// The workspace's `target/`: the only place this builds into.
pub fn target() -> PathBuf {
    workspace().join("target")
}

const JS: &str = "application/javascript+module";

/// Builds the Worker: `release` or debug, with `features` (`phase0`).
pub fn build(release: bool, features: &[&str]) -> Result<Bundle, String> {
    let target = target();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .current_dir(workspace())
        .args(["build", "-p", "pile-server-worker", "--lib", "--target", "wasm32-unknown-unknown"])
        // The workspace's own target/, said outright so that a CARGO_TARGET_DIR around the
        // tool doesn't send the build anywhere else.
        .arg("--target-dir")
        .arg(&target);
    if release {
        command.arg("--release");
    }
    if !features.is_empty() {
        command.args(["--features", &features.join(",")]);
    }
    let status = command.status().map_err(|e| format!("couldn't run cargo: {e}"))?;
    if !status.success() {
        return Err(format!("the Worker didn't build (cargo: {status})"));
    }
    let profile = if release { "release" } else { "debug" };
    let wasm = target.join("wasm32-unknown-unknown").join(profile).join("pile_server_worker.wasm");
    let mut name = profile.to_owned();
    for feature in features {
        name.push('-');
        name.push_str(feature);
    }
    let out = target.join("pile-poc").join("bundle").join(name);
    if out.exists() {
        std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path(&wasm)
        .out_name("index")
        .typescript(false)
        .module(true)
        .map_err(|e| format!("wasm-bindgen: {e}"))?
        .reset_state_function(true)
        .force_enable_abort_handler(true)
        .generate(&out)
        .map_err(|e| format!("wasm-bindgen: {e:#}"))?;
    assemble(&out)
}

/// The modules of wasm-bindgen's output in `out`, with the shim made for it. `out` is left
/// holding exactly what's uploaded, to look at.
fn assemble(out: &Path) -> Result<Bundle, String> {
    let read = |name: &str| std::fs::read(out.join(name)).map_err(|e| format!("{}: {e}", out.join(name).display()));
    let write = |name: &str, text: &str| std::fs::write(out.join(name), text).map_err(|e| format!("{}: {e}", out.join(name).display()));
    let index = String::from_utf8(read("index.js")?).map_err(|_| "index.js isn't UTF-8".to_owned())?;
    let index = index.replace("import source ", "import ");
    let shim = shim(&index);
    write("index.js", &index)?;
    write("shim.js", &shim)?;
    let wasm = read("index_bg.wasm")?;
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&wasm).and_then(|()| gzip.flush()).map_err(|e| e.to_string())?;
    let wasm_gzip_size = gzip.finish().map_err(|e| e.to_string())?.len();
    let wasm_size = wasm.len();
    let mut modules = vec![
        Module { name: "shim.js".into(), content_type: JS, bytes: shim.into_bytes() },
        Module { name: "index.js".into(), content_type: JS, bytes: index.into_bytes() },
        Module { name: "index_bg.wasm".into(), content_type: "application/wasm", bytes: wasm },
    ];
    let snippets = out.join("snippets");
    if snippets.is_dir() {
        let mut files = Vec::new();
        walk(&snippets, &mut files).map_err(|e| format!("{}: {e}", snippets.display()))?;
        files.sort();
        for file in files {
            let relative = file.strip_prefix(out).expect("under out").components();
            let name: Vec<String> = relative.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            let bytes = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            modules.push(Module { name: name.join("/"), content_type: JS, bytes });
        }
    }
    Ok(Bundle { modules, wasm_size, wasm_gzip_size })
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            walk(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// The exported functions worker-build leaves to the shim's own wiring.
const SYSTEM_FNS: &[&str] = &["__wbg_reset_state", "__worker_init_state"];

/// Each `export` declaration in the module text, from the keyword on, whether the module is one
/// declaration a line or minified (worker-build's `export_decls`).
fn export_decls(content: &str) -> impl Iterator<Item = &str> {
    content.match_indices("export ").filter_map(move |(i, _)| {
        let boundary =
            i == 0 || content[..i].chars().next_back().is_some_and(|c| c.is_whitespace() || c == ';' || c == '}');
        boundary.then(|| &content[i..])
    })
}

/// The shim for wasm-bindgen's `index.js`: worker-build's `generate_handlers` for `$HANDLERS`,
/// then `add_export_wrappers` for the classes.
fn shim(index: &str) -> String {
    let mut functions = Vec::new();
    let mut classes = Vec::new();
    for line in export_decls(index) {
        if let Some(rest) = line.strip_prefix("export function").or_else(|| line.strip_prefix("export async function")) {
            if let Some(bracket) = rest.find('(') {
                functions.push(rest[..bracket].trim());
            }
        } else if let Some(rest) = line.strip_prefix("export {") {
            if let Some(after) = rest.find(" as ").map(|at| &rest[at + 4..])
                && let Some(brace) = after.find('}')
            {
                functions.push(after[..brace].trim());
            }
        } else if let Some(rest) = line.strip_prefix("export class ")
            && let Some(brace) = rest.find('{')
        {
            classes.push(rest[..brace].trim());
        }
    }
    let mut handlers = String::new();
    for name in functions.into_iter().filter(|f| !SYSTEM_FNS.contains(f)) {
        if matches!(name, "fetch" | "queue" | "scheduled" | "email" | "connect") {
            handlers.push_str(&format!(
                "Entrypoint.prototype.{name} = function {name} (arg) {{\n  return exports.{name}.call(this, arg, this.env, this.ctx);\n}}\n"
            ));
        } else {
            handlers.push_str(&format!("Entrypoint.prototype.{name} = exports.{name};\n"));
        }
    }
    let mut shim = SHIM.replace("$HANDLERS", &handlers);
    for class in classes {
        shim.push_str(&format!("export const {class} = new Proxy(exports.{class}, classProxyHooks);\n"));
    }
    shim
}
