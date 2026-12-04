mod children;
mod cli;
mod exec;
mod failure;
mod job;
mod pool;
mod render;
mod style;

use std::process::{self, ExitStatus};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use clap::Parser;
use cli::{Cli, Mode};
use exec::Outcome;
use failure::Error;
use render::{render_command, render_shell};
use vai::{Expansion, Template, expand, load_config};

/// The shell convention for termination by SIGINT.
const INTERRUPTED: i32 = 130;

fn main() {
    let cli = Cli::parse();

    match run(cli) {
        Ok(Outcome::Success) => {}
        Ok(Outcome::Failed(status)) => process::exit(exit_code(status)),
        Ok(Outcome::Interrupted) => process::exit(INTERRUPTED),
        Err(error) => {
            style::error(error);
            process::exit(1);
        }
    }
}

fn run(cli: Cli) -> Result<Outcome, Error> {
    let value = cli.config.as_deref().map(load_config).transpose()?;
    let template = Template::parse(&cli.template).map_err(vai::Error::from)?;
    let commands = expand(value.as_ref(), &template, cli.strategy.map(Into::into))?;

    match cli.mode() {
        Mode::Check => Ok(Outcome::Success),
        Mode::Print => {
            print_lines(
                commands
                    .iter()
                    .map(|expansion| Ok(render_shell(expansion.words())?)),
            )?;
            Ok(Outcome::Success)
        }
        Mode::Json => {
            let argv: Vec<_> = commands.iter().map(Expansion::words).collect();
            let json = serde_json::to_string(&argv).expect("argv strings serialize to JSON");
            println!("{json}");
            Ok(Outcome::Success)
        }
        Mode::DryRun => {
            print_lines(
                commands
                    .iter()
                    .map(|expansion| Ok(render_command(&job::command(expansion)?)?)),
            )?;
            Ok(Outcome::Success)
        }
        Mode::Exec(options) => match options.jobs {
            Some(jobs) => exec::run_parallel(
                &commands,
                jobs,
                options.keep_going,
                options.progress,
                options.log_dir.as_deref(),
            ),
            None => exec::run_sequential(&commands, &options),
        },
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
