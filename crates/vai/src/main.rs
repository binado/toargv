use std::process::{self, Command, ExitStatus};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

use clap::Parser;
use vai::cli::{Cli, Mode};
use vai::{Template, expand, load_config, render_command, render_shell};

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

fn run(cli: Cli) -> Result<Option<ExitStatus>, vai::Error> {
    let value = load_config(&cli.config, cli.format)?;
    let template = Template::parse(&cli.template)?;
    let commands = expand(&value, &template, cli.strategy.map(Into::into))?;

    match cli.mode() {
        Mode::Check => Ok(None),
        Mode::Print => {
            let lines = commands
                .iter()
                .map(|cmd| render_shell(&cmd.argv()))
                .collect::<Result<Vec<_>, _>>()?;
            for line in lines {
                println!("{line}");
            }
            Ok(None)
        }
        Mode::DryRun => {
            let lines = commands
                .iter()
                .map(|cmd| render_command(&Command::try_from(cmd)?))
                .collect::<Result<Vec<_>, _>>()?;
            for line in lines {
                println!("{line}");
            }
            Ok(None)
        }
        Mode::Exec => {
            for cmd in commands {
                let mut command = Command::try_from(cmd)?;
                let status = command.status().map_err(|source| vai::Error::Execute {
                    program: command.get_program().to_string_lossy().into_owned(),
                    source,
                })?;
                if !status.success() {
                    return Ok(Some(status));
                }
            }
            Ok(None)
        }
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
