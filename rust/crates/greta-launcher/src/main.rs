//! Starts and supervises Greta in place of `run.sh` and `run.bat`.
//!
//!     greta-launcher [--greta <checkout>] [--log <file>] [--wait] [--wait-timeout <s>] <alias | config.xml>
//!
//! Same resolution, warnings, checks and Java command line as the scripts; in addition it refuses to start while
//! a broker port (61613, 61616) is in use, `--wait` reports when Greta answers like `tests/wait_greta.py`, and
//! Ctrl+C or SIGTERM stops Greta with SIGTERM. Exits with Greta's exit code.

use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::time::Duration;

use greta_bus::ports::busy_ports;
use greta_launcher::ports::{BROKER_PORTS, refusal};
use greta_launcher::ready::{Readiness, wait_ready};
use greta_launcher::setup::{Layout, UV_WARNING, find_bin, java_program, java_warning, uv_on_path};
use greta_launcher::supervise::run_until;
use tokio::process::Command;

const PROGRAM: &str = "greta-launcher";
const BROKER: &str = "localhost:61613";

#[derive(Default)]
struct Args {
    greta: Option<PathBuf>,
    log: Option<PathBuf>,
    wait: bool,
    wait_timeout: Option<u64>,
    config: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let mut parsed = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--greta" => parsed.greta = Some(args.next().ok_or("--greta needs a folder")?.into()),
            "--log" => parsed.log = Some(args.next().ok_or("--log needs a file")?.into()),
            "--wait" => parsed.wait = true,
            "--wait-timeout" => {
                let value = args.next().ok_or("--wait-timeout needs seconds")?;
                parsed.wait_timeout = Some(
                    value
                        .parse()
                        .map_err(|_| format!("bad --wait-timeout {value:?}"))?,
                );
            }
            _ if parsed.config.is_none() => parsed.config = Some(arg),
            _ => {} // like the scripts, which read their first argument only
        }
    }
    Ok(parsed)
}

fn locate_bin(args: &Args, cwd: &Path) -> Option<PathBuf> {
    if let Some(greta) = &args.greta {
        return find_bin(greta);
    }
    find_bin(cwd).or_else(|| {
        let exe = std::env::current_exe().ok()?;
        find_bin(exe.parent()?)
    })
}

fn java_version_output(java: &Path) -> String {
    match std::process::Command::new(java).arg("-version").output() {
        Ok(out) => {
            String::from_utf8_lossy(&out.stderr).into_owned()
                + &String::from_utf8_lossy(&out.stdout)
        }
        Err(_) => String::new(),
    }
}

async fn stop_requested() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn fail(message: &str) -> ExitCode {
    print!("{message}");
    ExitCode::from(1)
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => return fail(&format!("{e}\n")),
    };
    let cwd = std::env::current_dir().unwrap_or_default();
    let Some(bin) = locate_bin(&args, &cwd) else {
        return fail(
            "Cannot find Greta's bin/ (a folder holding bin/Modular.xml): run from the checkout or pass --greta <folder>.\n",
        );
    };
    let layout = Layout { bin: bin.clone() };
    let Some(arg) = &args.config else {
        return fail(&layout.usage(PROGRAM));
    };
    let Some(config) = layout.resolve(arg, &cwd) else {
        return fail(&format!(
            "Unknown configuration: {arg}\n\n{}",
            layout.usage(PROGRAM)
        ));
    };

    let java = java_program(std::env::var_os("JAVA_HOME").as_deref());
    if let Some(warning) = java_warning(&java_version_output(&java)) {
        println!("{warning}");
    }
    if !uv_on_path(std::env::var_os("PATH").as_deref()) {
        println!("{UV_WARNING}");
    }
    if !bin.join("Modular.jar").is_file() {
        return fail("bin/Modular.jar is missing: compile first with  ant -f build-all.xml\n");
    }
    let busy = busy_ports("localhost", &BROKER_PORTS, Duration::from_millis(500));
    if !busy.is_empty() {
        return fail(&refusal(&busy));
    }

    println!("Configuration: {}", config.display());
    let mut command = Command::new(&java);
    command
        .current_dir(&bin)
        .arg("-Dfile.encoding=UTF-8")
        .arg("-jar")
        .arg("Modular.jar")
        .arg(&config);
    if let Some(log) = &args.log {
        let file = match std::fs::File::create(log) {
            Ok(file) => file,
            Err(e) => return fail(&format!("cannot write {}: {e}\n", log.display())),
        };
        match file.try_clone() {
            Ok(copy) => command.stdout(Stdio::from(copy)).stderr(Stdio::from(file)),
            Err(e) => return fail(&format!("cannot write {}: {e}\n", log.display())),
        };
    }

    if args.wait {
        let fml_path = bin
            .join("..")
            .join("tests")
            .join("fml")
            .join("01-salutation.xml");
        match std::fs::read_to_string(&fml_path) {
            Ok(fml) => {
                let mut check = Readiness::new(BROKER, &fml);
                if let Some(seconds) = args.wait_timeout {
                    check.timeout = Duration::from_secs(seconds);
                }
                tokio::spawn(async move {
                    match wait_ready(&check).await {
                        Ok(took) => println!("Greta ready after {} s", took.as_secs()),
                        Err(why) => println!(
                            "Greta not ready after {} s: {why:?}",
                            check.timeout.as_secs()
                        ),
                    }
                });
            }
            Err(e) => println!("--wait: cannot read {}: {e}", fml_path.display()),
        }
    }

    match run_until(command, stop_requested()).await {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => fail(&format!("cannot run {}: {e}\n", java.display())),
    }
}
