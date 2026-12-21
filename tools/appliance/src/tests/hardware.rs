//! The installer and the boot guard check the CO₂ driver in shell, before the
//! collector runs. All three must accept exactly the same boards.
use super::*;
use device_paths::vendor::{Co2, I2C_BUS, SCD30_ATTRS};

#[test]
fn shell_checks_accept_the_same_co2_boards_as_the_collector() -> Result<()> {
    let guard = template("appliance-guard.sh")?;
    let start = guard.find("co2=$(grep").context("missing selector")?;
    let rest = &guard[start..];
    let end = rest.find("\n}\n").context("missing co2_ready")? + 3;
    let guard = format!("{}co2_ready", &rest[..end]);

    let mut drivers: Vec<(String, Vec<&str>, &str)> = vec![
        ("absent".into(), vec![], ""),
        ("complete".into(), SCD30_ATTRS.to_vec(), "co2_scd30"),
        ("other driver".into(), SCD30_ATTRS.to_vec(), "another"),
        ("directory only".into(), vec![], "co2_scd30"),
    ];
    for missing in SCD30_ATTRS {
        let left = SCD30_ATTRS.into_iter().filter(|a| *a != missing).collect();
        drivers.push((format!("without {missing}"), left, "co2_scd30"));
    }
    let mut accepted = Vec::new();
    for (label, attrs, name) in &drivers {
        // An attribute that exists only as a link must be refused as well.
        for link in [None, Some("scd30_co2")] {
            let dir = tempfile::tempdir()?;
            let root = dir.path();
            let driver = Co2::driver(&root.join("bus"));
            fs::create_dir_all(&driver)?;
            fs::write(root.join("ttyS0"), "")?;
            if !name.is_empty() {
                fs::write(driver.join("name"), format!("{name}\n"))?;
            }
            for attr in attrs {
                if link == Some(*attr) {
                    symlink("name", driver.join(attr))?;
                } else {
                    fs::write(driver.join(attr), "")?;
                }
            }
            for ini in [
                "[sensors]\nco2_type=1\n",
                "[sensors]\nco2_type=2\n",
                "co2_type=3\n",
                "co2_type=1\nco2_type=1\n",
                "co2_type=1\nco2_type=2\n",
                "",
            ] {
                fs::write(root.join("setting.ini"), ini)?;
                let kind = Co2::from_settings(ini).filter(|k| k.check_driver(&driver).is_ok());
                if let Some(kind) = kind {
                    accepted.push((label.clone(), link, kind));
                }
                for (check, script) in [("installer", CO2_CHECK), ("guard", guard.as_str())] {
                    let script = script
                        .replace("/data/etc/setting.ini", "./setting.ini")
                        .replace(I2C_BUS, "./bus")
                        .replace("test -c /dev/ttyS0", "test -f ./ttyS0");
                    assert!(!script.contains("/sys/") && !script.contains("/dev/"));
                    for shell in shells() {
                        let out = cmd(shell, root).args(["-euc", &script]).output()?;
                        assert_eq!(
                            out.status.success(),
                            kind.is_some(),
                            "{check} in {shell}: {label}, link {link:?}, {ini:?}: {}",
                            String::from_utf8_lossy(&out.stderr)
                        );
                    }
                }
            }
        }
    }
    // The comparison is not vacuous: both sensors have an accepted board.
    let has = |label: &str, kind| accepted.contains(&(label.to_owned(), None, kind));
    assert!(has("complete", Co2::Scd30) && has("absent", Co2::S8));
    assert!(!has("complete", Co2::S8));
    Ok(())
}
