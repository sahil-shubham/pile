//! The Worker as it would be uploaded: built for wasm32 into the workspace's `target/`, through
//! wasm-bindgen and worker-build's shim, with every module the others import among its parts.

use pile_server_worker::deploy::bundle;

/// The relative modules `source` imports (`from "./x"`).
fn imports(source: &str) -> Vec<String> {
    source
        .split("from ")
        .skip(1)
        .filter_map(|rest| {
            let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            let path = &rest[1..1 + rest[1..].find(quote)?];
            path.strip_prefix("./").map(str::to_owned)
        })
        .collect()
}

#[test]
fn the_release_bundle_holds_every_module_it_imports_and_exports_the_doorbell() {
    let bundle = bundle::build(true, &[]).unwrap();
    let names: Vec<&str> = bundle.modules.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(&names[..3], ["shim.js", "index.js", "index_bg.wasm"], "the main module first");
    let text = |name: &str| String::from_utf8(bundle.modules.iter().find(|m| m.name == name).unwrap().bytes.clone()).unwrap();

    let shim = text("shim.js");
    assert!(shim.contains("Entrypoint.prototype.fetch = function fetch (arg)"), "{shim}");
    assert!(shim.contains("export const Doorbell = new Proxy(exports.Doorbell, classProxyHooks);"), "{shim}");
    assert!(!shim.contains("$HANDLERS"));
    let index = text("index.js");
    assert!(!index.contains("import source "), "the runtime's plain wasm import");
    for module in imports(&shim).into_iter().chain(imports(&index)) {
        assert!(names.contains(&module.as_str()), "{module} is imported but not uploaded: {names:?}");
    }
    // The reset after a panic, which the shim calls.
    assert!(index.contains("__wbg_reset_state"));
    assert_eq!(bundle.wasm_size, bundle.modules[2].bytes.len());
    assert!(bundle.wasm_gzip_size < bundle.wasm_size);
    eprintln!("wasm: {} bytes, {} gzipped", bundle.wasm_size, bundle.wasm_gzip_size);
}
