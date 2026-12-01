use std::ffi::OsString;
use std::process::{self, Command, ExitStatus};

use clap::Parser;
use vai::cli::{Cli, Mode};
use vai::{Cmd, Invocation, load_cmd_config, render_command, render_shell};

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
    let config = load_cmd_config(&cli.config, cli.format)?;
    let cmd = |program: Option<&OsString>| {
        Cmd::try_from(Invocation {
            config: &config,
            program: program.map(OsString::as_os_str),
            extra: &cli.extra,
        })
    };

    match cli.mode() {
        Mode::Check => {
            cmd(None)?;
            Ok(None)
        }
        Mode::Print => {
            println!("{}", render_shell(&cmd(None)?.argv())?);
            Ok(None)
        }
        Mode::DryRun { program } => {
            println!("{}", render_command(&Command::try_from(cmd(program)?)?)?);
            Ok(None)
        }
        Mode::Exec { program } => {
            let mut command = Command::try_from(cmd(program)?)?;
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
