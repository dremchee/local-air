use super::*;
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};

struct Fixture(Store, Ed25519KeyPair);
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(self.0.dir.parent().unwrap()).unwrap();
    }
}
fn fixture() -> Fixture {
    fixture_for(device_paths::Programs::CURRENT)
}

fn fixture_for(programs: device_paths::Programs) -> Fixture {
    let pk = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
    let pair = Ed25519KeyPair::from_pkcs8(pk.as_ref()).unwrap();
    let root = std::env::temp_dir().join(hex(&crate::random::<16>().unwrap()));
    let base = root.join("appliance");
    let dir = root.join("ota");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&dir).unwrap();
    fs::create_dir(&base).unwrap();
    let hash = sha(b"OEM");
    let manifest = format!(
        "{hash}  original\n{hash}  {}\n{hash}  {}\n{hash}  appliance-guard.sh\n",
        programs.service, programs.display
    );
    let active = sha(manifest.as_bytes());
    for name in [
        "original",
        "appliance-guard.sh",
        programs.service,
        programs.display,
    ] {
        fs::write(base.join(name), b"OEM").unwrap();
    }
    fs::write(base.join("manifest"), manifest).unwrap();
    fs::write(
        base.join("launcher"),
        format!(r#"test "$(checksum "$root/manifest")" = {active} &&"#),
    )
    .unwrap();
    fs::write(dir.join("active"), format!("{active}\n")).unwrap();
    Fixture(
        Store {
            programs,
            dir,
            base,
            key: pair.public_key().as_ref().try_into().unwrap(),
        },
        pair,
    )
}
fn pack(key: &Ed25519KeyPair, sequence: u32) -> Vec<u8> {
    let mut elf = vec![0; 32768];
    elf[..6].copy_from_slice(b"\x7fELF\x01\x01");
    elf[18] = 40;
    let image = || Image {
        bytes: elf.len(),
        sha256: sha(&elf),
    };
    let release = Release {
        target: package::TARGET.into(),
        layout: device_paths::LAYOUT.into(),
        sequence,
        version: "1.2.3".into(),
        notes: "Изменения".into(),
        station: image(),
        panel: image(),
    };
    let json = serde_json::to_vec(&release).unwrap();
    let mut data = package::MAGIC.to_vec();
    data.extend((json.len() as u32).to_be_bytes());
    data.extend(json);
    let sig = key.sign(&data);
    data.extend(sig.as_ref());
    data.extend(&elf);
    data.extend(elf);
    data
}
#[test]
fn ota_preserves_the_installed_dispatchers_filenames() {
    let f = fixture_for(device_paths::Programs::V025);
    let s = &f.0;
    let data = pack(&f.1, 17);
    s.upload(&mut data.as_slice(), data.len()).unwrap();
    s.install(&s.review(17).unwrap(), || true).unwrap();
    let ready = s.dir.join("ready");
    let manifest = text(&ready.join("manifest")).unwrap();
    for program in ["local-air", "air-display"] {
        let hash = sha(&fs::read(ready.join(program)).unwrap());
        assert!(manifest.contains(&format!("{hash}  {program}\n")));
    }
}

