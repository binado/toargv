use std::ffi::OsString;
use std::process::{self, ExitStatus};

use clap::Parser;
use toargv::cli::{Cli, Mode};
use toargv::{command_prefix, execute, full_argv, load_spec, render_shell};

fn main() {
    let cli = Cli::parse();

    match run(cli) {
        Ok(Some(status)) => process::exit(exit_code(status)),
        Ok(None) => {}
        Err(error) => {
            eprintln!("error: {error}");
            process::exit(1);
        }
    }
}

fn run(cli: Cli) -> Result<Option<ExitStatus>, toargv::Error> {
    let spec = load_spec(&cli.config, cli.format)?;
    let arguments = spec.arguments(&cli.extra)?;

    match cli.mode() {
        Mode::Check => Ok(None),
        Mode::Print => print(&command_prefix(&spec, None)?, &arguments),
        Mode::DryRun { program } => {
            let prefix = command_prefix(&spec, program)?;
            if prefix.is_empty() {
                return Err(toargv::Error::MissingCommand);
            }
            print(&prefix, &arguments)
        }
        Mode::Exec { program } => execute(&command_prefix(&spec, program)?, &arguments).map(Some),
    }
}

fn print(prefix: &[OsString], arguments: &[String]) -> Result<Option<ExitStatus>, toargv::Error> {
    println!("{}", render_shell(&full_argv(prefix, arguments))?);
    Ok(None)
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }

    signal_exit_code(status).unwrap_or(1)
}

#[cfg(unix)]
fn signal_exit_code(status: ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;

    status.signal().map(|signal| 128 + signal)
}

#[cfg(not(unix))]
fn signal_exit_code(_status: ExitStatus) -> Option<i32> {
    None
}
