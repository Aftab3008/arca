use crate::{Cli, Command};
use clap::Parser;
use std::path::Path;

#[test]
fn pull_defaults_to_https_with_progress() {
    let cli = Cli::try_parse_from(["arca", "pull", "alpine"]).unwrap();
    let Command::Pull(args) = cli.command else {
        panic!("expected pull")
    };
    assert_eq!(args.image, "alpine");
    assert!(args.registry.authfile.is_none());
    assert!(!args.registry.plain_http);
    assert!(!args.registry.quiet);
}

#[test]
fn pull_accepts_registry_overrides_and_quiet_shorthand() {
    let cli = Cli::try_parse_from([
        "arca",
        "pull",
        "--authfile",
        "auth.json",
        "--plain-http",
        "-q",
        "localhost:5000/app",
    ])
    .unwrap();
    let Command::Pull(args) = cli.command else {
        panic!("expected pull")
    };
    assert_eq!(args.image, "localhost:5000/app");
    assert_eq!(
        args.registry.authfile.as_deref(),
        Some(Path::new("auth.json"))
    );
    assert!(args.registry.plain_http);
    assert!(args.registry.quiet);
}
