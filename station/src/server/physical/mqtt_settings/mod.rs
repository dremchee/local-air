use air_service::mqtt::{Frame, Link, Worker};
use mqtt_profile::Profile;
use std::{
    io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU16, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
type Source = Arc<dyn Fn() -> Frame + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ProfileState {
    Pending,
    Ready,
    Error,
}

#[derive(Clone)]
pub(super) struct Status {
    pub source: &'static str,
    pub link: Option<Arc<Link>>,
    pub profile: ProfileState,
    pub revision: u64,
}

impl Status {
    pub(super) fn initial(enabled: bool, cli: Option<Arc<Link>>) -> Self {
        // HTTP may accept /health before the monitor reads mqtt.json.
        // A missing file is a valid, disabled profile at revision zero.
        let (source, profile) = match (enabled, cli.is_some()) {
            (false, _) => ("unavailable", ProfileState::Ready),
            (true, true) => ("cli", ProfileState::Ready),
            (true, false) => ("profile", ProfileState::Pending),
        };
        Self {
            source,
            profile,
            link: cli,
            revision: 0,
        }
    }
}

pub(super) struct Monitor {
    stop: mpsc::Sender<()>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Monitor {
    pub fn start(
        dir: PathBuf,
        bind: Ipv4Addr,
        http_port: Arc<AtomicU16>,
        source: Source,
        status: Arc<Mutex<Status>>,
        report_dir: Option<PathBuf>,
    ) -> io::Result<Self> {
        let (stop, rx) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("mqtt-profile".into())
            .spawn(move || {
                let mut publisher = Publisher {
                    report_dir,
                    ..Default::default()
                };
                loop {
                    publisher.refresh(
                        &dir,
                        bind,
                        http_port.load(Ordering::Relaxed),
                        &source,
                        &status,
                    );
                    if rx.recv_timeout(POLL_INTERVAL) != Err(mpsc::RecvTimeoutError::Timeout) {
                        break;
                    }
                }
                drop(publisher);
                status.lock().unwrap().link = None;
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Active {
    profile: Profile,
    link: Arc<Link>,
    worker: Worker,
}

#[derive(Default)]
struct Publisher {
    report_dir: Option<PathBuf>,
    active: Option<Active>,
}

impl Publisher {
    fn refresh(
        &mut self,
        dir: &Path,
        bind: Ipv4Addr,
        http_port: u16,
        source: &Source,
        status: &Mutex<Status>,
    ) {
        let (profile, revision, mut state) = match Profile::load_watched(dir) {
            Ok((profile, _)) if profile.enabled && profile.host == bind && http_port == 0 => {
                // Wait for the operating system to pick the HTTP port.
                (None, 0, ProfileState::Pending)
            }
            Ok((profile, _))
                if profile.enabled && profile.host == bind && profile.port == http_port =>
            {
                (None, profile.revision, ProfileState::Error)
            }
            Ok((profile, file)) => {
                let revision = profile.revision;
                (
                    file.filter(|_| profile.enabled).map(|file| (profile, file)),
                    revision,
                    ProfileState::Ready,
                )
            }
            Err(_) => (None, 0, ProfileState::Error),
        };
        if let (Some((next, _)), Some(active)) = (&profile, &self.active) {
            // An identical atomic save still retires the worker's pinned file.
            if next == &active.profile
                && !active.worker.is_finished()
                && active.link.profile_current()
            {
                return;
            }
        }

        // The worker joins on drop. Never hold the HTTP status lock across a
        // worker shutdown or start, and never run two publishers side by side.
        drop(self.active.take());
        let link = profile.and_then(|(profile, file)| {
            match start(&profile, file, source, self.report_dir.as_deref()) {
                Ok((link, worker)) => {
                    self.active = Some(Active {
                        profile,
                        link: link.clone(),
                        worker,
                    });
                    Some(link)
                }
                Err(()) => {
                    state = ProfileState::Error;
                    None
                }
            }
        });
        let mut status = status.lock().unwrap();
        status.link = link;
        status.profile = state;
        status.revision = revision;
    }
}

fn start(
    profile: &Profile,
    file: mqtt_profile::ProfileFile,
    source: &Source,
    report_dir: Option<&Path>,
) -> Result<(Arc<Link>, Worker), ()> {
    let credentials = (!profile.username.is_empty())
        .then(|| (profile.username.clone(), profile.password.clone()));
    let mut link = Link::station(
        profile.host,
        profile.port,
        &profile.suffix,
        profile.discovery,
        credentials,
    )
    .map_err(|_| ())?;
    if profile.format == mqtt_profile::Format::Qingping {
        let mac = std::fs::read_to_string("/sys/class/net/wlan0/address").map_err(|_| ())?;
        link.use_qingping(&mac).map_err(|_| ())?;
    }
    link.watch_profile(file);
    if let Some(dir) = report_dir {
        link.enable_panel_reports(dir);
    }
    let link = Arc::new(link);
    let source = source.clone();
    let worker = link.clone().start(move || source()).map_err(|_| ())?;
    Ok((link, worker))
}

#[cfg(test)]
mod loopback;

#[cfg(test)]
mod tests;
