//! A port that takes one program after the other and reads it line by line: how the Python programs reach the core.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::Notify;
use tokio::task::AbortHandle;

/// The most bytes of a line, without its end; a longer one ends the connection.
pub const LONGEST: usize = 64 * 1024;

/// Who can connect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Programs that connect to `127.0.0.1`.
    Localhost,
    /// Programs of this machine that connect to any of its addresses, such as the one of its name.
    Machine,
}

/// What happens at a port, in this order for each client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Came,
    /// Without its end, LF or CR LF; what is not UTF-8 replaced.
    Line(String),
    Left,
}

/// An open port, closed when dropped, and the connection of its client with it.
#[derive(Debug)]
pub struct Port {
    port: u16,
    client: Client,
    serving: AbortHandle,
}

impl Port {
    /// Opens `port`, or any free one for 0. Takes one client after the other (the next ones wait), sends each one
    /// `hello`, and tells what they say. An error names the port: it is taken, or the system refuses it.
    pub async fn open(
        port: u16,
        reach: Reach,
        hello: Option<&'static str>,
        tell: impl Fn(Said) + Send + 'static,
    ) -> Result<Port, String> {
        Port::serve(port, reach, hello, true, tell).await
    }

    /// The same for programs of `localhost` whose words nobody needs: they are dropped, and need no ends.
    pub async fn open_unread(
        port: u16,
        tell: impl Fn(Said) + Send + 'static,
    ) -> Result<Port, String> {
        Port::serve(port, Reach::Localhost, None, false, tell).await
    }

    async fn serve(
        port: u16,
        reach: Reach,
        hello: Option<&'static str>,
        reads: bool,
        tell: impl Fn(Said) + Send + 'static,
    ) -> Result<Port, String> {
        let taken = || format!("port {port} is taken by another program");
        // On macOS a port can be had on one address while another program has it on all, and the other way round.
        let probe = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
        let probe = tokio::time::timeout(Duration::from_millis(500), probe);
        if port != 0 && matches!(probe.await, Ok(Ok(_))) {
            return Err(taken());
        }
        let address = match reach {
            Reach::Localhost => Ipv4Addr::LOCALHOST,
            Reach::Machine => Ipv4Addr::UNSPECIFIED,
        };
        let open = || {
            let listener = TcpListener::bind((address, port))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            Ok((port, tokio::net::TcpListener::from_std(listener)?))
        };
        let (port, listener) = open().map_err(|e: std::io::Error| match e.kind() {
            ErrorKind::AddrInUse => taken(),
            _ => format!("port {port} cannot be opened: {e}"),
        })?;
        let client = Client::default();
        let serving = tokio::spawn(serve(listener, client.clone(), hello, reads, tell));
        Ok(Port {
            port,
            client,
            serving: serving.abort_handle(),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Sends `line`, its end included, to the client of the moment; whether there is one. It never waits: a client
    /// that has left so much unread that `line` does not fit is cut off.
    pub fn send(&self, line: &[u8]) -> bool {
        self.client.send(line)
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        self.serving.abort();
    }
}

/// The way to the client of the moment, if there is one.
#[derive(Debug, Clone, Default)]
struct Client(Arc<Mutex<Option<Way>>>);

#[derive(Debug)]
struct Way {
    write: OwnedWriteHalf,
    /// Ends the connection.
    cut: Arc<Notify>,
}

impl Client {
    fn lock(&self) -> MutexGuard<'_, Option<Way>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, line: &[u8]) -> bool {
        let mut client = self.lock();
        let Some(Way { write, cut }) = &*client else {
            return false;
        };
        if write.try_write(line).is_ok_and(|sent| sent == line.len()) {
            return true;
        }
        cut.notify_one();
        *client = None;
        false
    }
}

async fn serve(
    listener: tokio::net::TcpListener,
    client: Client,
    hello: Option<&'static str>,
    reads: bool,
    tell: impl Fn(Said),
) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            // Such as too many open files, which may pass.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let here = stream.local_addr().map(|here| here.ip());
        if !here.is_ok_and(|here| admits(peer.ip(), here)) {
            continue;
        }
        let _ = stream.set_nodelay(true);
        // `try_write` needs it. This tokio takes a stream just accepted for ready; that is not promised.
        if stream.writable().await.is_err() {
            continue;
        }
        let (read, write) = stream.into_split();
        let cut = Arc::new(Notify::new());
        *client.lock() = Some(Way {
            write,
            cut: cut.clone(),
        });
        if let Some(hello) = hello {
            client.send(hello.as_bytes());
        }
        tell(Said::Came);
        let mut read = BufReader::new(read);
        loop {
            let line = tokio::select! {
                line = next(&mut read, reads) => line,
                () = cut.notified() => None,
            };
            let Some(line) = line else { break };
            tell(Said::Line(line));
        }
        *client.lock() = None;
        tell(Said::Left);
    }
}

/// Whether a peer at `peer`, connected to the address `here` of this machine, is on this machine.
pub fn admits(peer: IpAddr, here: IpAddr) -> bool {
    peer.to_canonical().is_loopback() || peer == here
}

/// The next line if anybody `reads` it; else what comes is dropped until the connection ends.
async fn next(read: &mut BufReader<OwnedReadHalf>, reads: bool) -> Option<String> {
    if reads {
        return next_line(read).await;
    }
    let _ = tokio::io::copy(read, &mut tokio::io::sink()).await;
    None
}

/// `None` when the connection has ended, be it in the middle of a line, or when a line is too long.
async fn next_line(read: &mut BufReader<OwnedReadHalf>) -> Option<String> {
    let mut line = Vec::new();
    let mut read = read.take(LONGEST as u64 + 2);
    read.read_until(b'\n', &mut line).await.ok()?;
    let line = line.strip_suffix(b"\n")?;
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    (line.len() <= LONGEST).then(|| String::from_utf8_lossy(line).into_owned())
}
