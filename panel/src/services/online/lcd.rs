//! Direct touch controls for the same signed release store as the web panel.
use super::*;
use crate::services::{diagnostics, package::Release};

#[cfg(not(target_arch = "arm"))]
mod simulated;
#[cfg(not(target_arch = "arm"))]
pub use simulated::Simulated;

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Phase {
    #[default]
    Disabled,
    Idle,
    Checking,
    Available,
    Downloading,
    CheckFailed(Failure),
    DownloadFailed(Failure),
    Current,
    Ready,
    ConfirmStock,
    Returning,
    StockFailed,
    Installing,
    Pending,
    Trial,
    RolledBack,
    Power,
    Failed,
    Space,
}

#[derive(Default)]
pub struct Firmware {
    pub(crate) phase: Phase,
    // The home header follows the signed offer even when the update page
    // has never been opened. Keep acknowledgement local to this boot.
    notice: Option<u32>,
    seen: Option<u32>,
    /// The startup scripts accept an update without a cable.
    pub(crate) on_battery: bool,
    release: Option<Release>,
    deadline: Option<Instant>,
    /// The install button takes the place of the download button. Ignore a
    /// tap that was meant for the latter.
    settled: Option<Instant>,
    previous: Phase,
    refresh: Option<Instant>,
    install: Option<JoinHandle<Phase>>,
    /// Set only by a host simulator: actions change the phase and do no work.
    simulated: bool,
}

fn restore() -> Phase {
    let Some(_claim) = Slot::claim(&BUSY) else {
        return Phase::Failed;
    };
    if !diagnostics::powered() {
        return Phase::Power;
    }
    let script = device_paths::render(concat!(
        include_str!("../../../../station/scripts/appliance/uninstall.sh"),
        "\n",
        include_str!("../../../../station/scripts/appliance/restore-stock.sh")
    ));
    let status = std::process::Command::new("/bin/sh")
        .arg("-ec")
        .arg(script)
        .args(["restore-stock", "--uninstall"])
        .env_clear()
        .env("PATH", "/sbin:/bin:/usr/sbin:/usr/bin")
        .stdin(std::process::Stdio::null())
        .status();
    if status.is_ok_and(|s| s.success()) {
        Phase::Returning
    } else {
        Phase::StockFailed
    }
}

fn install(release: Release) -> Phase {
    let result = (|| {
        let _claim = Slot::claim(&BUSY).ok_or(io::ErrorKind::WouldBlock)?;
        let store = Store::open(Path::new(device_paths::CONFIG))?;
        if !diagnostics::can_update() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Verify the exact release shown on the confirmation page, including
        // both image digests, even if a web upload replaced it in the meantime.
        store.install(&release, diagnostics::can_update)
    })();
    match result {
        Ok(()) => Phase::Pending,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            if diagnostics::can_update() {
                Phase::Space
            } else {
                Phase::Power
            }
        }
        Err(_) => Phase::Failed,
    }
}

impl Firmware {
    pub(crate) fn has_notice(&self) -> bool {
        self.notice.is_some() && self.notice != self.seen
    }

    pub(crate) fn acknowledge(&mut self) {
        if self.phase == Phase::Available {
            self.seen = self.release.as_ref().map(|r| r.sequence);
        }
    }

    fn sync_notice(&mut self, state: &State) -> bool {
        let before = self.has_notice();
        self.notice = match (&state.pending, state.last.as_ref().map(|r| &r.result)) {
            (None, Some(Ok(Fetched::Available(r)))) => Some(r.sequence),
            _ => None,
        };
        before != self.has_notice()
    }

    pub(crate) fn release(&self) -> Option<&Release> {
        self.release.as_ref()
    }