#[test]
fn streamed_pair_is_inactive_until_verified_and_approved() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    let status = s.upload(&mut data.as_slice(), data.len()).unwrap();
    assert_eq!(status["state"], "ready");
    assert_eq!(status["version"], "1.2.3");
    assert!(s.review(16).is_err());
    let release = s.review(17).unwrap();
    assert!(s.install(&release, || false).is_err());
    assert!(!s.dir.join("install").exists());
    s.install(&release, || true).unwrap();
    assert_eq!(text(&s.dir.join("install")).unwrap(), "17\n");
    let candidate = sha(&fs::read(s.dir.join("ready/manifest")).unwrap());
    assert_eq!(
        text(&s.dir.join("candidate")).unwrap(),
        format!("{candidate}\n")
    );
    assert!(text(&s.dir.join("ready/launcher"))
        .unwrap()
        .contains(&candidate));
    assert_eq!(text(&s.base.join("air-service")).unwrap(), "OEM");
    assert_eq!(s.status().unwrap()["state"], "pending");
    assert!(s.upload(&mut data.as_slice(), data.len()).is_err());
    fs::rename(s.dir.join("install"), s.dir.join("trial")).unwrap();
    assert_eq!(s.status().unwrap()["state"], "trial");
    fs::write(s.dir.join("result"), "rolled_back 17\n").unwrap();
    fs::remove_file(s.dir.join("trial")).unwrap();
    assert_eq!(s.status().unwrap()["state"], "rollback");
    assert!(s.upload(&mut data.as_slice(), data.len()).is_err());
}
#[test]
fn same_sequence_does_not_authorize_a_different_package() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    s.upload(&mut data.as_slice(), data.len()).unwrap();
    let mut reviewed = s.review(17).unwrap();
    reviewed.panel.sha256 = sha(b"different screen");
    assert!(s.install(&reviewed, || true).is_err());
    assert!(!s.dir.join("candidate").exists());
    assert!(!s.dir.join("install").exists());
}
#[test]
fn rejects_modified_or_truncated_upload_and_staged_corruption() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 1);
    for i in [0, 11, 12, data.len() - 1] {
        let mut bad = data.clone();
        bad[i] ^= 1;
        assert!(s.upload(&mut bad.as_slice(), bad.len()).is_err());
    }
    assert!(s.upload(&mut &data[..data.len() - 1], data.len()).is_err());
    assert!(s.upload(&mut data.as_slice(), data.len() + 1).is_err());
    let other = pack(&fixture().1, 1);
    assert!(s.upload(&mut other.as_slice(), other.len()).is_err());
    assert!(!s.dir.join("ready").exists());
    assert!(!s.dir.join("incoming").exists());
    s.upload(&mut data.as_slice(), data.len()).unwrap();
    let release = s.review(1).unwrap();
    fs::write(s.dir.join("ready/air-service"), vec![0; 32768]).unwrap();
    assert!(s.install(&release, || true).is_err());
    assert!(!s.dir.join("install").exists());
}
#[test]
fn online_check_reads_only_the_header_and_download_requires_the_same_release() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    let mut invalid = data.clone();
    invalid[12] ^= 1;
    assert!(s.fetch(&mut invalid.as_slice(), None).is_err());
    assert!(s.fetch(&mut &data[..24], None).is_err());
    let mut input = data.as_slice();
    let Fetched::Available(offer) = s.fetch(&mut input, None).unwrap() else {
        panic!()
    };
    assert_eq!(offer.notes, "Изменения");
    assert_eq!(input.len(), 65536);
    assert!(!s.dir.join("incoming").exists());
    assert!(!s.dir.join("ready").exists());
    assert!(!s.dir.join("signed").exists());
    let mut changed = offer.clone();
    changed.notes.clear();
    assert!(s.fetch(&mut data.as_slice(), Some(&changed)).is_err());
    let newer = pack(&f.1, 18);
    assert!(s.fetch(&mut newer.as_slice(), Some(&offer)).is_err());
    assert!(!s.dir.join("ready").exists());
    assert_eq!(
        s.fetch(&mut data.as_slice(), Some(&offer)).unwrap(),
        Fetched::Downloaded(17)
    );
    assert_eq!(s.status().unwrap()["state"], "ready");
    // The same release again reads only the header.
    let mut input = data.as_slice();
    assert_eq!(s.fetch(&mut input, None).unwrap(), Fetched::Staged(17));
    assert!(input.len() > 60000);
    // An older one never replaces the staged release.
    let older = pack(&f.1, 16);
    assert_eq!(
        s.fetch(&mut older.as_slice(), None).unwrap(),
        Fetched::Staged(16)
    );
    assert_eq!(s.review(17).unwrap().sequence, 17);
    fs::write(s.dir.join("result"), "installed 17\n").unwrap();
    assert_eq!(
        s.fetch(&mut data.as_slice(), None).unwrap(),
        Fetched::Current(17)
    );
    let Fetched::Available(offer) = s.fetch(&mut newer.as_slice(), None).unwrap() else {
        panic!()
    };
    assert_eq!(
        s.fetch(&mut newer.as_slice(), Some(&offer)).unwrap(),
        Fetched::Downloaded(18)
    );
}

