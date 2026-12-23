//! Supervision the scripts lack: run Greta until it exits or the launcher is asked to stop, then stop it gracefully and
//! report its exit code.

use std::future::Future;
use std::process::ExitStatus;

use tokio::process::{Child, Command};

/// The exit code a shell would report for `status`: the process's code, or 128 + the signal that killed it
/// (`run.sh` stopped with SIGTERM gives 143).
pub fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    1
}

/// Runs `command` until it exits by itself or `stop` completes. On `stop`, asks the process to terminate (SIGTERM
/// on Unix, so the JVM runs its shutdown hooks; TerminateProcess on Windows) and waits for it. Returns its exit
/// code. The process is killed if this future is dropped before it ends.
pub async fn run_until(
    mut command: Command,
    stop: impl Future<Output = ()>,
) -> std::io::Result<i32> {
    command.kill_on_drop(true);
    let mut child = command.spawn()?;
    tokio::pin!(stop);
    tokio::select! {
        status = child.wait() => return Ok(exit_code(status?)),
        () = &mut stop => {}
    }
    terminate(&mut child)?;
    Ok(exit_code(child.wait().await?))
}

#[cfg(unix)]
fn terminate(child: &mut Child) -> std::io::Result<()> {
    let Some(pid) = child.id() else {
        return Ok(()); // already waited for
    };
    let pid = libc::pid_t::try_from(pid).map_err(std::io::Error::other)?;
    // SAFETY: kill(2) only sends a signal. The child has not been reaped (we hold it and its id is still known),
    // so the pid cannot belong to another process.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        return Ok(());
    }
    let error = std::io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(()) // exited in the meantime
    } else {
        Err(error)
    }
}

#[cfg(not(unix))]
fn terminate(child: &mut Child) -> std::io::Result<()> {
    child.start_kill()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.arg("-c").arg(script);
        command
    }

    #[test]
    fn exit_code_is_the_process_code() {
        let status = std::process::Command::new("sh")
            .args(["-c", "exit 3"])
            .status()
            .unwrap();
        assert_eq!(exit_code(status), 3);
    }

    #[test]
    fn exit_code_of_a_signalled_process_is_128_plus_the_signal() {
        let status = std::process::Command::new("sh")
            .args(["-c", "kill -TERM $$"])
            .status()
            .unwrap();
        assert_eq!(exit_code(status), 143);
    }

    #[tokio::test]
    async fn returns_the_code_of_a_process_that_exits_by_itself() {
        let code = run_until(sh("exit 7"), std::future::pending())
            .await
            .unwrap();
        assert_eq!(code, 7);
    }

    #[tokio::test]
    async fn stop_terminates_the_process() {
        let started = Instant::now();
        let stop = tokio::time::sleep(Duration::from_millis(200));
        let code = run_until(sh("exec sleep 30"), stop).await.unwrap();
        assert_eq!(code, 143);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn stop_sends_sigterm_so_the_process_can_shut_down_cleanly() {
        // A process that traps TERM exits 42 on SIGTERM; on SIGKILL it could not, and would report 137.
        let script = "trap 'exit 42' TERM; while :; do sleep 0.1; done";
        let stop = tokio::time::sleep(Duration::from_millis(300));
        let code = run_until(sh(script), stop).await.unwrap();
        assert_eq!(code, 42);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[tokio::test]
    async fn returns_the_code_of_a_process_that_exits_by_itself() {
        let mut command = Command::new("cmd");
        command.args(["/C", "exit 7"]);
        assert_eq!(run_until(command, std::future::pending()).await.unwrap(), 7);
    }

    #[tokio::test]
    async fn stop_terminates_the_process() {
        let mut command = Command::new("ping");
        command.args(["-n", "30", "127.0.0.1"]);
        let started = Instant::now();
        run_until(command, tokio::time::sleep(Duration::from_millis(200)))
            .await
            .unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
