mod cli;
mod error;
mod execute;
mod job;
mod style;
mod ui;

use std::process::{self, ExitStatus};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use clap::Parser;
use cli::{Cli, Mode};
use error::Error;
use execute::{Exit, INTERRUPTED, execute};
use vai_exec::{render_command, render_shell};
use vai_template::{Expander, Expansion, Template, load_config};

fn main() {
    let cli = Cli::parse();

    match run(cli) {
        Ok(Exit::Success) => {}
        Ok(Exit::Failed(status)) => process::exit(exit_code(status)),
        Ok(Exit::Interrupted) => process::exit(INTERRUPTED),
        Err(error) => {
            style::error(error);
            process::exit(1);
        }
    }
}

fn run(cli: Cli) -> Result<Exit, Error> {
    let value = cli.config.as_deref().map(load_config).transpose()?;
    let template = Template::parse(&cli.template).map_err(vai_template::Error::from)?;
    let expansions = Expander::new(&template)
        .source(value.as_ref())
        .strategy(cli.strategy.map(Into::into))
        .expand()?;

    match cli.mode() {
        Mode::Check => Ok(Exit::Success),
        Mode::Print => {
            print_lines(
                expansions
                    .iter()
                    .map(|expansion| Ok(render_shell(expansion.words())?)),
            )?;
            Ok(Exit::Success)
        }
        Mode::Json => {
            let argv: Vec<_> = expansions.iter().map(Expansion::words).collect();
            let json = serde_json::to_string(&argv).expect("argv strings serialize to JSON");
            println!("{json}");
            Ok(Exit::Success)
        }
        Mode::DryRun => {
            print_lines(
                expansions
                    .iter()
                    .map(|expansion| Ok(render_command(&job::command(expansion)?)?)),
            )?;
            Ok(Exit::Success)
        }
        Mode::Exec(exec) => execute(&expansions, exec),
    }
}

/// Renders every line before writing any, so a later failure leaves stdout empty.
fn print_lines(lines: impl Iterator<Item = Result<String, Error>>) -> Result<(), Error> {
    let lines = lines.collect::<Result<Vec<_>, _>>()?;
    for line in lines {
        println!("{line}");
    }
    Ok(())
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
