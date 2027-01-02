//! Update states for a host simulator. No request, file or program of the
//! real update channel is involved: a button only changes the shown phase.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Simulated {
    Disabled,
    Idle,
    Current,
    Available,
    Offline,
    Invalid,
    DownloadFailed,
    Ready,
    NoPower,
    NoSpace,
    Failed,
    Pending,
    Trial,
    RolledBack,
}

fn release() -> Release {
    let image = || package::Image {
        bytes: 8 * 1024 * 1024,
        sha256: "0".repeat(64),
    };
    Release {
        target: package::TARGET.into(),
        layout: device_paths::LAYOUT.into(),
        sequence: 1000,
        version: "9.9.9".into(),
        notes: "A simulated release.\nNothing is downloaded or installed.".into(),
        station: image(),
        panel: image(),
    }
}

impl Firmware {
    /// Show `state` and keep every later action inside the simulator.
    pub fn simulate(&mut self, state: Simulated) {
        use Simulated::*;
        let phase = match state {
            Disabled => Phase::Disabled,
            Idle => Phase::Idle,
            Current => Phase::Current,
            Available => Phase::Available,
            Offline => Phase::CheckFailed(Failure::Network),
            Invalid => Phase::CheckFailed(Failure::Invalid),
            DownloadFailed => Phase::DownloadFailed(Failure::Network),
            Ready => Phase::Ready,
            NoPower => Phase::Power,
            NoSpace => Phase::Space,
            Failed => Phase::Failed,
            Pending => Phase::Pending,
            Trial => Phase::Trial,
            RolledBack => Phase::RolledBack,
        };
        *self = Self {
            simulated: true,
            phase,
            release: matches!(
                state,
                Available | DownloadFailed | Ready | NoPower | NoSpace | Failed
            )
            .then(release),
            ..Self::default()
        };
        if phase == Phase::Available {
            self.notice = self.release.as_ref().map(|r| r.sequence);
        }
    }

    /// The state that follows the running work, or None when idle.
    pub fn simulated_next(&self) -> Option<Simulated> {
        match self.phase {
            _ if !self.simulated => None,
            Phase::Checking => Some(Simulated::Available),
            Phase::Downloading => Some(Simulated::Ready),
            Phase::Installing => Some(Simulated::Pending),
            _ => None,
        }
    }
}

#[test]
fn a_simulated_update_runs_to_the_end_without_a_worker() {
    let now = Instant::now();
    let mut f = Firmware::default();
    f.simulate(Simulated::Idle);
    assert!(f.check());
    assert_eq!(f.phase, Phase::Checking);
    f.simulate(f.simulated_next().unwrap());
    assert!(f.download());
    assert_eq!(f.phase, Phase::Downloading);
    f.simulate(f.simulated_next().unwrap());
    assert!(f.install(now));
    assert_eq!(f.phase, Phase::Installing);
    assert!(f.install.is_none());
    f.simulate(f.simulated_next().unwrap());
    assert_eq!(f.phase, Phase::Pending);
    assert_eq!(f.simulated_next(), None);
    f.simulate(Simulated::Idle);
    assert!(f.confirm_stock(now));
    assert!(f.approve(now));
    assert_eq!(f.phase, Phase::Returning);
    assert!(f.install.is_none());
}
