//! `labelkit`: the composition root. Parses arguments, runs one command, prints one result.

mod cli;
mod commands;
mod output;

use std::process::ExitCode;

use clap::Parser as _;
use clap::error::ErrorKind as ClapKind;
use labelkit_ops::labelkit::{Error, ErrorCode};

fn main() -> ExitCode {
    let json = std::env::args().skip(1).any(|arg| arg == "--json");
    let cli = match cli::Cli::try_parse() {
        Ok(cli) => cli,
        Err(error)
            if matches!(
                error.kind(),
                ClapKind::DisplayHelp | ClapKind::DisplayVersion
            ) =>
        {
            let _ = error.print();
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            let message = error.kind().as_str().map_or_else(
                || error.to_string().trim().to_owned(),
                |kind| format!("{kind}: {}", first_line(&error.to_string())),
            );
            return output::failure(&Error::new(ErrorCode::Usage, message), json);
        }
    };
    let Some(command) = cli.command else {
        let _ = <cli::Cli as clap::CommandFactory>::command().print_help();
        return ExitCode::SUCCESS;
    };
    match commands::run(command, cli.serial.as_deref()) {
        Ok(data) => output::success(&data, cli.json),
        Err(error) => output::failure(&error, cli.json),
    }
}

fn first_line(text: &str) -> &str {
    text.lines()
        .next()
        .unwrap_or_default()
        .trim_start_matches("error: ")
}
