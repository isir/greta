//! A program that this one starts and talks with in lines: the speech worker, and Greta's Python scripts.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// A program to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// A path, or a name to look for on the `PATH`.
    pub path: PathBuf,
    pub args: Vec<OsString>,
    /// Its working directory, where it finds and writes its files.
    pub dir: PathBuf,
    /// What it finds in its environment besides this program's.
    pub env: Vec<(OsString, OsString)>,
}

/// What is said to a program that runs, and what it says: its lines, then `None` when it has ended.
pub struct Talk {
    pub requests: Sender<Vec<u8>>,
    pub lines: Receiver<Option<String>>,
}

/// A program that runs. Dropping this ends it, and what it has started.
pub struct Running {
    /// `None` once it was ended and waited for: its number may then be another program's.
    child: Option<Child>,
    /// Tells its lines' reader that it was ended.
    tell: Sender<Option<String>>,
}

/// Starts `program`. Its error output is that of this program.
pub fn spawn(program: &Program) -> Result<(Running, Talk), String> {
    let mut command = Command::new(&program.path);
    command
        .args(&program.args)
        .current_dir(&program.dir)
        .envs(program.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    // A group of its own, to end it with the programs that it starts: `uv` starts Python. A Ctrl+C in the terminal
    // then reaches this program only, which ends the other one.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command.spawn().map_err(|e| e.to_string())?;

    let mut input = child.stdin.take().expect("piped");
    let (requests, inbox) = channel::<Vec<u8>>();
    // Writes beside the reading: a program that does not read holds up the pipe.
    thread::spawn(move || {
        for request in inbox {
            if input.write_all(&request).is_err() {
                break;
            }
        }
    });
    let mut output = BufReader::new(child.stdout.take().expect("piped"));
    let (tell, lines) = channel();
    let told = tell.clone();
    thread::spawn(move || {
        let mut line = Vec::new();
        while output.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            let text = String::from_utf8_lossy(&line);
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            if tell.send(Some(text)).is_err() {
                return;
            }
            line.clear();
        }
        let _ = tell.send(None);
    });
    let running = Running {
        child: Some(child),
        tell: told,
    };
    Ok((running, Talk { requests, lines }))
}

impl Running {
    /// Ends it; how it ended, by itself if it already had.
    pub fn end(mut self) -> Option<ExitStatus> {
        self.finish()
    }

    fn finish(&mut self) -> Option<ExitStatus> {
        let mut child = self.child.take()?;
        kill(&mut child);
        // On Windows, what it has started may still hold its output open.
        let _ = self.tell.send(None);
        child.wait().ok()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Ends the child and all that it has started: its group. A program that is being started right then can miss the
/// signal (seen on macOS), so the group gets another one once the child cannot start any more. The child is not
/// waited for until then, which keeps its number from being given to another group.
#[cfg(unix)]
fn kill(child: &mut Child) {
    let Ok(group) = libc::pid_t::try_from(child.id()) else {
        return;
    };
    // SAFETY: the calls send signals, and write to `info`, which any bytes are fine for.
    unsafe {
        libc::killpg(group, libc::SIGKILL);
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let has_ended = libc::WEXITED | libc::WNOWAIT;
        while libc::waitid(libc::P_PID, child.id(), &mut info, has_ended) == -1
            && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
        {}
        libc::killpg(group, libc::SIGKILL);
    }
}

#[cfg(not(unix))]
fn kill(child: &mut Child) {
    let _ = child.kill();
}