    /// The page has nothing to press and shows a spinner.
    pub(crate) fn working(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking
                | Phase::Downloading
                | Phase::Installing
                | Phase::Pending
                | Phase::Trial
        )
    }

    pub(crate) fn can_check(&self) -> bool {
        matches!(
            self.phase,
            Phase::Idle
                | Phase::Current
                | Phase::RolledBack
                | Phase::CheckFailed(_)
                | Phase::DownloadFailed(_)
                | Phase::Failed
                | Phase::Space
        )
    }

    pub(crate) fn check(&mut self) -> bool {
        if !self.can_check() || !(self.simulated || request(None)) {
            return false;
        }
        self.phase = Phase::Checking;
        self.refresh = None;
        true
    }

    pub(crate) fn can_download(&self) -> bool {
        matches!(self.phase, Phase::Available | Phase::DownloadFailed(_)) && self.release.is_some()
    }

    pub(crate) fn download(&mut self) -> bool {
        if !self.can_download() {
            return false;
        }
        if !self.simulated {
            let mut state = STATE.lock().unwrap();
            if state.last.as_ref().and_then(Report::offer) != self.release.as_ref()
                || !state.request(self.release.as_ref().map(|r| r.sequence))
            {
                self.refresh = None;
                return false;
            }
        }
        self.phase = Phase::Downloading;
        self.refresh = None;
        true
    }

    pub(crate) fn retry_install(&self) -> bool {
        self.release.is_some() && matches!(self.phase, Phase::Power | Phase::Space | Phase::Failed)
    }

    /// The page of a downloaded release names the version and the effects, so
    /// its button installs without another question.
    pub(crate) fn install(&mut self, now: Instant) -> bool {
        if (self.phase != Phase::Ready && !self.retry_install())
            || self.release.is_none()
            || self.settled.is_some_and(|at| now < at)
        {
            return false;
        }
        self.start(false);
        true
    }

    pub(crate) fn can_restore(&self) -> bool {
        self.can_check()
            || matches!(
                self.phase,
                Phase::Ready
                    | Phase::Available
                    | Phase::Disabled
                    | Phase::Power
                    | Phase::StockFailed
            )
    }

    pub(crate) fn confirm_stock(&mut self, now: Instant) -> bool {
        if !self.can_restore() {
            return false;
        }
        self.previous = self.phase;
        self.phase = Phase::ConfirmStock;
        self.deadline = Some(now + Duration::from_secs(45));
        true
    }

    pub(crate) fn cancel(&mut self) -> bool {
        if self.deadline.take().is_none() {
            return false;
        }
        self.phase = self.previous;
        self.refresh = None;
        true
    }

    pub(crate) fn approve(&mut self, now: Instant) -> bool {
        if self.phase != Phase::ConfirmStock {
            return false;
        }
        if !self.deadline.take().is_some_and(|until| now < until) {
            self.phase = self.previous;
            return true;
        }
        self.start(true);
        true
    }

    fn start(&mut self, stock: bool) {
        if self.simulated {
            self.phase = if stock {
                Phase::Returning
            } else {
                Phase::Installing
            };
            return;
        }
        if stock {
            self.release = None;
        }
        let release = self.release.clone();
        self.install = thread::Builder::new()
            .name("ota-lcd".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                if stock {
                    restore()
                } else {
                    release.map_or(Phase::Failed, install)
                }
            })
            .ok();
        self.phase = if stock && self.install.is_some() {
            Phase::Returning
        } else if self.install.is_some() {
            Phase::Installing
        } else {
            Phase::Failed
        };
    }

    pub fn poll(&mut self, dir: &Path, now: Instant, visible: bool) -> bool {
        if !visible {
            self.cancel();
            self.refresh = None;
            // No flash reads or signature checks in the home render loop.
            return self.sync_notice(&STATE.lock().unwrap());
        }
        if let Some(deadline) = self.deadline {
            return now >= deadline && self.cancel();
        }
        if let Some(job) = &self.install {
            if !job.is_finished() {
                return false;
            }
            self.phase = self
                .install
                .take()
                .and_then(|job| job.join().ok())
                .unwrap_or(Phase::Failed);
            self.refresh = Some(now + Duration::from_secs(4));
            return true;
        }
        // Keep a failed installation visible until the owner retries or leaves.
        if self.phase == Phase::Returning || (self.retry_install() && self.refresh.is_some()) {
            return false;
        }
        let running = match STATE.lock().unwrap().pending {
            Some(Request::Check) => Some(Phase::Checking),
            Some(Request::Download(_)) => Some(Phase::Downloading),
            None => None,
        };
        if self.refresh.is_some_and(|at| now < at)
            && running.is_some() == matches!(self.phase, Phase::Checking | Phase::Downloading)
        {
            return false;
        }
        self.refresh = Some(now + Duration::from_secs(2));
        // A web upload can replace a staged package without changing its sequence.
        let old_phase = self.phase;
        let old_release = self.release.take();
        self.phase = running.unwrap_or_else(|| self.read(dir));
        if old_phase == Phase::Downloading && self.phase == Phase::Ready {
            self.settled = Some(now + Duration::from_secs(1));
        }
        self.phase != old_phase || self.release != old_release
    }

    fn read(&mut self, dir: &Path) -> Phase {
        let Ok(store) = Store::open(dir) else {
            return Phase::Disabled;
        };
        self.on_battery = diagnostics::updates_on_battery();
        let Ok((state, _, release)) = store.snapshot() else {
            return Phase::CheckFailed(Failure::Invalid);
        };
        self.release = release;
        match state {
            Stage::Pending => Phase::Pending,
            Stage::Trial => Phase::Trial,
            Stage::Ready if self.release.is_some() => Phase::Ready,
            _ => self.online_phase(
                STATE.lock().unwrap().last.as_ref(),
                state == Stage::Rollback,
            ),
        }
    }

    fn online_phase(&mut self, last: Option<&Report>, rollback: bool) -> Phase {
        if let Some(report) = last {
            self.release = report.offer().cloned();
            match &report.result {
                Ok(Fetched::Available(_)) => return Phase::Available,
                Err(failure) if matches!(report.request, Request::Download(_)) => {
                    return Phase::DownloadFailed(*failure)
                }
                Err(failure) => return Phase::CheckFailed(*failure),
                Ok(Fetched::Current(_)) if !rollback => return Phase::Current,
                _ => {}
            }
        }
        if rollback {
            Phase::RolledBack
        } else {
            Phase::Idle
        }
    }
}

