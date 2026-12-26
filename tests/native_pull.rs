//! Run the real CLI against an isolated registry with no external tools in PATH.

use arca_test_support::registry::{BASIC_CREDENTIALS, Blob, Image, LAYER, OCI, TestRegistry};
use nix::pty::{Winsize, openpty};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

fn arca(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_arca"));
    command
        .current_dir(root)
        .env_clear()
        .env("PATH", "")
        .env("TERM", "xterm")
        .env("HOME", root)
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_STATE_HOME", root.join("state"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn pull(root: &Path, reference: &str) -> Command {
    let mut command = arca(root);
    command.args(["pull", "--plain-http", reference]);
    command
}

fn run(mut command: Command) -> Output {
    let mut child = command.spawn().unwrap();
    // Close the parent's copy of the terminal slave before the reader waits for EOF.
    drop(command);
    let deadline = Instant::now() + Duration::from_secs(30);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("arca timed out");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}

fn terminal_pull(mut command: Command, color: bool) -> (Output, String) {
    let size = Winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let pty = openpty(Some(&size), None).unwrap();
    command.stderr(pty.slave);
    if !color {
        command.env("NO_COLOR", "1");
    }
    let reader = thread::spawn(move || {
        let mut master = File::from(pty.master);
        let mut bytes = Vec::new();
        if let Err(error) = master.read_to_end(&mut bytes) {
            // On Linux, closing the last PTY slave reports EIO on the master.
            assert_eq!(error.raw_os_error(), Some(nix::libc::EIO));
        }
        String::from_utf8(bytes).unwrap()
    });
    let output = run(command);
    (output, reader.join().unwrap())
}

fn check_terminal(text: &str, image: &Image, color: bool) {
    let sgr = Regex::new(r"\x1b\[[0-9;]*m").unwrap();
    assert_eq!(sgr.is_match(text), color, "{text:?}");
    let text = sgr.replace_all(text, "");
    assert!(text.contains("\x1b["), "missing redraws: {text:?}");
    assert!(text.contains("  Resolving  image manifest"));
    assert!(text.contains(&format!(
        "   Resolved  manifest {:.19}",
        image.manifest.digest
    )));
    assert!(text.contains("  Importing  image into the local store"));
    let bar = Regex::new(r"^\[[=>-]+\] +\d+% +[\d.]+ (?:[KMGT]i)?B/s").unwrap();
    for (kind, blob) in [("config", &image.config), ("layer", &image.layer)] {
        let short = &blob.digest[7..19];
        let size = format!("{} B", blob.body.len());
        let label = format!("{kind:<6}  {short}  {size:>11}");
        let prefix = format!("Downloading  {label}  ");
        let (_, rest) = text
            .split_once(&prefix)
            .unwrap_or_else(|| panic!("missing {prefix} in {text:?}"));
        assert!(
            prefix.len()
                + bar
                    .find(rest)
                    .expect("progress bar, percentage and speed")
                    .len()
                <= 80
        );
        assert_eq!(text.matches(&format!("   Verified  {label}")).count(), 1);
    }
}

fn check_store(store: &Path, image: &Image, reference: &str) -> Vec<u8> {
    let index = fs::read(store.join("index.json")).unwrap();
    let data: Value = serde_json::from_slice(&index).unwrap();
    assert_eq!(
        data["manifests"],
        json!([{
            "mediaType": OCI[0], "digest": image.manifest.digest, "size": image.manifest.body.len(),
            "annotations": {"org.opencontainers.image.ref.name": reference}
        }])
    );
    for Blob { digest, body, .. } in [&image.manifest, &image.config, &image.layer] {
        let file = store
            .join("blobs/sha256")
            .join(digest.strip_prefix("sha256:").unwrap());
        assert_eq!(&fs::read(file).unwrap(), body);
    }
    assert!(store.join("ingest").read_dir().unwrap().next().is_none());
    index
}

#[test]
fn pull_and_run_discover_credentials_and_explain_access_denials() {
    let image = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(image.routes("test"), true);
    let reference = registry.reference("test");
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let acquire = |action: &str| {
        let mut command = arca(root);
        command.args([action, "--plain-http", &reference]);
        run(command)
    };
    let write_auth = |file: &str, credentials: &str| {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let auth = json!({"auths": {(registry.address.to_string()): {"auth": credentials}}});
        fs::write(path, auth.to_string()).unwrap();
    };

    let anonymous = acquire("run");
    assert!(!anonymous.status.success());
    let log = String::from_utf8(anonymous.stderr).unwrap();
    assert!(log.contains(&reference), "{log}");
    assert!(log.contains("anonymous access denied"), "{log}");
    assert!(log.contains("may not exist"), "{log}");
    assert!(!log.contains("authentication failed"));

    // A rejected higher-priority credential must not trigger a retry with another identity.
    write_auth(".docker/config.json", BASIC_CREDENTIALS);
    write_auth("runtime/containers/auth.json", "cHVsbDp3cm9uZw==");
    let rejected = acquire("pull");
    assert!(!rejected.status.success());
    let log = String::from_utf8(rejected.stderr).unwrap();
    assert!(
        log.contains("access denied with configured credentials"),
        "{log}"
    );
    assert!(!log.contains("cHVsbDp3cm9uZw=="));
    assert!(!log.contains("wrong"));
    assert!(!root.join("data/arca/images/index.json").exists());

    fs::remove_file(root.join("runtime/containers/auth.json")).unwrap();
    let docker = acquire("run");
    assert!(docker.status.success(), "{docker:?}");
    fs::remove_file(root.join(".docker/config.json")).unwrap();
    write_auth("runtime/containers/auth.json", BASIC_CREDENTIALS);
    let podman = acquire("pull");
    assert!(podman.status.success(), "{podman:?}");
    check_store(&root.join("data/arca/images"), &image, &reference);
}

