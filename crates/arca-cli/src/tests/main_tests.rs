use super::{Cli, Command};
use clap::Parser;

#[test]
fn pull_defaults_to_https_with_progress() {
    let cli = Cli::try_parse_from(["arca", "pull", "alpine"]).unwrap();
    assert!(matches!(cli.command, Command::Pull {
        image, authfile: None, plain_http: false, quiet: false,
    } if image == "alpine"));
}

#[test]
fn pull_requires_an_image() {
    let error = Cli::try_parse_from(["arca", "pull", "--quiet"]).unwrap_err();
    assert_eq!(
        error.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
}
