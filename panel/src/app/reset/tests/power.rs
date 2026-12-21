use super::super::{execute, recover};
use super::{fixture, Preferences};
use std::{
    env, fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{self, Command},
};

const CHECKPOINT: &str = "CGS1_TEST_RESET_EXIT_AT";
const RECOVERY: &str = "CGS1_TEST_RESET_RECOVERY";
const LOST_POWER: i32 = 91;
const MARKER: &str = ".reset-v1";

// Every label after a change means that its parent directory was synced.
const FILE_STEPS: &[&str] = &[
    "wifi.conf",
    "wpa_supplicant.conf",
    "wifi.json",
    "mqtt.json",
    air_offsets::time::FILE,
    "forecast.addr",
    "weather.json",
    "web-login.v1",
    "web-key.v1",
    "web-cert.v1",
    "online",
    "display.json",
    "finished",
];

const REMOVED: &[(&str, &[u8])] = &[
    ("wifi.json", b"legacy-wifi-test-secret"),
    ("mqtt.json", b"mqtt-test-secret"),
    (air_offsets::time::FILE, b"custom-ntp.example"),
    ("forecast.addr", b"custom-forecast.example"),
    ("weather.json", b"weather-test-secret"),
    ("web-login.v1", b"web-login-test-secret"),
    ("web-key.v1", b"web-key-test-secret"),
    ("web-cert.v1", b"web-certificate-fixture"),
    ("ota/online", b"online-update-fixture"),
];
const KEPT: &[(&str, &[u8])] = &[
    ("history.sqlite3", b"history fixture"),
    ("history.sqlite3-wal", b"history wal fixture"),
    ("ota/installed", b"running version fixture"),
    ("other.json", b"unrelated fixture"),
];
const WIFI_GLOBALS: &str = "country=US\nctrl_interface=/var/run/wpa_supplicant\n";
const NETWORKS: &str = "network={\nssid=\"private-test-ssid\"\npsk=\"wpa-test-secret\"\n}\nnetwork = {\nkey_mgmt=WPA-EAP\ndisabled=1\n}\n";
const SELECTED: &str = "ssid=private-test-ssid\nother=keep\n";

pub(in crate::app::reset) fn checkpoint(label: &str) {
    if env::var(CHECKPOINT).is_ok_and(|at| at == label) {
        // A returned error or a panic would exercise ordinary rollback/Drop.
        process::exit(LOST_POWER);
    }
}

fn defaults() -> Preferences {
    let mut defaults = Preferences::default();
    defaults.setup_pending = true;
    defaults.pm25.run = 18;
    defaults.co2_calibration_run = 23;
    defaults.tvoc_reset_run = 37;
    defaults
}

struct Setup {
    config: PathBuf,
    wifi: PathBuf,
    prior_display: Vec<u8>,
}

impl Setup {
    fn new(root: &Path) -> Self {
        let config = root.join("config");
        fs::DirBuilder::new().mode(0o700).create(&config).unwrap();
        fs::create_dir(config.join("ota")).unwrap();
        let radio = root.join("radio");
        fs::DirBuilder::new().mode(0o700).create(&radio).unwrap();
        let wifi = radio.join("wpa_supplicant.conf");
        fs::write(&wifi, format!("{WIFI_GLOBALS}{NETWORKS}")).unwrap();
        fs::write(radio.join("wifi.conf"), SELECTED).unwrap();
        for (name, data) in REMOVED.iter().chain(KEPT) {
            fs::write(config.join(name), data).unwrap();
        }
        let mut old = defaults();
        old.setup_pending = false;
        old.web_enabled = true;
        old.pm25.enabled = false;
        old.pm25.run -= 1;
        old.locale = crate::locale::Locale::Fr;
        old.save(&config).unwrap();
        let prior_display = fs::read(config.join("display.json")).unwrap();
        Self {
            config,
            wifi,
            prior_display,
        }
    }

    fn assert_kept(&self) {
        for (name, data) in KEPT {
            assert_eq!(fs::read(self.config.join(name)).unwrap(), *data, "{name}");
        }
    }

    fn assert_original(&self, published: bool) {
        self.assert_kept();
        for (name, data) in REMOVED {
            assert_eq!(fs::read(self.config.join(name)).unwrap(), *data, "{name}");
        }
        assert_eq!(
            fs::read(&self.wifi).unwrap(),
            format!("{WIFI_GLOBALS}{NETWORKS}").as_bytes()
        );
        assert_eq!(
            fs::read(self.wifi.with_file_name("wifi.conf")).unwrap(),
            SELECTED.as_bytes()
        );
        assert_eq!(
            fs::read(self.config.join("display.json")).unwrap(),
            self.prior_display
        );
        assert_eq!(self.config.join(MARKER).exists(), published);
    }

