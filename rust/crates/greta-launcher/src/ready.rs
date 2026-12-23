//! When Greta is ready, as `tests/wait_greta.py` decides it: the STOMP port accepts connections, then a request ends
//! with audio.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use greta_bus::capture::Recording;
use greta_bus::client::BusClient;
use greta_bus::messages::Topics;
use greta_bus::requests::{RequestId, fml_request};
use tokio::time::{Instant, sleep, timeout_at};

/// Delays and limits of `tests/wait_greta.py`.
#[derive(Debug, Clone)]
pub struct Readiness {
    /// STOMP address of the broker.
    pub broker: String,
    /// FML sent until it ends with audio (`tests/fml/01-salutation.xml`).
    pub fml: String,
    /// Total time allowed (`--timeout`, default 300 s).
    pub timeout: Duration,
    /// Between two tries of the port (2 s).
    pub port_retry: Duration,
    /// Between two requests that did not end with audio (5 s).
    pub request_retry: Duration,
    /// Time allowed for one request (60 s, as `capture(timeout=60.0)`).
    pub request_timeout: Duration,
    /// Rest after the first good answer, before saying ready (2 s).
    pub rest: Duration,
}

impl Readiness {
    /// The values of `tests/wait_greta.py` for `fml` on `broker`.
    pub fn new(broker: &str, fml: &str) -> Self {
        Readiness {
            broker: broker.to_string(),
            fml: fml.to_string(),
            timeout: Duration::from_secs(300),
            port_retry: Duration::from_secs(2),
            request_retry: Duration::from_secs(5),
            request_timeout: Duration::from_secs(60),
            rest: Duration::from_secs(2),
        }
    }
}

/// Why Greta is not ready.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotReady {
    /// The STOMP port never opened.
    PortClosed,
    /// The port opened, but no request ended with audio in time.
    NoAudio,
}

/// Waits until Greta is ready. Returns the time it took to get the first good answer (before the rest).
pub async fn wait_ready(check: &Readiness) -> Result<Duration, NotReady> {
    let start = Instant::now();
    let deadline = start + check.timeout;
    loop {
        match timeout_at(deadline, tokio::net::TcpStream::connect(&check.broker)).await {
            Ok(Ok(_)) => break,
            Err(_) => return Err(NotReady::PortClosed),
            Ok(Err(_)) if Instant::now() + check.port_retry >= deadline => {
                return Err(NotReady::PortClosed);
            }
            Ok(Err(_)) => sleep(check.port_retry).await,
        }
    }
    loop {
        let attempt_deadline = (Instant::now() + check.request_timeout).min(deadline);
        if let Ok(true) = timeout_at(attempt_deadline, ends_with_audio(check)).await {
            let took = start.elapsed();
            sleep(check.rest).await;
            return Ok(took);
        }
        if Instant::now() + check.request_retry >= deadline {
            return Err(NotReady::NoAudio);
        }
        sleep(check.request_retry).await;
    }
}

/// One request of `check.fml`: does it end with `end` and some audio?
async fn ends_with_audio(check: &Readiness) -> bool {
    let topics = Topics::default();
    let subscribe = vec![topics.audio.clone(), topics.feedback.clone()];
    let Ok(mut bus) = BusClient::connect(&check.broker, topics, &subscribe).await else {
        return false;
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let Ok(id) = RequestId::new(&format!("rswait{nanos:x}")) else {
        return false;
    };
    let Ok(request) = fml_request(bus.topics(), &id, &check.fml) else {
        return false;
    };
    if bus.send(request).await.is_err() {
        return false;
    }
    let mut rec = Recording::new(&id);
    while let Some(msg) = bus.next().await {
        if let Ok(msg) = msg
            && rec.feed(&msg)
        {
            break;
        }
    }
    rec.end() == Some("end") && rec.audio_s() > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn quick(broker: String) -> Readiness {
        Readiness {
            timeout: Duration::from_millis(1500),
            port_retry: Duration::from_millis(100),
            request_retry: Duration::from_millis(100),
            request_timeout: Duration::from_millis(300),
            rest: Duration::ZERO,
            ..Readiness::new(&broker, "<fml-apml/>")
        }
    }

    fn closed_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    #[tokio::test]
    async fn a_port_that_never_opens_is_not_ready_in_time() {
        let started = Instant::now();
        let result = wait_ready(&quick(format!("127.0.0.1:{}", closed_port()))).await;
        assert_eq!(result, Err(NotReady::PortClosed));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn an_open_port_that_never_answers_is_not_ready_in_time() {
        // Accepts connections but speaks no STOMP: every request attempt must fail or time out, then retry.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let broker = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        let started = Instant::now();
        assert_eq!(wait_ready(&quick(broker)).await, Err(NotReady::NoAudio));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
