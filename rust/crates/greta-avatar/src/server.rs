//! The bridge's connections: to the core on one side, to the windows on the other.

use std::convert::Infallible;
use std::io;
use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Buf;
use greta_bus::client::{BusClient, BusError};
use greta_bus::messages::{BusMessage, Topics};
use greta_bus::ports::busy_ports;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::bridge::Bridge;
use crate::outbox::Outbox;
use crate::wire::Message;

/// How long a window may take nothing before it is cut off.
pub const PATIENCE: Duration = Duration::from_secs(30);

/// Between two attempts to reach the core.
const AGAIN: Duration = Duration::from_secs(1);
/// For one attempt: something may listen there that is no broker.
const ATTEMPT: Duration = Duration::from_secs(5);

/// Opens the port for windows, on this machine only; 0 for any free one.
pub async fn listen(port: u16) -> Result<TcpListener, String> {
    let taken = || format!("port {port} is taken: another greta-avatar (or program) is running");
    // On macOS the system lets two programs have it.
    if port != 0 && !busy_ports("127.0.0.1", &[port], Duration::from_millis(500)).is_empty() {
        return Err(taken());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await;
    listener.map_err(|e| match e.kind() {
        io::ErrorKind::AddrInUse => taken(),
        _ => format!("port {port} cannot be opened: {e}"),
    })
}

/// Tells every window what the core at `core` (`host:port`) says, whichever of them is there first.
pub async fn serve(
    mut bridge: Bridge,
    listener: TcpListener,
    core: String,
    patience: Duration,
) -> Infallible {
    let (tell, mut events) = unbounded_channel();
    // It ends with this future, for then nobody hears it.
    tokio::spawn(hear(core, tell));
    let mut windows: Vec<Window> = Vec::new();
    loop {
        let said = tokio::select! {
            window = listener.accept() => {
                match window {
                    Ok((stream, _)) => windows.push(Window::new(stream, &bridge, patience)),
                    Err(e) => {
                        // Such as too many open files: it passes when others leave.
                        eprintln!("greta-avatar: a window could not connect: {e}");
                        sleep(Duration::from_millis(100)).await;
                    }
                }
                continue;
            }
            Some(event) = events.recv() => match event {
                Event::There => bridge.restart(),
                Event::Said(message) => bridge.handle(message),
                Event::Gone => {
                    bridge.alone();
                    continue;
                }
            },
        };
        windows.retain(|window| !window.task.is_finished());
        for window in &windows {
            window.post.put(&said);
        }
    }
}

/// From the core.
enum Event {
    There,
    Said(BusMessage),
    Gone,
}

/// Looks for the core and passes on what it says, again and again, until nobody wants to know.
async fn hear(core: String, tell: UnboundedSender<Event>) {
    let topics = Topics::default();
    let subscribe = [&topics.fap, &topics.bap, &topics.audio, &topics.feedback].map(String::clone);
    let mut told = false;
    while !tell.is_closed() {
        let bus = timeout(
            ATTEMPT,
            BusClient::connect(&core, topics.clone(), &subscribe),
        )
        .await;
        let why = match bus {
            Ok(Ok(bus)) => {
                println!("greta-avatar: the core is there ({core})");
                told = false;
                listen_to(bus, &tell).await
            }
            Ok(Err(why)) => why.to_string(),
            Err(_) => "no answer".into(),
        };
        if !told {
            println!("greta-avatar: no core on {core}, waiting for it: {why}");
            told = true;
        }
        sleep(AGAIN).await;
    }
}

/// Until the connection ends; why it did.
async fn listen_to(mut bus: BusClient, tell: &UnboundedSender<Event>) -> String {
    // Whether anybody wants to know is asked before the next attempt.
    let pass_on = |event| {
        let _ = tell.send(event);
    };
    pass_on(Event::There);
    let why = loop {
        match bus.next().await {
            Some(Ok(message)) => pass_on(Event::Said(message)),
            Some(Err(BusError::Message(why))) => {
                eprintln!("greta-avatar: message skipped: {why}");
            }
            Some(Err(why)) => break why.to_string(),
            None => break "it has closed the connection".into(),
        }
    };
    pass_on(Event::Gone);
    why
}

/// A window that is connected. Its connection has a task of its own, so that a slow one holds up nobody.
struct Window {
    post: Arc<Post>,
    task: JoinHandle<()>,
}

impl Window {
    fn new(stream: TcpStream, bridge: &Bridge, patience: Duration) -> Window {
        // A pose is late if the system waits for more to send with it.
        let _ = stream.set_nodelay(true);
        let post = Arc::new(Post::default());
        post.put(&bridge.greeting());
        let task = tokio::spawn(deliver(stream, post.clone(), patience));
        Window { post, task }
    }
}

/// What waits for a window, and the bell.
#[derive(Default)]
struct Post {
    outbox: Mutex<Outbox>,
    more: Notify,
}

impl Post {
    fn put(&self, messages: &[Message]) {
        let mut outbox = self.outbox.lock().unwrap_or_else(PoisonError::into_inner);
        for message in messages {
            outbox.put(message);
        }
        self.more.notify_one();
    }

    async fn next(&self) -> bytes::Bytes {
        loop {
            let next = {
                let outbox = self.outbox.lock();
                outbox.unwrap_or_else(PoisonError::into_inner).take()
            };
            match next {
                Some(message) => return message,
                None => self.more.notified().await,
            }
        }
    }
}

/// Until the window leaves or takes nothing for too long.
async fn deliver(mut stream: TcpStream, post: Arc<Post>, patience: Duration) {
    println!("greta-avatar: a window has connected");
    let (mut from, mut to) = stream.split();
    let write = async {
        loop {
            let mut message = post.next().await;
            while message.has_remaining() {
                match timeout(patience, to.write(&message)).await {
                    Ok(Ok(taken @ 1..)) => message.advance(taken),
                    Ok(_) => return "a window has left",
                    Err(_) => return "a window has stood still for too long and is cut off",
                }
            }
        }
    };
    // It has nothing to say, but this is how one sees that it leaves.
    let read = async {
        let mut nothing = [0; 64];
        while let Ok(1..) = from.read(&mut nothing).await {}
        "a window has left"
    };
    let why = tokio::select! {
        why = write => why,
        why = read => why,
    };
    println!("greta-avatar: {why}");
}
