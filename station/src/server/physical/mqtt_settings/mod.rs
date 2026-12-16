use local_air::mqtt::{Frame, Link, Worker};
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

#[derive(Default)]
struct Publisher {
    report_dir: Option<PathBuf>,
    active: Option<(Profile, Worker)>,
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
        if let (Some((next, _)), Some((previous, worker))) = (&profile, &self.active) {
            if next == previous && !worker.is_finished() {
                return;
            }
        }

        // The worker joins on drop. Never hold the HTTP status lock across a
        // worker shutdown or start, and never run two publishers side by side.
        drop(self.active.take());
        let link = profile.and_then(|(profile, file)| {
            match start(&profile, file, source, self.report_dir.as_deref()) {
                Ok((link, worker)) => {
                    self.active = Some((profile, worker));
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
mod tests {
    use super::*;
    use local_air::live::Feed;
    use serde_json::json;
    use std::{fs, os::unix::fs::DirBuilderExt, sync::atomic::AtomicUsize, time::Instant};

    pub(super) struct TestDir(pub(super) PathBuf);

    impl TestDir {
        pub(super) fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "local-air-mqtt-profile-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(super) fn status() -> Mutex<Status> {
        Mutex::new(Status::initial(true, None))
    }

    #[test]
    fn refresh_replaces_only_changed_profiles_and_stops_invalid_or_disabled_publishers() {
        let dir = TestDir::new();
        // A feed with no sensor polls keeps the real worker in its preflight
        // loop, so the test exercises the thread lifecycle without networking.
        let feed = Feed::default();
        let source: Source = Arc::new(move || feed.snapshot().into());
        let status = status();
        let refresh = |publisher: &mut Publisher, http_port| {
            publisher.refresh(&dir.0, Ipv4Addr::LOCALHOST, http_port, &source, &status)
        };
        let read_status = || status.lock().unwrap().clone();
        let mut publisher = Publisher::default();
        assert_eq!(read_status().profile, ProfileState::Pending);
        refresh(&mut publisher, 8787);
        assert!(read_status().link.is_none());
        assert_eq!(read_status().profile, ProfileState::Ready);
        assert_eq!(read_status().revision, 0);

        let mut profile = Profile {
            revision: 123,
            enabled: true,
            port: 1884,
            suffix: "lab".into(),
            discovery: true,
            username: "test-user".into(),
            password: "test-password".into(),
            ..Profile::default()
        };
        profile.save(&dir.0).unwrap();
        refresh(&mut publisher, 0);
        assert!(read_status().link.is_none());
        assert_eq!(read_status().profile, ProfileState::Pending);
        assert_eq!(read_status().revision, 0);
        refresh(&mut publisher, 8787);
        assert_eq!(read_status().revision, 123);
        assert_eq!(read_status().profile, ProfileState::Ready);
        let link = read_status().link.unwrap();
        assert_eq!(
            link.health(),
            json!({"id":"local_air_lab","port":1884,"ha_discovery":true,"connected":false})
        );
        refresh(&mut publisher, 8787);
        assert!(Arc::ptr_eq(&read_status().link.unwrap(), &link));

        // Credentials alone are enough to replace the publisher.
        profile.password = "replacement-password".into();
        profile.revision += 1;
        profile.save(&dir.0).unwrap();
        refresh(&mut publisher, 8787);
        let replacement = read_status().link.unwrap();
        assert!(!Arc::ptr_eq(&replacement, &link));
        assert_eq!(Arc::strong_count(&link), 1);
        assert_eq!(read_status().revision, 124);

        fs::write(dir.0.join("mqtt.json"), "{bad-profile").unwrap();
        refresh(&mut publisher, 8787);
        assert!(read_status().link.is_none());
        assert_eq!(read_status().profile, ProfileState::Error);
        assert_eq!(read_status().revision, 0);
        assert_eq!(Arc::strong_count(&replacement), 1);

        profile.port = 8787;
        profile.revision += 1;
        profile.save(&dir.0).unwrap();
        refresh(&mut publisher, 8787);
        assert!(read_status().link.is_none());
        assert_eq!(read_status().profile, ProfileState::Error);
        assert_eq!(read_status().revision, 125);

        refresh(&mut publisher, 18787);
        let recovered = read_status().link.unwrap();
        assert_eq!(read_status().profile, ProfileState::Ready);
        profile.enabled = false;
        profile.revision += 1;
        profile.save(&dir.0).unwrap();
        refresh(&mut publisher, 18787);
        assert!(read_status().link.is_none());
        assert_eq!(read_status().profile, ProfileState::Ready);
        assert_eq!(read_status().revision, 126);
        assert_eq!(Arc::strong_count(&recovered), 1);
    }

    #[test]
    fn monitor_observes_saved_profiles_and_joins_its_publisher_on_drop() {
        let dir = TestDir::new();
        let status = Arc::new(status());
        let mut profile = Profile {
            revision: 1,
            ..Profile::default()
        };
        profile.save(&dir.0).unwrap();
        let feed = Feed::default();
        let monitor = Monitor::start(
            dir.0.clone(),
            Ipv4Addr::LOCALHOST,
            Arc::new(AtomicU16::new(8787)),
            Arc::new(move || feed.snapshot().into()),
            status.clone(),
            None,
        )
        .unwrap();
        let wait_for = |revision| {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let current = status.lock().unwrap().clone();
                if current.revision == revision {
                    break current.link;
                }
                assert!(
                    Instant::now() < deadline,
                    "profile revision was not applied"
                );
                thread::sleep(Duration::from_millis(10));
            }
        };
        assert!(wait_for(1).is_none());
        profile.enabled = true;
        profile.revision = 2;
        profile.save(&dir.0).unwrap();
        let link = wait_for(2).unwrap();
        drop(monitor);
        assert!(status.lock().unwrap().link.is_none());
        assert_eq!(Arc::strong_count(&link), 1);
    }
}
