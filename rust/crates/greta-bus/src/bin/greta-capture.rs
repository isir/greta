//! Plays FML files on a running Greta and records each request as `tests/reference.py` does (frames and audio
//! of the request until its end, then 0.5 s of settling, then a 1.5 s pause before the next file).
//!
//!     greta-capture --out <dir> [--broker 127.0.0.1:61613] <fml>...
//!
//! Writes `<dir>/<fml name>/{faps,baps,audio,end}.txt` (see `greta_bus::capture`); compare them with the golden
//! references with `scripts/compare_golden.py`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use greta_bus::capture::Recording;
use greta_bus::client::BusClient;
use greta_bus::messages::Topics;
use greta_bus::requests::{RequestId, fml_request};
use tokio::time::{Instant, timeout_at};

const TIMEOUT: Duration = Duration::from_secs(60); // tests/reference.py: capture(timeout=60.0)
const SETTLE: Duration = Duration::from_millis(500); // tests/reference.py: capture(settle=0.5)
const PAUSE: Duration = Duration::from_millis(1500); // tests/test_reference.py: PAUSE_S

struct Args {
    out: PathBuf,
    broker: String,
    fml: Vec<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let (mut out, mut broker, mut fml) = (None, "127.0.0.1:61613".to_string(), Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().map(PathBuf::from),
            "--broker" => broker = args.next().ok_or("--broker needs an address")?,
            _ => fml.push(PathBuf::from(arg)),
        }
    }
    let out = out.ok_or("missing --out <dir>")?;
    if fml.is_empty() {
        return Err("no FML file given".into());
    }
    Ok(Args { out, broker, fml })
}

fn fresh_id() -> RequestId {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    RequestId::new(&format!("rs{nanos:x}")).expect("hex digits make a valid request id")
}

/// Reads messages into `rec` until `deadline`, or until the request ends when `until_end` is set.
async fn record(bus: &mut BusClient, rec: &mut Recording, deadline: Instant, until_end: bool) {
    loop {
        match timeout_at(deadline, bus.next()).await {
            Err(_) => return,
            Ok(None) => {
                eprintln!("the broker closed the connection");
                return;
            }
            Ok(Some(Err(e))) => eprintln!("skipped a message: {e}"),
            Ok(Some(Ok(msg))) => {
                if rec.feed(&msg) && until_end {
                    return;
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\nusage: greta-capture --out <dir> [--broker host:port] <fml>...");
            return ExitCode::from(2);
        }
    };
    let topics = Topics::default();
    let subscribe = vec![
        topics.fap.clone(),
        topics.bap.clone(),
        topics.audio.clone(),
        topics.feedback.clone(),
    ];
    let mut bus = match BusClient::connect(&args.broker, topics, &subscribe).await {
        Ok(bus) => bus,
        Err(e) => {
            eprintln!("cannot connect to {}: {e}", args.broker);
            return ExitCode::FAILURE;
        }
    };
    for path in &args.fml {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let fml = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("{}: {e} (UTF-8 FML only)", path.display());
                return ExitCode::FAILURE;
            }
        };
        let id = fresh_id();
        let request = match fml_request(bus.topics(), &id, &fml) {
            Ok(request) => request,
            Err(e) => {
                eprintln!("{name}: {e}");
                return ExitCode::FAILURE;
            }
        };
        if let Err(e) = bus.send(request).await {
            eprintln!("{name}: {e}");
            return ExitCode::FAILURE;
        }
        let mut rec = Recording::new(&id);
        record(&mut bus, &mut rec, Instant::now() + TIMEOUT, true).await;
        record(&mut bus, &mut rec, Instant::now() + SETTLE, false).await;
        if let Err(e) = rec.write(&args.out.join(name.as_ref())) {
            eprintln!("{name}: cannot write the capture: {e}");
            return ExitCode::FAILURE;
        }
        println!("{name:24} {}", rec.end().unwrap_or("timeout"));
        let mut idle = Recording::new(&id);
        record(&mut bus, &mut idle, Instant::now() + PAUSE, false).await;
    }
    ExitCode::SUCCESS
}
