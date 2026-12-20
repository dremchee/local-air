//! Direct touch controls for the same signed release store as the web panel.
use super::*;
use crate::web::{diagnostics, package::Release};

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Phase {
    #[default]
    Disabled,
    Idle,
    Checking,
    Current,
    Ready,
    Confirm,
    ConfirmStock,
    Returning,
    StockFailed,
    Installing,
    Pending,
    Trial,
    RolledBack,
    Power,
    Failed,
    Network,
    Space,
}

#[derive(Default)]
pub struct Firmware {
    pub(crate) phase: Phase,
    release: Option<Release>,
    deadline: Option<Instant>,
    previous: Phase,
    refresh: Option<Instant>,
    install: Option<JoinHandle<Phase>>,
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
        if !diagnostics::powered() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Verify the exact release shown on the confirmation page, including
        // both image digests, even if a web upload replaced it in the meantime.
        store.install(&release, diagnostics::powered)
    })();
    match result {
        Ok(()) => Phase::Pending,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            if diagnostics::powered() {
                Phase::Space
            } else {
                Phase::Power
            }
        }
        Err(_) => Phase::Failed,
    }
}

impl Firmware {
    pub(crate) fn release(&self) -> Option<&Release> {
        self.release.as_ref()
    }

    pub(crate) fn can_check(&self) -> bool {
        matches!(
            self.phase,
            Phase::Idle
                | Phase::Current
                | Phase::RolledBack
                | Phase::Network
                | Phase::Failed
                | Phase::Space
        )
    }

    pub(crate) fn check(&mut self) -> bool {
        if !self.can_check() {
            return false;
        }
        self.phase = Phase::Checking;
        self.refresh = None;
        request();
        true
    }

    pub(crate) fn review(&mut self, now: Instant) -> bool {
        if self.phase != Phase::Ready || self.release.is_none() {
            return false;
        }
        self.previous = self.phase;
        self.phase = Phase::Confirm;
        self.deadline = Some(now + Duration::from_secs(45));
        true
    }

    pub(crate) fn can_restore(&self) -> bool {
        self.can_check()
            || matches!(
                self.phase,
                Phase::Ready | Phase::Disabled | Phase::Power | Phase::StockFailed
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
        if !matches!(self.phase, Phase::Confirm | Phase::ConfirmStock) {
            return false;
        }
        if !self.deadline.take().is_some_and(|until| now < until) {
            self.phase = self.previous;
            return true;
        }
        let stock = self.phase == Phase::ConfirmStock;
        let release = self.release.take();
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
        true
    }

    pub fn poll(&mut self, dir: &Path, now: Instant, visible: bool) -> bool {
        if !visible {
            self.cancel();
            self.refresh = None;
            return false;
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
        if self.phase == Phase::Returning {
            return false;
        }
        let checking = REQUESTED.load(Ordering::Acquire);
        if self.refresh.is_some_and(|at| now < at) && checking == (self.phase == Phase::Checking) {
            return false;
        }
        self.refresh = Some(now + Duration::from_secs(2));
        // A web upload can replace a staged package without changing its sequence.
        let old_phase = self.phase;
        let old_release = self.release.take();
        self.phase = if checking {
            Phase::Checking
        } else {
            self.read(dir)
        };
        self.phase != old_phase || self.release != old_release
    }

    fn read(&mut self, dir: &Path) -> Phase {
        let Ok(store) = Store::open(dir) else {
            return Phase::Disabled;
        };
        let Ok((state, _, release)) = store.snapshot() else {
            return Phase::Failed;
        };
        self.release = release;
        match state {
            "pending" => Phase::Pending,
            "trial" => Phase::Trial,
            "ready" if self.release.is_some() => Phase::Ready,
            "rollback" => Phase::RolledBack,
            _ => match LAST.lock().ok().and_then(|r| *r).map(|r| r.result) {
                Some(Ok(Fetched::Current(_))) => Phase::Current,
                Some(Err(Failure::Network)) => Phase::Network,
                Some(Err(Failure::Storage)) => Phase::Space,
                Some(Err(_)) => Phase::Failed,
                _ => Phase::Idle,
            },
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
