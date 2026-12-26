//! Read the running pair: session, status, live samples and the verification report.
use super::*;
use device_paths::Programs;

pub fn session() -> Result<String> {
    let work = checked(format!("cat {CONTROL}/session"))?;
    check_tmp(&work, "/tmp/air-station.").context("invalid appliance session")?;
    Ok(work)
}
pub(super) fn status() -> Result<()> {
    let boot = releases::boot_status();
    println!(
        "{}",
        checked(format!(
            r###"
{boot}
# The intended boot release may differ from both the base and the live RAM slot.
if test -n "$next_manifest" && test -f "$next_manifest" && test ! -L "$next_manifest"; then
    awk 'NF==2 && length($1)==64 && $1~/^[0-9a-f]+$/ {{
        if ($2=="air-display") {{panel=$1; panels++}}
        if ($2=="air-service" || $2=="local-air") {{station=$1; stations++}}
    }} END {{
        if (panels==1 && stations==1)
            print "next-panel=" substr(panel,1,8), "next-station=" substr(station,1,8)
    }}' "$next_manifest"
fi
if test -f {ROOT}/keep; then echo keep=yes; else echo keep=no; fi
if test -e {CONTROL}/recovery; then echo session=recovery
elif test -e {CONTROL}/returned; then echo session=returned
elif test -e {CONTROL}/ready; then echo session=ready
elif test -d {CONTROL}; then echo session=starting
else echo session=inactive; fi
"###
        ))?
    );
    if checked(format!(
        "if test -f {CONTROL}/ready && test ! -f {CONTROL}/result && test ! -e {CONTROL}/recovery && test ! -e {CONTROL}/returned; then echo RUN; fi"
    ))? == "RUN"
    {
        let work = session()?;
        println!(
            "{}",
            checked(format!(
                r###"
cd {work}
test ! -L pair.health && test ! -L panel.health || exit 1
if report=$(cat pair.health panel.health 2>/dev/null) && test -f pair.health; then
    printf '%s\n' "$report"
    if test -f panel.version && test ! -L panel.version && test -f {ROOT}/manifest; then
        # Report the confirmed slot and declared build IDs, as on the LCD.
        # Full on-disk verification remains a separate operation.
        awk -v slots={ROOT}/panels '
          FILENAME=="/proc/mounts" && $2==slots && $3=="tmpfs" {{ram=1}}
          FILENAME=="panel.version" {{panel=$1}}
          length($1)==64 && $1~/^[0-9a-f]+$/ {{
            if ($2=="air-service" || $2=="local-air") station=$1
            if ($2=="air-display") base=$1
          }}
          END {{
            slot=(panel=="base" ? "base" : (ram ? "ram" : "trial"))
            if (panel=="base") panel=base
            if (station && length(panel)==64 && panel~/^[0-9a-f]+$/)
                print "air-display=" substr(panel,1,8), "air-service=" substr(station,1,8), "slot=" slot
          }}' /proc/mounts {ROOT}/manifest panel.version
    fi
elif test ! -e pair.health; then
    echo pair=pending
else
    exit 1
fi
"###
            ))?
        );
    }
    Ok(())
}
pub fn panel_version(work: &str) -> Result<String> {
    let version = checked(format!(
        "if test -f {work}/panel.version; then cat {work}/panel.version; fi"
    ))?;
    ensure!(
        version.is_empty() || version == "base" || valid_digest(&version),
        "invalid active display version"
    );
    Ok(version)
}
// Select only a known pair. Never interpolate a filename supplied over ADB.
pub(super) fn installed_programs() -> Result<Programs> {
    match checked(format!(
        r#"
cd {ROOT}
if test -f air-service && test -f air-display; then echo current
elif test -f local-air && test -f air-display; then echo previous
fi
"#
    ))?
    .as_str()
    {
        "current" => Ok(Programs::CURRENT),
        "previous" => Ok(Programs::V025),
        _ => bail!("incomplete installed pair"),
    }
}

