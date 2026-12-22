use super::{Cli, Command};
use clap::Parser;

#[test]
fn info_and_run_select_their_own_handlers() {
    let info = Cli::try_parse_from(["arca", "info"]).unwrap();
    assert!(matches!(info.command, Command::Info));
    let run = Cli::try_parse_from(["arca", "run", "alpine"]).unwrap();
    assert!(matches!(run.command, Command::Run(_)));
}

#[test]
fn pull_requires_an_image() {
    let error = Cli::try_parse_from(["arca", "pull", "--quiet"]).unwrap_err();
    assert_eq!(
        error.kind(),
        clap::error::ErrorKind::MissingRequiredArgument
    );
}
