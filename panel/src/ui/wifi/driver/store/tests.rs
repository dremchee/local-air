use super::*;
use std::os::unix::fs::PermissionsExt;

// The layout written by the stock firmware with SAVE_CONFIG.
const STOCK: &str = "ctrl_interface=/var/run/wpa_supplicant
disable_scan_offload=1
update_config=1

network={
\tssid=\"Home\"
\tscan_ssid=1
\tpsk=\"password\"
\tkey_mgmt=WPA-PSK
\tpriority=1
\tdisabled=1
}

network={
\tssid=\"Dacha\"
\tscan_ssid=1
\tpsk=\"letmein123\"
\tkey_mgmt=WPA-PSK
\tpairwise=CCMP
}

network={
\tssid=\"Office\"
\tkey_mgmt=WPA-EAP
\teap=PEAP
\tidentity=\"user\"
}
";

fn scratch(label: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/air-wifi-store-{}-{label}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    dir
}

fn uid(dir: &Path) -> u32 {
    fs::metadata(dir).unwrap().uid()
}

fn names(path: &Path) -> Vec<String> {
    profiles(path, uid(path.parent().unwrap()))
        .ok()
        .unwrap()
        .into_iter()
        .map(|p| p.ssid)
        .collect()
}

fn open(ssid: &str) -> Profile {
    Profile::new(ssid.into(), String::new(), Security::Open, false)
        .ok()
        .unwrap()
}

#[test]
fn stock_networks_are_saved_and_the_enabled_one_is_last() {
    let dir = scratch("read");
    let path = dir.join("wpa_supplicant.conf");
    assert!(names(&path).is_empty());
    fs::write(&path, STOCK).unwrap();
    assert_eq!(names(&path), ["Home", "Dacha"]);
    let home = &profiles(&path, uid(&dir)).ok().unwrap()[0];
    let derived = Profile::new("Home".into(), "password".into(), Security::Wpa2, true)
        .ok()
        .unwrap();
    assert!(home == &derived);

    let link = dir.join("link.conf");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(profiles(&link, uid(&dir)).is_err());
    assert!(profiles(&path, uid(&dir) + 1).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn selecting_a_network_keeps_saved_ones_as_fallbacks_and_records_its_name() {
    let dir = scratch("select");
    let path = dir.join("wpa_supplicant.conf");
    fs::write(&path, STOCK).unwrap();
    fs::write(dir.join("wifi.conf"), "ssid=Dacha\nmac=00:11:22:33:44:55\n").unwrap();
    let mut entries = profiles(&path, uid(&dir)).ok().unwrap();
    let home = entries.remove(0);
    entries.push(home);
    assert!(save_if_active(&path, &entries, Some("Home"), || Ok(())).is_ok());

    assert_eq!(names(&path), ["Dacha", "Home"]);
    let text = fs::read_to_string(&path).unwrap();
    // Untouched stock settings and the enterprise network survive.
    assert!(text.starts_with("ctrl_interface=/var/run/wpa_supplicant\ndisable_scan_offload=1\n"));
    assert!(text.contains("\tpsk=\"password\"\n\tkey_mgmt=WPA-PSK\n\tpriority=1\n}"));
    // The supplicant can join Dacha when Home is out of range.
    assert!(text.contains("\tpairwise=CCMP\n}"));
    assert_eq!(text.matches("priority=1").count(), 1);
    // Only networks this driver can use stay enabled.
    assert!(text.contains("\teap=PEAP\n\tidentity=\"user\"\n\tdisabled=1\n}"));
    assert_eq!(
        fs::read_to_string(dir.join("wifi.conf")).unwrap(),
        "ssid=Home\nmac=00:11:22:33:44:55\n"
    );
    assert_eq!(
        fs::metadata(&path).unwrap().mode() & 0o777,
        0o600,
        "keys stay private"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn forget_and_new_password_rewrite_only_that_network() {
    let dir = scratch("forget");
    let path = dir.join("wpa_supplicant.conf");
    fs::write(&path, STOCK).unwrap();
    let entries = profiles(&path, uid(&dir)).ok().unwrap();
    assert!(save_if_active(&path, &entries[1..], None, || Ok(())).is_ok());
    assert_eq!(names(&path), ["Dacha"]);
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("Home"));
    assert!(text.contains("Office"));
    assert!(!fs::exists(dir.join("wifi.conf")).unwrap());

    let changed = Profile::new(
        "Dacha".into(),
        "another-secret".into(),
        Security::Wpa,
        false,
    )
    .ok()
    .unwrap();
    let key = changed.psk.clone().unwrap();
    assert!(save_if_active(
        &path,
        &[changed, open("Café \"1\"")],
        Some("Dacha"),
        || Ok(())
    )
    .is_ok());
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("letmein123"));
    assert!(text.contains(&format!(
        "\tpsk={key}\n\tkey_mgmt=WPA-PSK\n\tproto=WPA\n\tpriority=1\n}}"
    )));
    assert!(text.contains(&format!(
        "\tssid={}\n\tkey_mgmt=NONE\n}}",
        hex("Café \"1\"".as_bytes())
    )));
    assert_eq!(names(&path), ["Café \"1\"", "Dacha"]);

    // A cancelled write leaves the previous configuration and no temporary file.
    let before = fs::read(&path).unwrap();
    assert!(save_if_active(&path, &[], None, || Err(Failure::Unavailable)).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_profiles_move_into_the_configuration_once() {
    let dir = scratch("migrate");
    let path = dir.join("wpa_supplicant.conf");
    let legacy = dir.join("wifi.json");
    fs::write(&path, STOCK).unwrap();
    assert!(migrate(&legacy, &path, uid(&dir)).is_ok());
    assert_eq!(names(&path), ["Home", "Dacha"]);

    save_legacy(&legacy, &[open("Lab"), open("Home")]);
    assert!(migrate(&legacy, &path, uid(&dir)).is_ok());
    assert!(!fs::exists(&legacy).unwrap());
    assert_eq!(names(&path), ["Dacha", "Lab", "Home"]);
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("\tssid=\"Home\"\n\tkey_mgmt=NONE\n\tpriority=1\n}"));

    fs::write(&legacy, "not json").unwrap();
    assert!(migrate(&legacy, &path, uid(&dir)).is_err());
    assert!(fs::exists(&legacy).unwrap());
    fs::remove_dir_all(dir).unwrap();
}

fn save_legacy(path: &Path, entries: &[Profile]) {
    fs::write(path, serde_json::to_vec(entries).unwrap()).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
}