pub fn panel_path(version: &str) -> Result<String> {
    let base = version.is_empty() || version == "base";
    ensure!(base || valid_digest(version), "invalid panel digest");
    let display = Programs::CURRENT.display;
    Ok(if base {
        format!("{ROOT}/{display}")
    } else {
        format!("{ROOT}/panels/{version}/{display}")
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct Sample {
    pub pids: [u32; 3],
    pub cycle: u64,
    pub displayed: u64,
}
pub(super) fn parse_sample(report: &str) -> Result<Sample> {
    let mut lines = report.lines();
    let parse = |v: &str| -> Result<u64> {
        ensure!(
            !v.is_empty() && !v.starts_with('0') && v.bytes().all(|c| c.is_ascii_digit()),
            "invalid progress report"
        );
        Ok(v.parse()?)
    };
    let mut fields = lines.next().context("missing process report")?.split(' ');
    let mut pids = [0; 3];
    for pid in &mut pids {
        *pid = parse(fields.next().context("missing pid")?)?.try_into()?;
    }
    ensure!(fields.next().is_none(), "unexpected process report");
    let (cycle, shown) = lines
        .next()
        .and_then(|s| s.strip_prefix("cycle="))
        .and_then(|s| s.split_once(" displayed="))
        .context("missing station progress")?;
    ensure!(lines.next().is_none(), "unexpected process report");
    Ok(Sample {
        pids,
        cycle: parse(cycle)?,
        displayed: parse(shown)?,
    })
}
pub fn live_sample(work: &str) -> Result<Sample> {
    let display = panel_path(&panel_version(work)?)?;
    parse_sample(&checked(sample_script(
        work,
        &display,
        installed_programs()?,
    ))?)
}
pub(super) fn sample_script(work: &str, display: &str, names: Programs) -> String {
    let service = names.service;
    let base_panel = names.display;
    format!(
        r###"
cd {ROOT}
test ! -e {CONTROL}/result
test ! -e {CONTROL}/returned
test -s {CONTROL}/ready
test ! -e {work}/return.request
test ! -e {work}/station.stop
test ! -e {work}/panel.stop
for name in SnowApp watchdog.sh miio_client miio_helper \
    miio.sh miio_client_helper_nomqtt.sh miio_client_hel miio_recv_line miio_send_line; do
    if pidof "$name" >/dev/null; then exit 1; fi
done
panel=$(pidof {base_panel})
test "$(readlink /proc/$panel/exe)" = {display}
parent=$(awk '{{print $4}}' /proc/$panel/stat)
test "$(readlink /proc/$parent/exe)" = {ROOT}/{service}
worker=
for pid in $(pidof {service}); do
    test "$pid" = "$parent" && continue
    test -z "$worker"
    test "$(awk '{{print $4}}' /proc/$pid/stat)" = "$parent"
    test "$(readlink /proc/$pid/exe)" = {ROOT}/{service}
    worker=$pid
done
test -n "$worker"
for pid in "$parent" "$panel" "$worker"; do
    test "$(readlink /proc/$pid/cwd)" = {work}
done
owns() {{
    for fd in /proc/"$1"/fd/*; do
        if test "$(readlink "$fd")" = "$2"; then return 0; fi
    done
    return 1
}}
case "$(grep '^co2_type=' /data/etc/setting.ini)" in
co2_type=2) owns "$worker" /dev/ttyS0;;
co2_type=1) owns "$worker" /sys/devices/2005e000.i2c/i2c-3/3-0061/scd30_co2;;
*) exit 1;;
esac
owns "$panel" /dev/input/event0
owns "$panel" /dev/input/event1
owns "$panel" /dev/dri/card0
{ROOT}/{base_panel} --scanout | grep -Eq '^mode=Some\(\(720, 720\)\) framebuffer=Some'
echo "$parent $worker $panel"
cat {work}/pair.health
"###
    )
}
pub fn mqtt_status(health: &Value) -> &'static str {
    if health["mqtt_profile_error"] == true {
        "profile error"
    } else if health["mqtt_profile_pending"] == true {
        "applying"
    } else if health["mqtt_source"] == "unavailable" {
        "unavailable"
    } else if health.get("mqtt") == Some(&Value::Null) {
        "off"
    } else {
        match health["mqtt"]["connected"].as_bool() {
            Some(true) => "connected",
            Some(false) => "disconnected",
            None => "unknown",
        }
    }
}
pub(super) fn get(route: &str) -> Result<Value> {
    Ok(serde_json::from_str(&checked(format!(
        "curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/{route}"
    ))?)?)
}
pub fn verify() -> Result<String> {
    verify_for(ORIGINAL)
}
/// Checks an installation over either startup script that Local Air installs on.
pub(super) fn verify_installed() -> Result<String> {
    let output = checked(format!("sha256sum {ROOT}/original"))?;
    verify_for(known_original(&output)?)
}
fn known_original(output: &str) -> Result<&'static str> {
    let found = output.split_whitespace().next().unwrap_or_default();
    [ORIGINAL, usb::STOCK]
        .into_iter()
        .find(|known| *known == found)
        .context("unknown saved startup script")
}
pub(super) fn verify_for(expected: &str) -> Result<String> {
    let work = session()?;
    let first = live_sample(&work)?;
    let version = panel_version(&work)?;
    if !version.is_empty() && version != "base" {
        ensure!(
            checked(format!("sha256sum {}", panel_path(&version)?))?
                .split_whitespace()
                .next()
                == Some(version.as_str()),
            "active display checksum mismatch"
        )
    }
    ensure!(
        checked(format!(
            r###"cd {ROOT}
sha256sum -c manifest
test "$(sha256sum original | awk '{{print $1}}')" = {expected}"###
        ))?
        .matches(": OK")
        .count()
            == 4,
        "invalid application manifest"
    );
    sleep(Duration::from_secs(7));
    let last = live_sample(&work)?;
    ensure!(
        first.pids == last.pids
            && last.cycle > first.cycle
            && last.displayed > first.displayed
            && last.displayed >= 20,
        "process changed or sampling/display stalled"
    );
    let health = get("health")?;
    let state = get("v1/state")?;
    ensure!(
        health["simulated"] == false
            && state["simulated"] == false
            && state["source"] == "direct"
            && health["polls"]
                .as_u64()
                .is_some_and(|n| (last.cycle..=last.cycle.saturating_add(4)).contains(&n)),
        "unexpected loopback source"
    );
    ensure!(
        state["clock_available"] != false,
        "station running without a date, cannot verify history yet"
    );
    let sensors = state["sensors"].as_object().context("missing sensors")?;
    let co2 = &state["sensors"]["co2"];
    ensure!(
        co2["status"] == "collecting" && co2["value"].is_number(),
        "no fresh CO2 reading"
    );
    for (window, n) in [("24h", 96), ("30d", 30)] {
        let series = get(&format!("v1/history/{window}"))?;
        ensure!(
            series["simulated"] == false
                && series["window"] == window
                && sensors.keys().all(|k| series["sensors"][k]
                    .as_array()
                    .is_some_and(|v| v.len() == n)),
            "invalid history window"
        );
    }
    let service = installed_programs()?.service;
    let history: Value =
        serde_json::from_str(&checked(format!("{ROOT}/{service} --device-history"))?)?;
    ensure!(history["integrity"] == "ok", "invalid archive");
    println!(
        "PASS independent station, LCD, touch and history {} {} {}",
        last.cycle, last.displayed, history["quarters"]
    );
    let statuses: serde_json::Map<_, _> = sensors
        .iter()
        .map(|(k, v)| (k.clone(), v["status"].clone()))
        .collect();
    println!("Sensors {}", Value::Object(statuses));
    let wifi: Value = serde_json::from_str(&checked(format!("{ROOT}/{service} --wifi-status"))?)?;
    println!("Wi-Fi {wifi}\nMQTT {}", mqtt_status(&health));
    Ok(work)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_accepts_both_known_startup_scripts() -> Result<()> {
        for known in [ORIGINAL, usb::STOCK] {
            assert_eq!(known_original(&format!("{known}  original"))?, known);
        }
        for unknown in [String::new(), format!("{}  original", "0".repeat(64))] {
            assert!(known_original(&unknown).is_err());
        }
        Ok(())
    }
}