#[test]
fn online_fetch_rejects_trailing_bytes_and_keeps_the_staged_release() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    s.upload(&mut data.as_slice(), data.len()).unwrap();
    let mut longer = pack(&f.1, 18);
    longer.push(0);
    let Fetched::Available(offer) = s.fetch(&mut longer.as_slice(), None).unwrap() else {
        panic!()
    };
    assert!(s.fetch(&mut longer.as_slice(), Some(&offer)).is_err());
    assert!(!s.dir.join("incoming").exists());
    assert_eq!(s.review(17).unwrap().sequence, 17);
}

#[test]
fn online_switch_is_a_marker_file() {
    let f = fixture();
    let s = &f.0;
    assert!(!s.online());
    s.set_online(true).unwrap();
    s.set_online(true).unwrap();
    assert!(s.online());
    s.set_online(false).unwrap();
    assert!(!s.online() && !s.dir.join("online").exists());
}

#[test]
fn signed_header_already_matches_usb_installation() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    let (release, header) = package::read(&mut data.as_slice(), &s.key).unwrap();
    let manifest = text(&s.base.join("manifest"))
        .unwrap()
        .replace(
            &format!("{}  air-service", sha(b"OEM")),
            &format!("{}  air-service", release.station.sha256),
        )
        .replace(
            &format!("{}  air-display", sha(b"OEM")),
            &format!("{}  air-display", release.panel.sha256),
        );
    fs::write(s.dir.join("active"), sha(manifest.as_bytes())).unwrap();
    fs::write(s.base.join("manifest"), manifest).unwrap();
    assert_eq!(
        s.fetch(&mut header.as_slice(), None).unwrap(),
        Fetched::Current(17)
    );
    assert!(!s.dir.join("ready").exists());
}

