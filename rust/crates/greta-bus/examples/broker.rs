//! The broker alone, to question it with `scripts/probe_broker.py`:
//! `cargo run --release -p greta-bus --example broker -- [PORT]`. Ctrl-C ends it.

use greta_bus::broker::{Broker, Listen};

fn main() -> Result<(), String> {
    let port = match std::env::args().nth(1) {
        Some(port) => port.parse().map_err(|e| format!("port {port:?}: {e}"))?,
        None => 61613,
    };
    let broker = Broker::start(Listen::ThisMachine, port)?;
    println!("listening on {}", broker.address());
    loop {
        std::thread::park();
    }
}