#[test]
fn restoring_requires_a_separate_unexpired_confirmation() {
    let now = Instant::now();
    let mut f = Firmware::default();
    assert!(!f.approve(now));
    assert!(f.confirm_stock(now));
    assert!(!f.confirm_stock(now));
    assert!(f.cancel());
    assert!(!f.approve(now));
    assert!(f.confirm_stock(now));
    assert!(f.approve(now + Duration::from_secs(46)));
    assert_eq!(f.phase, Phase::Disabled);
    assert!(f.install.is_none());
    f.phase = Phase::Pending;
    assert!(!f.confirm_stock(now));
}

#[test]
fn check_offer_download_and_review_are_distinct_actions() {
    let offer: Release = serde_json::from_value(serde_json::json!({
        "target":package::TARGET,"layout":device_paths::LAYOUT,"sequence":17,
        "version":"1.2.3","notes":"Changes",
        "station":{"bytes":100,"sha256":"0".repeat(64)},
        "panel":{"bytes":100,"sha256":"1".repeat(64)}
    }))
    .unwrap();
    let mut state = State::default();
    let mut f = Firmware::default();
    assert!(!state.request(Some(17)));
    assert!(state.request(None));
    assert!(!state.request(None));
    state.last = Some(Report {
        at: 1,
        request: state.pending.take().unwrap(),
        result: Ok(Fetched::Available(offer.clone())),
    });
    let now = Instant::now();
    assert!(f.sync_notice(&state));
    assert!(f.has_notice());
    assert_eq!(f.phase, Phase::Disabled);
    assert!(!f.sync_notice(&state));
    f.phase = f.online_phase(state.last.as_ref(), false);
    assert_eq!(f.phase, Phase::Available);
    f.acknowledge();
    assert!(!f.has_notice());
    assert!(!f.sync_notice(&state));
    let mut newer = offer.clone();
    newer.sequence += 1;
    state.last.as_mut().unwrap().result = Ok(Fetched::Available(newer));
    assert!(f.sync_notice(&state));
    assert!(f.has_notice());
    state.last.as_mut().unwrap().result = Ok(Fetched::Available(offer.clone()));
    assert!(f.sync_notice(&state));
    assert!(!f.has_notice());
    assert!(f.can_download());
    assert!(!f.install(now));
    assert!(!state.request(Some(18)));
    assert!(state.request(Some(17)));
    assert!(!state.request(None));
    assert!(!state.request(Some(17)));
    state.last = Some(Report {
        at: 2,
        request: state.pending.take().unwrap(),
        result: Err(Failure::Network),
    });
    f.phase = f.online_phase(state.last.as_ref(), false);
    assert_eq!(f.phase, Phase::DownloadFailed(Failure::Network));
    f.sync_notice(&state);
    assert!(!f.has_notice());
    assert!(f.can_download());
    assert!(!f.install(now));
    state.last.as_mut().unwrap().result = Err(Failure::Invalid);
    f.phase = f.online_phase(state.last.as_ref(), false);
    assert_eq!(f.phase, Phase::DownloadFailed(Failure::Invalid));
    assert!(!f.can_download());
    assert!(f.can_check());
    assert!(!state.request(Some(17)));
    state.last.as_mut().unwrap().request = Request::Check;
    f.phase = f.online_phase(state.last.as_ref(), false);
    assert_eq!(f.phase, Phase::CheckFailed(Failure::Invalid));
    f.release = Some(offer);
    f.simulated = true;
    for phase in [Phase::Ready, Phase::Power, Phase::Space, Phase::Failed] {
        f.phase = phase;
        f.settled = Some(now + Duration::from_secs(1));
        assert!(!f.install(now));
        assert_eq!(f.phase, phase);
        assert!(f.install(now + Duration::from_secs(1)));
        assert_eq!(f.phase, Phase::Installing);
        assert!(!f.install(now + Duration::from_secs(2)));
    }
}

