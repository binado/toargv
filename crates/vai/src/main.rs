use std::process::{self, ExitStatus};

use clap::Parser;
use vai::cli::{Cli, Mode};
use vai::{load_cmd, render_command, render_shell, to_command};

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
    let cmd = load_cmd(&cli.config, cli.format)?;

    match cli.mode() {
        Mode::Check => {
            cmd.arguments(&cli.extra)?;
            Ok(None)
        }
        Mode::Print => {
            println!("{}", render_shell(&cmd.to_argv(&cli.extra)?)?);
            Ok(None)
        }
        Mode::DryRun { program } => {
            println!(
                "{}",
                render_command(&to_command(&cmd, program, &cli.extra)?)?
            );
            Ok(None)
        }
        Mode::Exec { program } => {
            let mut command = to_command(&cmd, program, &cli.extra)?;
            command
                .status()
                .map(Some)
                .map_err(|source| vai::Error::Execute {
                    program: command.get_program().to_string_lossy().into_owned(),
                    source,
                })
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
    use std::os::unix::process::ExitStatusExt;

    status.signal().map(|signal| 128 + signal)
}

#[cfg(not(unix))]
fn signal_exit_code(_status: ExitStatus) -> Option<i32> {
    None
}