    fn assert_journal(&self) {
        let marker = self.config.join(MARKER);
        let bytes = fs::read(&marker).unwrap();
        assert_eq!(
            fs::metadata(marker).unwrap().permissions().mode() & 0o777,
            0o600
        );
        // The entire persistent record consists of the format ID, three
        // counters and their digest. No previous settings or credentials fit.
        let defaults = defaults();
        assert_eq!(bytes.len(), 64);
        assert_eq!(&bytes[..8], b"LAIRRST1");
        assert_eq!(&bytes[8..16], &defaults.pm25.run.to_le_bytes());
        assert_eq!(&bytes[16..24], &defaults.co2_calibration_run.to_le_bytes());
        assert_eq!(&bytes[24..32], &defaults.tvoc_reset_run.to_le_bytes());
        assert_eq!(
            &bytes[32..],
            ring::digest::digest(&ring::digest::SHA256, &bytes[..32]).as_ref()
        );
    }

    fn assert_reset(&self) {
        self.assert_kept();
        for (name, _) in REMOVED {
            assert!(!self.config.join(name).exists(), "{name}");
        }
        assert_eq!(fs::read(&self.wifi).unwrap(), WIFI_GLOBALS.as_bytes());
        assert_eq!(
            fs::read(self.wifi.with_file_name("wifi.conf")).unwrap(),
            b"other=keep\n"
        );
        assert_eq!(
            Preferences::load_station(&self.config, "").unwrap(),
            defaults()
        );
        assert!(!self.config.join(MARKER).exists());
    }

    fn assert_step_applied(&self, label: &str) {
        match label {
            "wifi.conf" => assert_eq!(
                fs::read(self.wifi.with_file_name("wifi.conf")).unwrap(),
                b"other=keep\n"
            ),
            "wpa_supplicant.conf" => {
                assert_eq!(fs::read(&self.wifi).unwrap(), WIFI_GLOBALS.as_bytes())
            }
            "display.json" => assert_eq!(
                Preferences::load_station(&self.config, "").unwrap(),
                defaults()
            ),
            "finished" => self.assert_reset(),
            name => {
                let path = self
                    .config
                    .join(if name == "online" { "ota/online" } else { name });
                assert!(
                    !path.exists(),
                    "{} still exists at checkpoint",
                    path.display()
                );
            }
        }
        self.assert_kept();
    }

    fn recover(&self) -> bool {
        recover(&self.config, Some(&self.wifi)).unwrap()
    }
}

fn interrupt(root: &Path, label: &str, recovering: bool) {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", "app::reset::tests::power::child"])
        .current_dir(root)
        .env(CHECKPOINT, label)
        .env_remove(RECOVERY);
    if recovering {
        command.env(RECOVERY, "1");
    }
    let output = command.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(LOST_POWER),
        "did not reach {label} (recovering={recovering}): {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn child() {
    if env::var_os(CHECKPOINT).is_none() {
        return;
    }
    let root = env::current_dir().unwrap();
    let config = root.join("config");
    let wifi = root.join("radio/wpa_supplicant.conf");
    if env::var_os(RECOVERY).is_some() {
        recover(&config, Some(&wifi)).unwrap();
    } else {
        let defaults = defaults();
        execute(&config, Some(&wifi), &defaults, || {
            defaults.save(&config)?;
            if env::var(CHECKPOINT).is_ok_and(|at| at == "rollback") {
                return Err("simulated display sync failure".into());
            }
            Ok(())
        })
        .unwrap();
    }
    panic!("expected power loss at the selected checkpoint");
}

#[test]
fn process_loss_at_each_reset_step() {
    for label in ["prepared", "published"]
        .into_iter()
        .chain(FILE_STEPS.iter().copied())
    {
        fixture(&format!("power-reset-{label}"), |root| {
            let setup = Setup::new(root);
            interrupt(root, label, false);
            if label == "prepared" {
                setup.assert_original(false);
                assert!(!setup.recover());
                setup.assert_original(false);
                // An unpublished temporary journal must never block a new reset.
                let defaults = defaults();
                execute(&setup.config, Some(&setup.wifi), &defaults, || {
                    defaults.save(&setup.config)
                })
                .unwrap();
            } else {
                if label == "published" {
                    setup.assert_original(true);
                } else {
                    setup.assert_step_applied(label);
                }
                if label == "finished" {
                    assert!(!setup.recover());
                } else {
                    setup.assert_journal();
                    assert!(setup.recover());
                }
            }
            setup.assert_reset();
            assert!(!setup.recover());
            setup.assert_reset();
        });
    }
}

#[test]
fn process_loss_at_each_recovery_step() {
    for label in FILE_STEPS {
        fixture(&format!("power-recover-{label}"), |root| {
            let setup = Setup::new(root);
            interrupt(root, "published", false);
            setup.assert_journal();
            interrupt(root, label, true);
            setup.assert_step_applied(label);
            if *label == "finished" {
                assert!(!setup.recover());
            } else {
                setup.assert_journal();
                assert!(setup.recover());
            }
            setup.assert_reset();
            assert!(!setup.recover());
            setup.assert_reset();
        });
    }
}

#[test]
fn process_loss_during_rollback_preserves_the_reset_intent() {
    fixture("power-rollback", |root| {
        let setup = Setup::new(root);
        interrupt(root, "rollback", false);
        // Even when all original bytes have been restored, the rollback was
        // not committed until the marker itself was durably removed.
        setup.assert_original(true);
        setup.assert_journal();
        assert!(setup.recover());
        setup.assert_reset();
        assert!(!setup.recover());
    });
}
