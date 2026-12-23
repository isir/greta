//! Whether something listens on a port already.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// The ports of `ports` on which `host` accepts a TCP connection within `timeout`.
pub fn busy_ports(host: &str, ports: &[u16], timeout: Duration) -> Vec<u16> {
    ports
        .iter()
        .copied()
        .filter(|&port| {
            (host, port)
                .to_socket_addrs()
                .into_iter()
                .flatten()
                .any(|addr| TcpStream::connect_timeout(&addr, timeout).is_ok())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const QUICK: Duration = Duration::from_millis(500);

    #[test]
    fn a_listening_port_is_busy() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(busy_ports("localhost", &[port], QUICK), [port]);
    }

    #[test]
    fn a_closed_port_is_free() {
        let port = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        assert!(busy_ports("localhost", &[port], QUICK).is_empty());
    }

    #[test]
    fn reports_only_the_busy_ones_in_order() {
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let b = TcpListener::bind("127.0.0.1:0").unwrap();
        let (pa, pb) = (
            a.local_addr().unwrap().port(),
            b.local_addr().unwrap().port(),
        );
        let free = {
            let c = TcpListener::bind("127.0.0.1:0").unwrap();
            c.local_addr().unwrap().port()
        };
        assert_eq!(busy_ports("localhost", &[pb, free, pa], QUICK), [pb, pa]);
    }
}