#[test]
fn webusb_updates_only_the_boot_check_across_successive_releases() {
    let f = fixture();
    let s = &f.0;
    let active = text(&s.dir.join("active")).unwrap();
    let active = active.trim();
    let pin = |hash: &str| format!(r#"        test "$(checksum "$root/manifest")" = {hash} &&"#);
    let embedded = format!("echo {active}\ntest {active}\necho {active}\ntest {active}\n");
    let launcher = format!("{}\n{embedded}", pin(active));
    fs::write(s.base.join("launcher"), &launcher).unwrap();
    let data = pack(&f.1, 17);
    let Fetched::Available(offer) = s.fetch(&mut data.as_slice(), None).unwrap() else {
        panic!()
    };
    s.fetch(&mut data.as_slice(), Some(&offer)).unwrap();
    s.install(&offer, || true).unwrap();
    let candidate = text(&s.dir.join("candidate")).unwrap();
    let staged = text(&s.dir.join("ready/launcher")).unwrap();
    assert_eq!(staged, format!("{}\n{embedded}", pin(candidate.trim())));
    assert_eq!(
        update_launcher(&staged, candidate.trim(), active).unwrap(),
        launcher
    );
    assert!(update_launcher(&embedded, active, "next").is_err());
    assert!(update_launcher(&launcher.repeat(2), active, "next").is_err());
    assert!(update_launcher(&staged, active, "next").is_err());
    assert!(update_launcher(&launcher, active, active).is_err());
}

#[test]
fn an_attempt_keeps_one_outcome_and_blocks_every_other_change() {
    let f = fixture();
    let s = &f.0;
    let stage = || s.snapshot().unwrap();
    assert_eq!(stage(), (Stage::Idle, 0, None));
    let data = pack(&f.1, 17);
    let newer = pack(&f.1, 18);
    s.upload(&mut data.as_slice(), data.len()).unwrap();
    let release = s.review(17).unwrap();
    assert_eq!(stage(), (Stage::Ready, 17, Some(release.clone())));

    // The power can go away between the candidate and the request.
    assert!(s.install(&release, || false).is_err());
    assert_eq!(stage().0, Stage::Ready);
    s.install(&release, || true).unwrap();
    let files =
        || ["install", "trial", "candidate", "signed"].map(|name| fs::read(s.dir.join(name)).ok());
    for expected in [Stage::Pending, Stage::Trial] {
        let before = files();
        assert_eq!(stage(), (expected, 17, Some(release.clone())));
        assert!(s.review(17).is_err());
        assert!(s.install(&release, || true).is_err());
        assert!(s.upload(&mut newer.as_slice(), newer.len()).is_err());
        assert!(s.fetch(&mut newer.as_slice(), None).is_err());
        assert_eq!(files(), before);
        if expected == Stage::Pending {
            fs::rename(s.dir.join("install"), s.dir.join("trial")).unwrap();
        }
    }

    // The manager records the result before it removes the marker.
    fs::write(s.dir.join("result"), "installed 17\n").unwrap();
    assert_eq!(stage().0, Stage::Trial);
    fs::remove_file(s.dir.join("trial")).unwrap();
    fs::remove_dir_all(s.dir.join("ready")).unwrap();
    assert_eq!(stage(), (Stage::Installed, 17, Some(release.clone())));
    assert!(s.install(&release, || true).is_err());
    assert!(s.upload(&mut data.as_slice(), data.len()).is_err());
    s.upload(&mut newer.as_slice(), newer.len()).unwrap();
    assert_eq!(stage().0, Stage::Ready);
}

#[test]
fn an_interrupted_upload_is_removed_before_space_is_counted() {
    let f = fixture();
    let s = &f.0;
    let data = pack(&f.1, 17);
    let (release, header) = package::read(&mut data.as_slice(), &s.key).unwrap();
    let staging = s.dir.join("incoming");
    fs::create_dir(&staging).unwrap();
    fs::write(staging.join("leftover"), b"half an image").unwrap();
    // No disk holds this, so the upload stops at the space check.
    let error = s
        .receive(&release, &header, &mut io::empty(), usize::MAX / 2)
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    assert!(!staging.exists());
}

#[test]
fn only_an_update_of_the_running_manager_refuses_a_backup() {
    let f = fixture();
    let ota = &f.0.dir;
    let start = ota.parent().unwrap().join("start.sh");
    fs::write(&start, "launcher").unwrap();
    assert!(!pending(ota, &start).unwrap());
    // A rollback during a trial, then a new USB installation.
    fs::write(ota.join("dispatcher"), "dispatcher").unwrap();
    fs::write(ota.join("trial"), "17\n").unwrap();
    assert!(!pending(ota, &start).unwrap());

    fs::remove_file(&start).unwrap();
    assert!(pending(ota, &start).is_err());
    fs::hard_link(ota.join("dispatcher"), &start).unwrap();
    assert!(pending(ota, &start).unwrap());
    fs::rename(ota.join("trial"), ota.join("install")).unwrap();
    assert!(pending(ota, &start).unwrap());
    fs::remove_file(ota.join("install")).unwrap();
    assert!(!pending(ota, &start).unwrap());
}

#[test]
fn only_partial_copies_are_dropped_at_the_start() {
    let f = fixture();
    let ota = &f.0.dir;
    for name in ["incoming", ".usb-next", "ready", "previous"] {
        fs::create_dir(ota.join(name)).unwrap();
        fs::write(ota.join(name).join("air-display"), "part").unwrap();
    }
    drop_partial(ota).unwrap();
    drop_partial(ota).unwrap();
    assert!(!ota.join("incoming").exists() && !ota.join(".usb-next").exists());
    assert!(ota.join("ready/air-display").exists());
    assert!(ota.join("previous/air-display").exists());
}
