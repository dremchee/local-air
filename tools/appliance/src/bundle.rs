//! Build, check and size the trial bundle on the computer.
use super::*;

pub(super) fn space_check() -> Result<()> {
    let probe = station().with_file_name("examples").join("appliance-space");
    let hash = sha(&probe)?;
    let tmp = checked("mktemp -d /tmp/air-space.XXXXXX")?;
    check_tmp(&tmp, "/tmp/air-space.")?;
    let result = (|| -> Result<()> {
        push(&[probe], &format!("{tmp}/"))?;
        let report = checked(format!(
            "cd {tmp}\n{}chmod 700 appliance-space\n./appliance-space",
            pin("appliance-space", &hash)
        ))?;
        let mut tokens = report.split_whitespace();
        let mut field = |name: &str| -> Result<u64> {
            Ok(tokens
                .next()
                .and_then(|s| s.strip_prefix(name))
                .context("invalid space report")?
                .parse()?)
        };
        field("free_kib=")?;
        let free = field("free_inodes=")?;
        field("total_inodes=")?;
        ensure!(
            tokens.next().is_none() && free >= 24,
            "insufficient free inodes for staged upgrade: {report}"
        );
        println!("{report}");
        Ok(())
    })();
    let cleanup = checked(format!(
        r###"rm -f {tmp}/appliance-space
rmdir {tmp}"###
    ));
    settle(
        result,
        cleanup,
        &format!("space probe left in {tmp} until reboot"),
    )
}

pub(super) fn contains(data: &[u8], value: &str) -> bool {
    data.windows(value.len()).any(|b| b == value.as_bytes())
}
/// MQTT profile schema compiled into a binary. Builds from before the marker
/// share schema 1.
pub(super) fn profile_schema(data: &[u8]) -> Result<u32> {
    const MARK: &[u8] = b"LOCAL_AIR_MQTT_PROFILE_SCHEMA_";
    let mut found = None;
    for (i, _) in data
        .windows(MARK.len())
        .enumerate()
        .filter(|(_, w)| *w == MARK)
    {
        let rest = &data[i + MARK.len()..];
        let length = rest.iter().take_while(|b| b.is_ascii_digit()).count();
        let n: u32 = std::str::from_utf8(&rest[..length])?
            .parse()
            .context("malformed MQTT profile schema marker")?;
        ensure!(
            found.replace(n).is_none_or(|old| old == n),
            "conflicting MQTT profile schema markers"
        );
    }
    Ok(found.unwrap_or(1))
}
pub(super) struct CheckedRelease<'a> {
    paths: [&'a Path; 3],
    pub hashes: [String; 3],
}

pub(super) fn check_release<'a>(
    station: &'a Path,
    display: &'a Path,
    guard: &'a Path,
) -> Result<CheckedRelease<'a>> {
    check_pair(station, display, guard, [&[], &[]])
}