#[test]
fn run_acquires_with_registry_options_and_respects_pull_policy() {
    let image = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(image.routes("test"), true);
    let reference = registry.reference("test");
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let auth = json!({"auths": {(registry.address.to_string()): {"auth": BASIC_CREDENTIALS}}});
    fs::write(root.join("auth.json"), auth.to_string()).unwrap();
    let acquire = |args: &[&str]| {
        let mut command = arca(root);
        command
            .args(["run", "--plain-http", "--authfile", "auth.json"])
            .args(args)
            .arg(&reference);
        run(command)
    };

    let invalid = acquire(&["--pull=invalid"]);
    assert_eq!(invalid.status.code(), Some(2));
    let missing = acquire(&["--pull=never"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("pulling is disabled"));
    assert!(registry.requests.try_recv().is_err());

    let first = acquire(&[]);
    assert!(first.status.success(), "{first:?}");
    assert_eq!(first.stdout, b"");
    let log = String::from_utf8(first.stderr).unwrap();
    assert!(log.contains("Resolving image manifest"));
    assert!(log.contains("No container started"));
    assert!(log.contains(&image.manifest.digest));
    check_store(&root.join("data/arca/images"), &image, &reference);
    assert!(registry.requests.try_iter().count() > 0);

    for args in [&[][..], &["--pull=missing"], &["--pull=never"]] {
        let cached = acquire(args);
        assert!(cached.status.success(), "{cached:?}");
        assert_eq!(cached.stdout, b"");
        assert!(!String::from_utf8_lossy(&cached.stderr).contains("Resolving image manifest"));
        assert!(registry.requests.try_recv().is_err());
    }

    let forced = acquire(&["--pull", "always", "-q"]);
    assert!(forced.status.success(), "{forced:?}");
    assert_eq!(forced.stdout, b"");
    assert!(!String::from_utf8_lossy(&forced.stderr).contains("Resolving image manifest"));
    assert!(registry.requests.try_recv().is_ok());
}

#[test]
fn native_pull_with_an_empty_path() {
    let image = Image::new(OCI, LAYER.len());
    let registry = TestRegistry::start(image.routes("test"), false);
    let reference = registry.reference("test");
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    fs::create_dir(root.join(".docker")).unwrap();
    fs::write(
        root.join(".docker/config.json"),
        r#"{"credsStore":"desktop"}"#,
    )
    .unwrap();
    let expected = format!("pulled {reference}\ndigest: {}\n", image.manifest.digest);
    let output = run(pull(root, &reference));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected.as_bytes());
    let log = String::from_utf8(output.stderr).unwrap();
    assert!(!log.contains('\x1b'));
    assert!(log.contains("Resolving image manifest"));
    assert!(log.contains(&format!("Resolved manifest {}", image.manifest.digest)));
    for (kind, blob) in [("config", &image.config), ("layer", &image.layer)] {
        for stage in ["Downloading", "Verified"] {
            assert!(
                log.contains(&format!("{stage} {kind} {:.19}", blob.digest)),
                "{log}"
            );
        }
    }
    assert!(log.contains("Importing image into the local store"));
    for color in [true, false] {
        let (output, terminal) = terminal_pull(pull(root, &reference), color);
        assert!(output.status.success(), "{terminal:?}");
        assert_eq!(output.stdout, expected.as_bytes());
        check_terminal(&terminal, &image, color);
    }
    let mut quiet = pull(root, &reference);
    quiet.arg("--quiet");
    let output = run(quiet);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected.as_bytes());
    assert_eq!(output.stderr, b"");
    let store = root.join("data/arca/images");
    let index = check_store(&store, &image, &reference);
    let failed = run(pull(root, &registry.reference("missing")));
    assert!(!failed.status.success());
    assert_eq!(failed.stdout, b"");
    let log = String::from_utf8_lossy(&failed.stderr);
    assert!(log.contains("arca: failed to fetch manifest:"));
    assert!(log.contains(&registry.reference("missing")), "{log}");
    assert!(log.contains("not found"), "{log}");
    assert!(!log.contains("access denied"));
    assert_eq!(check_store(&store, &image, &reference), index);
}
