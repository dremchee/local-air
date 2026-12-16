//! Isolated ownership rehearsal. The two locks stand in for UARTs, including
//! the PM port that SnowApp retains when PM is disabled. Only our child runs.
use super::{Server, STATE};
use std::{
    net::TcpListener,
    sync::{Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

type Ports = [Mutex<()>; 2];
type Lease<'a> = [MutexGuard<'a, ()>; 2];

fn acquire(ports: &Ports) -> Option<Lease<'_>> {
    Some([ports[0].try_lock().ok()?, ports[1].try_lock().ok()?])
}

// Fictional CMF, startup script and settings. Verify all bytes before handoff;
// no reads or writes of OEM paths. The live image may be replaced only in RAM.
const ORIGINAL: [&[u8]; 3] = [b"fixture-cmf", b"fixture-start", b"wifi=guest;pm25=off"];

struct Trial<'a> {
    live: [Vec<u8>; 3],
    backup: [Vec<u8>; 3],
    ports: &'a Ports,
    original: Option<Lease<'a>>,
    candidate: Option<(Server, Lease<'a>)>,
}

impl<'a> Trial<'a> {
    fn new(ports: &'a Ports) -> Self {
        let live = ORIGINAL.map(Vec::from);
        Self {
            backup: live.clone(),
            live,
            ports,
            original: Some(acquire(ports).unwrap()),
            candidate: None,
        }
    }

    fn start(&mut self, usb: bool, watchdog_paused: bool, port: u16, limit: u8) -> bool {
        if !usb || !watchdog_paused || self.original.is_none() || self.backup != self.live {
            return false;
        }
        self.original.take();
        self.live[1] = b"temporary-launch".to_vec();
        let lease = acquire(self.ports).unwrap();
        match Server::launch(port, limit) {
            Ok(server) => {
                self.candidate = Some((server, lease));
                true
            }
            Err(status) => {
                assert!(!status.success());
                drop(lease);
                self.restore();
                false
            }
        }
    }

    fn supervise(&mut self, budget: Duration) -> std::process::ExitStatus {
        let (server, _) = self.candidate.as_mut().unwrap();
        let deadline = Instant::now() + budget;
        let status = loop {
            if let Some(status) = server.0.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                server.0.kill().unwrap();
                break server.0.wait().unwrap();
            }
            thread::sleep(Duration::from_millis(10));
        };
        self.restore();
        status
    }

    fn restore(&mut self) {
        // Wait for the child to exit before dropping the candidate's leases.
        self.candidate.take();
        self.live.clone_from(&self.backup);
        if self.original.is_none() {
            self.original = Some(acquire(self.ports).unwrap());
        }
    }
}

#[test]
fn occupied_pm_port_releases_partial_lease_and_missing_preconditions_block_handoff() {
    let ports = Ports::default();
    let busy = ports[1].lock().unwrap();
    assert!(acquire(&ports).is_none());
    assert!(ports[0].try_lock().is_ok());
    drop(busy);
    let mut trial = Trial::new(&ports);
    assert!(!trial.start(false, true, 0, 1));
    assert!(!trial.start(true, false, 0, 1));
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    assert!(trial.candidate.is_none());
}

#[test]
fn failed_bind_returns_both_leases_and_allows_a_later_trial() {
    let ports = Ports::default();
    let mut trial = Trial::new(&ports);
    let occupied = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    assert!(!trial.start(true, true, occupied.local_addr().unwrap().port(), 1));
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    assert!(ports.iter().all(|p| p.try_lock().is_err()));
    assert!(trial.start(true, true, 0, 8));
    assert!(trial.original.is_none());
    assert!(!trial.start(true, true, 0, 8));
    let server = &mut trial.candidate.as_mut().unwrap().0;
    assert_eq!(server.request(STATE, 200)["simulated"], true);
    server.0.kill().unwrap();
    assert!(!trial.supervise(Duration::from_secs(4)).success());
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    assert!(trial.candidate.is_none());
}

#[test]
fn bounded_trial_exits_without_a_client_and_releases_listener() {
    let ports = Ports::default();
    let mut trial = Trial::new(&ports);
    assert!(trial.start(true, true, 0, 1));
    let server = &mut trial.candidate.as_mut().unwrap().0;
    let address = server.1;
    assert!(trial.supervise(Duration::from_secs(4)).success());
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    assert!(TcpListener::bind(address).is_ok());
}

#[test]
fn reject_damaged_backup_then_restore_on_external_watchdog_deadline() {
    let ports = Ports::default();
    let mut trial = Trial::new(&ports);
    trial.backup[0].pop();
    assert!(!trial.start(true, true, 0, 8));
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    trial.backup.clone_from(&trial.live);
    assert!(trial.start(true, true, 0, 8));
    assert_ne!(trial.live[1], ORIGINAL[1]);
    assert!(!trial.supervise(Duration::from_millis(50)).success());
    assert_eq!(trial.live, ORIGINAL);
    assert!(trial.original.is_some());
    assert!(trial.candidate.is_none());
}
