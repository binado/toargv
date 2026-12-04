mod cli;
mod error;
mod execute;
mod input;
mod style;
mod ui;

use std::io::{self, Read};
use std::process::{self, ExitStatus};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use clap::Parser;

use cli::{Cli, Command, Input, RunArgs};
use error::Error;
use execute::{Exit, INTERRUPTED, execute};

fn main() {
    let cli = Cli::parse();

    match run(&cli) {
        Ok(Exit::Success) => {}
        Ok(Exit::Failed(status)) => process::exit(exit_code(status)),
        Ok(Exit::Interrupted) => process::exit(INTERRUPTED),
        Err(error) => {
            style::error(error);
            process::exit(1);
        }
    }
}

fn run(cli: &Cli) -> Result<Exit, Error> {
    match &cli.command {
        Command::Run(args) => run_batch(args),
        planned => Err(Error::NotImplemented(planned.name())),
    }
}

fn run_batch(args: &RunArgs) -> Result<Exit, Error> {
    let commands = input::parse(&read(args.input())?)?;
    execute(commands, args.mode())
}

/// Reads the whole command list, so every line is checked before anything runs.
fn read(input: Input<'_>) -> Result<Vec<u8>, Error> {
    match input {
        Input::Stdin => {
            let mut bytes = Vec::new();
            io::stdin()
                .lock()
                .read_to_end(&mut bytes)
                .map_err(Error::ReadStdin)?;
            Ok(bytes)
        }
        Input::File(path) => std::fs::read(path).map_err(|source| Error::ReadFile {
            path: path.to_owned(),
            source,
        }),
    }
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }

    signal_exit_code(status).unwrap_or(1)
}

#[cfg(unix)]
fn signal_exit_code(status: ExitStatus) -> Option<i32> {
    status.signal().map(|signal| 128 + signal)
}

#[cfg(not(unix))]
fn signal_exit_code(_status: ExitStatus) -> Option<i32> {
    None
}
