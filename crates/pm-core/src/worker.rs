//! The administrator helper for one install session.
//!
//! The app starts its own binary as root once (`--root-worker <dir>`, one
//! password prompt) and then sends install steps to it through a named pipe
//! in a private folder, one product at a time, as each download finishes.
//! The helper only runs steps that pass the same safety checks as the batch
//! script (`batch::render_op`), reports to a log in the same `@@STEP` format,
//! and exits when the app closes the pipe (end of batch, or the app quits).

use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::batch::{self, Op};

pub const FIFO_NAME: &str = "steps.fifo";
pub const LOG_NAME: &str = "steps.log";

pub fn fifo_path(dir: &Path) -> PathBuf {
    dir.join(FIFO_NAME)
}
pub fn log_path(dir: &Path) -> PathBuf {
    dir.join(LOG_NAME)
}

/// One line on the pipe: `<step number>\t<op as JSON>`.
pub fn encode(index: usize, op: &Op) -> String {
    format!("{index}\t{}\n", serde_json::to_string(op).expect("ops serialize"))
}

fn decode(line: &str) -> Option<(usize, Op)> {
    let (i, json) = line.split_once('\t')?;
    Some((i.trim().parse().ok()?, serde_json::from_str(json).ok()?))
}

/// Run as root: read steps until the pipe closes.
pub fn run(dir: &Path) -> std::io::Result<()> {
    let log_file = log_path(dir);
    let mut log = OpenOptions::new().create(true).append(true).open(&log_file)?;
    writeln!(log, "@@READY")?;
    let reader = BufReader::new(OpenOptions::new().read(true).open(fifo_path(dir))?);
    let mut failed = false;
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Some((i, op)) = decode(&line) else {
            writeln!(log, "@@BAD {}", line.chars().take(80).collect::<String>())?;
            continue;
        };
        writeln!(log, "@@STEP {i} BEGIN")?;
        log.flush()?;
        let rc = match batch::render_op(&op) {
            Err(e) => {
                writeln!(log, "{e}")?;
                1
            }
            Ok(cmd) => {
                let script = format!("{}\n{cmd}", batch::TRASH_FN);
                let out = log.try_clone()?;
                let err = log.try_clone()?;
                Command::new("/bin/sh")
                    .arg("-c")
                    .arg(script)
                    .stdin(Stdio::null())
                    .stdout(out)
                    .stderr(err)
                    .status()
                    .map(|s| s.code().unwrap_or(1))
                    .unwrap_or(127)
            }
        };
        if rc == 0 {
            writeln!(log, "@@STEP {i} OK")?;
        } else {
            failed = true;
            writeln!(log, "@@STEP {i} FAIL {rc}")?;
        }
        log.flush()?;
    }
    writeln!(log, "@@DONE {}", if failed { 1 } else { 0 })?;
    Ok(())
}

/// Create the private folder and the named pipe (as the user, before starting the helper).
#[cfg(unix)]
pub fn prepare(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    std::fs::write(log_path(dir), b"")?;
    let c = std::ffi::CString::new(fifo_path(dir).as_os_str().as_bytes()).map_err(std::io::Error::other)?;
    // SAFETY: c is a valid NUL-terminated path.
    if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Open the pipe for writing once the helper is reading. Gives up when
/// `stop()` says the helper will never come (password prompt cancelled).
#[cfg(unix)]
pub fn open_writer(dir: &Path, stop: impl Fn() -> bool) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    loop {
        match OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(fifo_path(dir)) {
            Ok(f) => {
                // Back to blocking writes now that the reader is there.
                use std::os::unix::io::AsRawFd;
                // SAFETY: f is an open file descriptor.
                unsafe {
                    let fl = libc::fcntl(f.as_raw_fd(), libc::F_GETFL);
                    libc::fcntl(f.as_raw_fd(), libc::F_SETFL, fl & !libc::O_NONBLOCK);
                }
                return Ok(f);
            }
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => {
                if stop() {
                    return Err(std::io::Error::other("the administrator helper did not start"));
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn helper_runs_steps_until_pipe_closes() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("session");
        prepare(&dir).unwrap();
        let d2 = dir.clone();
        let helper = std::thread::spawn(move || run(&d2).unwrap());

        let mut w = open_writer(&dir, || false).unwrap();
        let gone = t.path().join("Old.vst3");
        std::fs::create_dir_all(&gone).unwrap();
        w.write_all(encode(0, &Op::RemoveBundle { path: gone.clone() }).as_bytes()).unwrap();
        // Refused by the safety checks: fails on its own, the helper keeps going.
        w.write_all(encode(1, &Op::Delete { path: "/Volumes/Samples".into() }).as_bytes()).unwrap();
        w.write_all(encode(2, &Op::RemoveBundle { path: t.path().join("Missing.vst3") }).as_bytes()).unwrap();
        drop(w);
        helper.join().unwrap();

        let text = std::fs::read_to_string(log_path(&dir)).unwrap();
        let ev: Vec<_> = text.lines().filter_map(batch::parse_log_line).collect();
        use batch::LogEvent::*;
        assert_eq!(
            ev,
            vec![
                Begin { step: 0 }, Ok { step: 0 },
                Begin { step: 1 }, Fail { step: 1, code: 1 },
                Begin { step: 2 }, Ok { step: 2 },
                Done { failed: true }
            ]
        );
        assert!(!gone.exists());
        assert!(batch::step_outputs(&text)[&1].contains("refusing to delete"));
    }

    #[test]
    fn writer_gives_up_when_helper_never_starts() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("s");
        prepare(&dir).unwrap();
        assert!(open_writer(&dir, || true).is_err());
    }
}
