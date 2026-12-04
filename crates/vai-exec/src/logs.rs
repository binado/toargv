use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use super::Error;

/// Creates `<logs>/<UTC timestamp>/`, adding `-2`, `-3`, ... when a run in the
/// same second already used the name.
pub(super) fn create_run_dir(logs: &Path) -> Result<PathBuf, Error> {
    let log_error = |path: &Path| {
        let path = path.to_owned();
        move |source| Error::Log { path, source }
    };
    fs::create_dir_all(logs).map_err(log_error(logs))?;

    let stamp = Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string();
    for attempt in 1.. {
        let name = if attempt == 1 {
            stamp.clone()
        } else {
            format!("{stamp}-{attempt}")
        };
        let dir = logs.join(name);
        match fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(log_error(&dir)(error)),
        }
    }
    unreachable!("an unbounded range always yields another attempt")
}

/// Creates a log file with the command line as its first line.
pub(super) fn create_log(path: &Path, line: &str) -> Result<File, Error> {
    let log_error = |source| Error::Log {
        path: path.to_owned(),
        source,
    };
    let mut file = File::create(path).map_err(log_error)?;
    writeln!(file, "$ {line}").map_err(log_error)?;
    Ok(file)
}
