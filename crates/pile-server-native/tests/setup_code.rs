//! Where `pile-server` puts its setup code when nobody is watching a terminal: never in its
//! output, which a service manager logs, but in a file only its user can read.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Stdio};

const SERVER: &str = env!("CARGO_BIN_EXE_pile-server");

#[test]
fn without_a_terminal_the_setup_code_goes_to_a_private_file_not_the_output() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(SERVER)
        .args(["--folder", dir.path().to_str().unwrap(), "--listen", "127.0.0.1:0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = Vec::new();
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        let done = line.starts_with("On the first device");
        said.push(line);
        if done {
            break;
        }
    }
    child.kill().unwrap();
    let stderr = std::io::read_to_string(child.stderr.take().unwrap()).unwrap();
    child.wait().unwrap();
    let said = said.join("\n");
    assert!(!said.contains("pile:j1.") && !stderr.contains("pile:j1."), "{said}\n{stderr}");
    let file = dir.path().join(".pile-setup-code");
    assert!(said.contains(&file.display().to_string()), "{said}");
    let code = std::fs::read_to_string(&file).unwrap();
    assert!(pile_protocol::invite::Invite::parse(&code).unwrap().setup());
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn an_s3_bucket_without_a_terminal_needs_a_file_for_the_code_before_anything_starts() {
    let out = Command::new(SERVER).args(["--s3", "--listen", "127.0.0.1:0"]).stdin(Stdio::null()).output().unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("--setup-file"), "{stderr}");
}
