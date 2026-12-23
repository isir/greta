//! The STOMP broker of `greta-core`: what Greta's clients need of ActiveMQ, topics only and nothing stored. Unlike
//! ActiveMQ, it listens on this machine only unless told otherwise, refuses to start on a busy port, ends the
//! connection after every `ERROR`, cuts off a client that has stopped reading, and sends no heart-beats.

pub mod frame;
pub mod hub;

use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener};
use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use bytes::{Buf, Bytes};
use futures::StreamExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;
use tokio_util::codec::FramedRead;

use crate::ports::busy_ports;
use frame::{FrameError, Frames, Version, head};
use hub::{ClientId, Hub, Reply, error};

/// A client for which more bytes than this wait already is cut off when the next message comes.
const MAX_WAITING: usize = 64 * 1024 * 1024;
/// How long a client whose connection ends may take to read what was sent to it.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// Who can reach the broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listen {
    /// `127.0.0.1` and `::1`.
    ThisMachine,
    /// This address instead, e.g. `0.0.0.0` for every machine of the network.
    Address(IpAddr),
}

/// A running broker, on a thread of its own. Dropping it ends every connection.
#[derive(Debug)]
pub struct Broker {
    address: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Broker {
    /// Opens `port`, or any free one for 0. Clients can connect once this returns. An error says why the port cannot be
    /// had: something listens there already, or the system refuses it.
    pub fn start(listen: Listen, port: u16) -> Result<Broker, String> {
        let failed = |e: io::Error| format!("the broker cannot start: {e}");
        let listeners = open(listen, port)?;
        let address = listeners[0].local_addr().map_err(failed)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(failed)?;
        let listeners: Vec<tokio::net::TcpListener> = {
            let _context = runtime.enter();
            let listeners = listeners.into_iter();
            let listeners = listeners.map(tokio::net::TcpListener::from_std);
            listeners.collect::<Result<_, _>>().map_err(failed)?
        };
        let (stop, stopped) = oneshot::channel();
        let thread = std::thread::Builder::new()
            .name("broker".to_string())
            .spawn(move || runtime.block_on(run(listeners, stopped)))
            .map_err(failed)?;
        Ok(Broker {
            address,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.address.port()
    }

    /// Where a client on this machine connects, e.g. `127.0.0.1:61613`.
    pub fn address(&self) -> String {
        let mut address = self.address;
        match address.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => address.set_ip(Ipv4Addr::LOCALHOST.into()),
            IpAddr::V6(ip) if ip.is_unspecified() => address.set_ip(Ipv6Addr::LOCALHOST.into()),
            _ => {}
        }
        address.to_string()
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// An error if something listens on `port` already. Connecting to it is needed: on macOS a second program can bind
/// `127.0.0.1` beside one that listens on every address, as ActiveMQ does, and the clients would be split between both.
pub fn check_port(listen: Listen, port: u16) -> Result<(), String> {
    let mut hosts = vec!["127.0.0.1".to_string(), "::1".to_string()];
    if let Listen::Address(ip) = listen
        && !ip.is_unspecified()
    {
        hosts.push(ip.to_string());
    }
    let busy = |host: &String| !busy_ports(host, &[port], Duration::from_millis(500)).is_empty();
    if port != 0 && hosts.iter().any(busy) {
        return Err(taken(port));
    }
    Ok(())
}

fn taken(port: u16) -> String {
    format!("port {port} is taken: another Greta (or another program) is running")
}

fn open(listen: Listen, port: u16) -> Result<Vec<TcpListener>, String> {
    check_port(listen, port)?;
    let refused = |e: io::Error| match e.kind() {
        io::ErrorKind::AddrInUse => taken(port),
        _ => format!("port {port} cannot be opened: {e}"),
    };
    let bind = |ip: IpAddr, port: u16| -> io::Result<TcpListener> {
        let listener = TcpListener::bind((ip, port))?;
        listener.set_nonblocking(true)?;
        Ok(listener)
    };
    if let Listen::Address(ip) = listen {
        return Ok(vec![bind(ip, port).map_err(refused)?]);
    }
    loop {
        let first = bind(Ipv4Addr::LOCALHOST.into(), port).map_err(refused)?;
        let got = first.local_addr().map_err(refused)?.port();
        match bind(Ipv6Addr::LOCALHOST.into(), got) {
            Ok(second) => return Ok(vec![first, second]),
            // The port that was free for one family is not for the other: another one.
            Err(e) if e.kind() == io::ErrorKind::AddrInUse && port == 0 => {}
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => return Err(taken(port)),
            // No IPv6 here.
            Err(_) => return Ok(vec![first]),
        }
    }
}

/// Serves until the broker is dropped; the connections end with the runtime.
async fn run(listeners: Vec<tokio::net::TcpListener>, stopped: oneshot::Receiver<()>) {
    let shared = Shared::default();
    for listener in listeners {
        tokio::spawn(accept(listener, shared.clone()));
    }
    let _ = stopped.await;
}

async fn accept(listener: tokio::net::TcpListener, shared: Shared) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                let _ = stream.set_nodelay(true);
                shared.lock().join(stream, shared.clone());
            }
            Err(e) => {
                // Such as too many open files: it passes when clients leave.
                eprintln!("broker: a client could not connect: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

/// What the connections share. One frame is received and passed on under one lock, so all readers see one order.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<State>>);

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[derive(Default)]
struct State {
    hub: Hub,
    clients: HashMap<ClientId, Client>,
}

/// The way to a client. Its writer ends once this is gone and everything is sent.
struct Client {
    queue: mpsc::UnboundedSender<Outgoing>,
    /// Bytes in the queue, with those being written.
    waiting: Arc<AtomicUsize>,
    version: Version,
    connection: AbortHandle,
}

/// Command and headers, and the body, which all readers of a message share.
struct Outgoing {
    head: Vec<u8>,
    body: Bytes,
}

impl Outgoing {
    fn size(&self) -> usize {
        self.head.len() + self.body.len() + 1
    }
}

impl State {
    fn join(&mut self, stream: TcpStream, shared: Shared) {
        let id = self.hub.join();
        let (queue, queued) = mpsc::unbounded_channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let (read, write) = stream.into_split();
        let writing = write_queue(write, queued, waiting.clone());
        let connection = tokio::spawn(serve(id, read, writing, shared)).abort_handle();
        let client = Client {
            queue,
            waiting,
            version: Version::V1_2,
            connection,
        };
        self.clients.insert(id, client);
    }

    fn leave(&mut self, id: ClientId) {
        self.hub.leave(id);
        self.clients.remove(&id);
    }

    /// Puts `reply` into the queue of client `id`.
    fn deliver(&mut self, id: ClientId, reply: Reply) {
        let Some(client) = self.clients.get_mut(&id) else {
            return;
        };
        client.version = self.hub.version(id).unwrap_or(client.version);
        let (frame, last) = match reply {
            Reply::Frame(frame) => (Some(frame), false),
            Reply::Last(frame) => (Some(frame), true),
            Reply::Close => (None, true),
        };
        if client.waiting.load(Ordering::Relaxed) > MAX_WAITING {
            eprintln!(
                "broker: client {id} does not read, cut off with more than {MAX_WAITING} bytes waiting"
            );
            client.connection.abort();
            return self.leave(id);
        }
        if let Some(frame) = frame {
            if frame.command == "ERROR" {
                let why = frame.header("message").unwrap_or_default();
                eprintln!("broker: client {id} refused: {why}");
            }
            let out = Outgoing {
                head: head(&frame.command, &frame.headers, client.version),
                body: frame.body,
            };
            client.waiting.fetch_add(out.size(), Ordering::Relaxed);
            // The writer is gone if the connection broke; the reader notices too.
            let _ = client.queue.send(out);
        }
        if last {
            self.leave(id);
        }
    }
}

/// One connection, from `CONNECT` to its end.
async fn serve(
    id: ClientId,
    read: OwnedReadHalf,
    writing: impl Future<Output = ()>,
    shared: Shared,
) {
    let mut frames = FramedRead::new(read, Frames::default());
    let mut writing = pin!(writing);
    tokio::select! {
        () = read_frames(id, &mut frames, &shared) => {}
        () = &mut writing => return shared.lock().leave(id),
    }
    shared.lock().leave(id);
    // What it still sends must be read, or the system would throw away what it has not read yet.
    let mut rest = [0; 8192];
    let read_on = async { while matches!(frames.get_mut().read(&mut rest).await, Ok(1..)) {} };
    let _ = tokio::time::timeout(LAST_WORDS, async { tokio::join!(writing, read_on) }).await;
}

/// Receives the frames of client `id` until it leaves.
async fn read_frames(
    id: ClientId,
    frames: &mut FramedRead<OwnedReadHalf, Frames>,
    shared: &Shared,
) {
    while let Some(read) = frames.next().await {
        let mut state = shared.lock();
        let replies = match read {
            Ok(frame) => state.hub.receive(id, frame),
            Err(FrameError::Refused(why)) => vec![(id, Reply::Last(error(&why, None)))],
            Err(FrameError::Io(_)) => return,
        };
        // Before the next frame is read, which may have come with this one.
        frames.decoder_mut().version = state.hub.version(id);
        for (to, reply) in replies {
            state.deliver(to, reply);
        }
        if !state.clients.contains_key(&id) {
            return;
        }
    }
}

/// Sends what comes into the queue, each frame in as few packets as possible, until nothing more can come.
async fn write_queue(
    mut write: OwnedWriteHalf,
    mut queued: mpsc::UnboundedReceiver<Outgoing>,
    waiting: Arc<AtomicUsize>,
) {
    while let Some(out) = queued.recv().await {
        let size = out.size();
        let mut bytes = Bytes::from(out.head).chain(out.body).chain(&b"\0"[..]);
        if write.write_all_buf(&mut bytes).await.is_err() {
            return;
        }
        waiting.fetch_sub(size, Ordering::Relaxed);
    }
    let _ = write.shutdown().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_listens_on_this_machine_only() {
        let addresses = |listen| {
            let listeners = open(listen, 0).unwrap();
            let address = |l: &TcpListener| l.local_addr().unwrap();
            listeners.iter().map(address).collect::<Vec<_>>()
        };
        let own = addresses(Listen::ThisMachine);
        assert_eq!(own[0].ip().to_string(), "127.0.0.1");
        assert!(own.iter().all(|a| a.ip().is_loopback()), "{own:?}");
        assert!(own.iter().all(|a| a.port() == own[0].port()), "{own:?}");
        let every = addresses(Listen::Address("0.0.0.0".parse().unwrap()));
        assert_eq!(every.len(), 1);
        assert_eq!(every[0].ip().to_string(), "0.0.0.0");
    }

    #[test]
    fn a_client_on_this_machine_finds_it() {
        for (listen, host) in [
            (Listen::ThisMachine, "127.0.0.1"),
            (Listen::Address("0.0.0.0".parse().unwrap()), "127.0.0.1"),
        ] {
            let broker = Broker::start(listen, 0).unwrap();
            assert_eq!(broker.address(), format!("{host}:{}", broker.port()));
            std::net::TcpStream::connect(broker.address()).unwrap();
        }
    }
}
