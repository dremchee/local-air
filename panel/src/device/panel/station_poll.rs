//! Read the collector's loopback state off the input/render thread. One
//! request is in flight at a time and the event loop chooses when to ask.
use air_sensors::state::StationState;
use std::{
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

// Trial sessions keep their fail-closed exit after this outage.
pub(super) const OUTAGE: Duration = Duration::from_secs(3);

pub(super) struct Reply {
    pub started: Instant,
    pub elapsed: Duration,
    pub state: std::result::Result<StationState, String>,
}

pub(super) struct StationPoll {
    request: Option<mpsc::SyncSender<()>>,
    replies: mpsc::Receiver<Reply>,
    worker: Option<thread::JoinHandle<()>>,
    in_flight: bool,
    pub last_ok: Instant,
}

impl StationPoll {
    pub fn new(
        fetch: impl Fn() -> std::result::Result<StationState, String> + Send + 'static,
        now: Instant,
    ) -> std::io::Result<Self> {
        let (request, requests) = mpsc::sync_channel::<()>(1);
        let (reply, replies) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("station-state".into())
            .spawn(move || {
                for () in requests {
                    let started = Instant::now();
                    let state = fetch();
                    let elapsed = started.elapsed();
                    if reply
                        .send(Reply {
                            started,
                            elapsed,
                            state,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(Self {
            request: Some(request),
            replies,
            worker: Some(worker),
            in_flight: false,
            last_ok: now,
        })
    }

    pub fn busy(&self) -> bool {
        self.in_flight
    }

    /// Ask for a new state unless the previous request is still running.
    pub fn start(&mut self) {
        if !self.in_flight {
            // A stopped worker is reported by take() as a failed poll.
            if let Some(request) = &self.request {
                let _ = request.try_send(());
            }
            self.in_flight = true;
        }
    }

    pub fn take(&mut self) -> Option<Reply> {
        let reply = match self.replies.try_recv() {
            Ok(reply) => reply,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) if self.in_flight => Reply {
                started: Instant::now(),
                elapsed: Duration::ZERO,
                state: Err("station poll stopped".into()),
            },
            Err(mpsc::TryRecvError::Disconnected) => return None,
        };
        self.in_flight = false;
        if reply.state.is_ok() {
            self.last_ok = self.last_ok.max(reply.started);
        }
        Some(reply)
    }

    pub fn outage(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.last_ok) >= OUTAGE
    }
}

impl Drop for StationPoll {
    fn drop(&mut self) {
        // The loopback request has its own connect and read timeouts.
        self.request = None;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    fn wait(poll: &mut StationPoll) -> Reply {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(reply) = poll.take() {
                return reply;
            }
            assert!(Instant::now() < end);
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn only_one_request_is_in_flight_and_the_caller_is_never_blocked() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (gate, open) = mpsc::channel::<()>();
        let counted = calls.clone();
        let t = Instant::now();
        let mut poll = StationPoll::new(
            move || {
                let n = counted.fetch_add(1, Ordering::SeqCst);
                open.recv().map_err(|e| e.to_string())?;
                Ok(StationState {
                    cycle: Some(n as u64),
                    ..Default::default()
                })
            },
            t,
        )
        .unwrap();
        let begin = Instant::now();
        for _ in 0..5 {
            poll.start();
        }
        assert!(begin.elapsed() < Duration::from_millis(100));
        assert!(poll.busy());
        assert!(poll.take().is_none());
        gate.send(()).unwrap();
        let reply = wait(&mut poll);
        assert!(reply.elapsed <= reply.started.elapsed());
        assert_eq!(reply.state.unwrap().cycle, Some(0));
        assert!(!poll.busy());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(poll.last_ok >= t);
        poll.start();
        gate.send(()).unwrap();
        assert_eq!(wait(&mut poll).state.unwrap().cycle, Some(1));
    }

    #[test]
    fn failures_keep_retrying_and_do_not_extend_the_last_success() {
        let fail = Arc::new(AtomicUsize::new(1));
        let flag = fail.clone();
        let t = Instant::now();
        let mut poll = StationPoll::new(
            move || {
                if flag.load(Ordering::SeqCst) == 1 {
                    Err("refused".into())
                } else {
                    Ok(StationState::default())
                }
            },
            t,
        )
        .unwrap();
        for _ in 0..3 {
            poll.start();
            assert_eq!(wait(&mut poll).state.unwrap_err(), "refused");
            assert_eq!(poll.last_ok, t);
        }
        assert!(!poll.outage(t + OUTAGE - Duration::from_millis(1)));
        assert!(poll.outage(t + OUTAGE));
        fail.store(0, Ordering::SeqCst);
        poll.start();
        let reply = wait(&mut poll);
        assert!(reply.state.is_ok());
        assert_eq!(poll.last_ok, reply.started);
        assert!(!poll.outage(reply.started));
    }

    #[test]
    fn a_stopped_worker_is_reported_as_a_failed_poll() {
        let mut poll = StationPoll::new(|| panic!("worker lost"), Instant::now()).unwrap();
        poll.start();
        assert!(wait(&mut poll).state.is_err());
        poll.start();
        assert!(wait(&mut poll).state.is_err());
        assert!(poll.take().is_none());
    }
}