#[test]
fn long_notes_stay_clear_of_the_download_button() {
    use crate::{locale::Locale, nav::Page, Preview, SIDE};
    let mut ui = Preview::new().unwrap();
    ui.app.navigation.page = Page::Update;
    ui.app.maintenance.firmware.phase = Phase::Available;
    let mut frame = vec![[0; 4]; SIDE * SIDE];
    let image = || package::Image {
        bytes: 100,
        sha256: "0".repeat(64),
    };
    for notes in [
        String::new(),
        "a".repeat(2048),
        "A release note\n".repeat(120),
    ] {
        ui.app.maintenance.firmware.release = Some(Release {
            target: package::TARGET.into(),
            layout: device_paths::LAYOUT.into(),
            sequence: 17,
            version: "1.2.3".into(),
            notes,
            station: image(),
            panel: image(),
        });
        for locale in Locale::ALL {
            if locale.chinese() && !ui.app.editors.cjk {
                continue;
            }
            ui.app.screen.prefs.locale = locale;
            ui.app.maintenance.firmware.phase = Phase::Available;
            ui.render(&mut frame).unwrap();
            assert!(frame[580 * SIDE..615 * SIDE]
                .iter()
                .all(|px| *px == frame[0]));
            // The page that installs also names the power it needs.
            ui.app.maintenance.firmware.phase = Phase::Ready;
            for on_battery in [false, true] {
                ui.app.maintenance.firmware.on_battery = on_battery;
                ui.render(&mut frame).unwrap();
                for gap in [482..492, 606..615] {
                    assert!(
                        frame[gap.start * SIDE..gap.end * SIDE]
                            .iter()
                            .all(|px| *px == frame[0]),
                        "{locale:?} {on_battery} {gap:?}"
                    );
                }
            }
        }
    }
}