pub(super) fn check_pair<'a>(
    station: &'a Path,
    display: &'a Path,
    guard: &'a Path,
    markers: [&[&str]; 2],
) -> Result<CheckedRelease<'a>> {
    let script = fs::read(guard)?;
    let cold = contains(&script, "LOCAL_AIR_RTC_FAILED");
    let lock = template("appliance-wifi.sh")?.contains("wifi.lock");
    // Validate and hash the same bytes, keeping only one ARM image in memory.
    let inspect = |file: &Path, flag: &str, required: &[&str]| -> Result<(u32, String)> {
        let data = fs::read(file)?;
        device_paths::check_layout(&data).map_err(anyhow::Error::msg)?;
        ensure!(
            data.starts_with(b"\x7fELF\x01")
                && data.get(18..20) == Some(b"\x28\x00")
                && contains(&data, flag),
            "rebuild ARMv7 release: {}",
            file.display()
        );
        ensure!(
            !lock || contains(&data, "wifi.lock"),
            "rebuild ARMv7 release with shared Wi-Fi lock: {}",
            file.display()
        );
        ensure!(
            !cold
                || (contains(&data, "clock_available")
                    && (file != station || contains(&data, "LOCAL_AIR_RTC_FAILED"))),
            "rebuild ARMv7 release with cold clock support: {}",
            file.display()
        );
        ensure!(
            required.iter().all(|m| contains(&data, m)),
            "incompatible collector and display"
        );
        Ok((profile_schema(&data)?, digest(&data)))
    };
    let (collector_schema, collector_hash) = inspect(station, "--appliance", markers[0])?;
    let (panel_schema, panel_hash) = inspect(display, "--station-panel", markers[1])?;
    ensure!(
        collector_schema == panel_schema,
        "collector and display use different MQTT profile schemas"
    );
    Ok(CheckedRelease {
        paths: [station, display, guard],
        hashes: [collector_hash, panel_hash, digest(&script)],
    })
}
pub(super) fn syntax(path: &Path) -> Result<()> {
    ensure!(
        Command::new("sh").arg("-n").arg(path).status()?.success(),
        "invalid shell syntax: {}",
        path.display()
    );
    Ok(())
}
pub(super) fn generate(
    out: &Path,
    original: &Path,
    station: &Path,
    display: &Path,
    guard: &Path,
) -> Result<Vec<PathBuf>> {
    generate_for(
        out,
        original,
        check_release(station, display, guard)?,
        ORIGINAL,
    )
}
pub(super) fn generate_for(
    out: &Path,
    original: &Path,
    release: CheckedRelease<'_>,
    expected: &str,
) -> Result<Vec<PathBuf>> {
    let stock = String::from_utf8(usb::startup(original)?)?;
    ensure!(
        digest(stock.as_bytes()) == expected,
        "unsupported OEM launcher"
    );
    let [station, display, guard] = release.paths;
    let mut files = vec![
        original.to_owned(),
        station.to_owned(),
        display.to_owned(),
        guard.to_owned(),
    ];
    let manifest = out.join("manifest");
    let (hashes, text) = launch_files(&stock, expected, &release.hashes)?;
    fs::write(&manifest, hashes)?;
    let launcher = out.join("launcher");
    fs::write(&launcher, text)?;
    syntax(&launcher)?;
    syntax(guard)?;
    files.extend([manifest, launcher]);
    Ok(files)
}
pub(super) fn make_switch(
    out: &Path,
    stage: &str,
    old_manifest: &str,
    old_launcher: &str,
) -> Result<PathBuf> {
    let text = template("appliance-upgrade.sh.in")?
        .replace("@STAGE@", stage)
        .replace("@ORIGINAL@", ORIGINAL)
        .replace("@OLD_MANIFEST@", old_manifest)
        .replace("@OLD_LAUNCHER@", old_launcher)
        .replace("@NEW_MANIFEST@", &sha(out.join("manifest"))?)
        .replace("@NEW_LAUNCHER@", &sha(out.join("launcher"))?)
        .replace("@PANEL@", "");
    let hook = out.join("switch");
    fs::write(&hook, text)?;
    syntax(&hook)?;
    Ok(hook)
}
pub(super) fn preflight(space: u64) -> String {
    format!(
        r###"
test ! -L {START}
test "$(sha256sum {START} | awk '{{print $1}}')" = {ORIGINAL}
test "$(sha256sum /data/bin/SnowApp | awk '{{print $1}}')" = 11a35e073b2fb13d459743d0f57c51d21dabcea45d47e2111430dac215fe9598
test "$(sha256sum /data/bin/watchdog.sh | awk '{{print $1}}')" = 07b61bb67ff58a97e0f92de5b8bf0a94ca106e27ba3afa50f322817b8896dad7
test ! -e {BOOT}
test ! -e {ROOT} && test ! -L {ROOT} || exit 1
test ! -e {CONTROL}
test -f /data/etc/serial_flag
test -f /data/etc/adb_flag
test -f /data/etc/arm_passed.txt
test -f {HISTORY}
test ! -L {BASE}
ls -ldn {BASE} | awk '$1=="drwx------" && $3==0 {{ok=1}} END{{exit !ok}}'
grep -q '^/dev/rknand_data /data ext4 rw,' /proc/mounts
grep -qx co2_type=2 /data/etc/setting.ini
test ! -e {MQTT}
test ! -L {MQTT}
grep -Eq '^(Charging|Full)$' /sys/class/power_supply/battery/status
test "$(cat /sys/class/power_supply/battery/capacity)" -ge 50
df -k /data | awk 'NR==2 {{ok=($4>{space})}} END{{exit !ok}}'
"###
    )
}
pub(super) fn size(files: &[PathBuf]) -> Result<u64> {
    files
        .iter()
        .try_fold(0, |sum, p| Ok(sum + fs::metadata(p)?.len()))
}
pub(super) fn prepare(out: &Path, remote: &str) -> Result<Vec<PathBuf>> {
    let original = out.join("original");
    adb(&["pull", remote, path(&original)?])?;
    let guard = out.join("appliance-guard.sh");
    fs::write(&guard, template("appliance-guard.sh")?)?;
    generate(out, &original, &station(), &display(), &guard)
}

pub(super) fn launch_files(
    stock: &str,
    expected: &str,
    images: &[String; 3],
) -> Result<(String, String)> {
    let mut hashes = String::new();
    for (hash, name) in std::iter::once(expected)
        .chain(images.iter().map(String::as_str))
        .zip(FILES)
    {
        hashes.push_str(&format!("{hash}  {name}\n"));
    }
    let text = template("appliance-start.sh.in")?
        .replace("@WIFI@", &template("appliance-wifi.sh")?)
        .replace(
            "@STOCK@",
            stock.strip_prefix("#!/bin/sh\n").unwrap_or(stock),
        )
        .replace("@ORIGINAL@", expected)
        .replace("@MANIFEST@", &digest(hashes.as_bytes()));
    Ok((hashes, text))
}
