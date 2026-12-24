//! Connections wait here until their request has arrived, so an idle or slow
//! sender takes no worker. One address can't take all the workers either.
use super::http;
use std::{
    io,
    net::{IpAddr, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Requests served at once. A live view leaves this count, see `Lease`.
const WORKERS: usize = 4;
const PER_PEER: usize = 3;
/// A browser opens several connections at once and may leave some unused.
const WAITING: usize = 32;
const ARRIVAL: Duration = Duration::from_secs(6);

struct Waiting {
    socket: TcpStream,
    peer: IpAddr,
    until: Instant,
}

/// One of the workers, taken by `peer` until this is dropped.
pub(super) struct Lease {
    busy: Arc<Mutex<Vec<IpAddr>>>,
    peer: IpAddr,
}

impl Drop for Lease {
    fn drop(&mut self) {
        let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = busy.iter().position(|p| *p == self.peer) {
            busy.swap_remove(i);
        }
    }
}

#[derive(Default)]
pub(super) struct Intake {
    waiting: Vec<Waiting>,
    busy: Arc<Mutex<Vec<IpAddr>>>,
}

impl Intake {
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn add(&mut self, socket: TcpStream, peer: IpAddr, now: Instant) -> io::Result<()> {
        socket.set_nonblocking(true)?;
        if self.waiting.len() >= WAITING {
            // Close the oldest connection of the address that has the most.
            let count = |peer| self.waiting.iter().filter(|w| w.peer == peer).count();
            let most = self.waiting.iter().map(|w| count(w.peer)).max();
            if let Some(i) = self
                .waiting
                .iter()
                .position(|w| Some(count(w.peer)) == most)
            {
                self.waiting.remove(i);
            }
        }
        self.waiting.push(Waiting {
            socket,
            peer,
            until: now + ARRIVAL,
        });
        Ok(())
    }

    /// The oldest connection that has its request and may take a worker.
    pub fn next(&mut self, now: Instant) -> Option<(TcpStream, Lease)> {
        let mut i = 0;
        while i < self.waiting.len() {
            {
                let busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
                if busy.len() >= WORKERS {
                    return None;
                }
                let peer = self.waiting[i].peer;
                if busy.iter().filter(|p| **p == peer).count() >= PER_PEER {
                    i += 1;
                    continue;
                }
            }
            match arrived(&self.waiting[i].socket) {
                Ok(true) => {
                    let Waiting { socket, peer, .. } = self.waiting.remove(i);
                    self.busy
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(peer);
                    let busy = self.busy.clone();
                    return Some((socket, Lease { busy, peer }));
                }
                Ok(false) if now < self.waiting[i].until => i += 1,
                _ => {
                    self.waiting.remove(i);
                }
            }
        }
        None
    }
}

fn arrived(socket: &TcpStream) -> io::Result<bool> {
    let mut buf = [0; http::HEAD + http::BODY];
    match socket.peek(&mut buf) {
        Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
        Ok(n) => Ok(http::complete(&buf[..n])),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};

    const GET: &[u8] = b"GET / HTTP/1.1\r\nHost: a\r\n\r\n";

    struct Net {
        listener: TcpListener,
        intake: Intake,
        now: Instant,
    }

    impl Net {
        fn new() -> Self {
            Self {
                listener: TcpListener::bind("127.0.0.1:0").unwrap(),
                intake: Intake::default(),
                now: Instant::now(),
            }
        }

        /// A connection from `10.0.0.<host>` that has sent `data`.
        fn connect(&mut self, host: u8, data: &[u8]) -> TcpStream {
            let mut client = TcpStream::connect(self.listener.local_addr().unwrap()).unwrap();
            client.write_all(data).unwrap();
            let (server, _) = self.listener.accept().unwrap();
            if !data.is_empty() {
                server.peek(&mut [0]).unwrap();
            }
            let peer = IpAddr::from([10, 0, 0, host]);
            self.intake.add(server, peer, self.now).unwrap();
            client
        }
    }

    #[test]
    fn a_connection_without_its_request_takes_no_worker() {
        let mut net = Net::new();
        let _quiet: Vec<_> = (0..8).map(|_| net.connect(2, b"")).collect();
        let _head = net.connect(2, b"GET / HTTP/1.1\r\nHost: a\r\n");
        let _body = net.connect(2, b"POST /api/login HTTP/1.1\r\nContent-Length: 9\r\n\r\n{");
        assert!(net.intake.next(net.now).is_none());
        let _owner = net.connect(2, GET);
        assert!(net.intake.next(net.now).is_some());
        assert_eq!(net.intake.waiting.len(), 10);
        // They are closed when nothing more arrives.
        assert!(net.intake.next(net.now + ARRIVAL).is_none());
        assert!(net.intake.is_empty());
    }

    #[test]
    fn one_address_leaves_a_worker_for_the_others() {
        let mut net = Net::new();
        let _clients: Vec<_> = (0..5).map(|_| net.connect(2, GET)).collect();
        let _first = net.intake.next(net.now).unwrap();
        let _second = net.intake.next(net.now).unwrap();
        let third = net.intake.next(net.now).unwrap();
        assert!(net.intake.next(net.now).is_none());
        let _owner = net.connect(3, GET);
        let (_, owner) = net.intake.next(net.now).unwrap();
        assert_eq!(owner.peer, IpAddr::from([10, 0, 0, 3]));
        // A free worker goes to the next request in line.
        drop(third);
        let _fourth = net.intake.next(net.now).unwrap();
        assert!(net.intake.next(net.now).is_none());
    }

    #[test]
    fn a_flood_pushes_out_its_own_connections() {
        let mut net = Net::new();
        let _owner = net.connect(3, b"");
        let _flood: Vec<_> = (0..WAITING * 2).map(|_| net.connect(2, b"")).collect();
        assert_eq!(net.intake.waiting.len(), WAITING);
        assert_eq!(net.intake.waiting[0].peer, IpAddr::from([10, 0, 0, 3]));
    }
}
