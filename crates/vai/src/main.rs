mod children;
mod cli;
mod exec;
mod pool;
mod style;

use std::process::{self, Command, ExitStatus};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use clap::Parser;
use cli::{Cli, FileArg, Mode};
use exec::Outcome;
use vai::{Cmd, SourceName, Template, expand, load_config, render_command, render_shell};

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

fn run(cli: Cli) -> Result<Outcome, vai::Error> {
    let sources = load_sources(&cli.files)?;
    let names: Vec<SourceName> = sources.iter().map(|(name, _)| name.clone()).collect();
    let template = Template::parse(&cli.template, &names)?;
    let commands = expand(&sources, &template, cli.strategy.map(Into::into))?;

    match cli.mode() {
        Mode::Check => Ok(Outcome::Success),
        Mode::Print => {
            print_lines(commands.iter().map(|cmd| render_shell(&cmd.argv())))?;
            Ok(Outcome::Success)
        }
        Mode::Json => {
            let argv: Vec<_> = commands.iter().map(Cmd::argv).collect();
            let json = serde_json::to_string(&argv).expect("argv strings serialize to JSON");
            println!("{json}");
            Ok(Outcome::Success)
        }
        Mode::DryRun => {
            print_lines(
                commands
                    .iter()
                    .map(|cmd| render_command(&Command::try_from(cmd)?)),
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

/// Checks the names and standard input, then loads every source in order.
fn load_sources(files: &[FileArg]) -> Result<Vec<(SourceName, serde_json::Value)>, vai::Error> {
    if files.iter().filter(|file| file.is_stdin()).count() > 1 {
        return Err(vai::Error::StdinTwice);
    }
    for (index, file) in files.iter().enumerate() {
        if files[..index]
            .iter()
            .any(|earlier| earlier.name == file.name)
        {
            return Err(vai::Error::DuplicateSource(file.name.to_string()));
        }
    }
    files
        .iter()
        .map(|file| Ok((file.name.clone(), load_config(&file.path)?)))
        .collect()
}

/// Renders every line before writing any, so a later failure leaves stdout empty.
fn print_lines(lines: impl Iterator<Item = Result<String, vai::Error>>) -> Result<(), vai::Error> {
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
