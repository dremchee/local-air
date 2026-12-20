//! Emit a deterministic plan for signing with a specific ARM pair. No device or
//! OEM data at build time. The browser supplies the verified OEM script locally.
use super::*;
use serde_json::json;

fn variant(expected: &str, hashes: &[String; 3], key: Option<&[u8]>) -> Result<Value> {
    let (manifest, launcher) = launch_files("@STOCK@", expected, hashes)?;
    let checks = file_checks(
        [
            expected,
            &hashes[0],
            &hashes[1],
            &hashes[2],
            &digest(manifest.as_bytes()),
            "@LAUNCHER@",
        ]
        .into_iter(),
    );
    let history = history_check();
    let data = data_check(&history);
    // Browser installs never move an unknown existing installation aside.
    let fresh =
        format!("test ! -e {ROOT}\ntest ! -L {ROOT}\ntest ! -L {BASE}/.usb-previous\n{data}");
    let ready_new = ready(expected, "@SPACE@");
    let ready_same = ready(expected, RESERVE);
    let verify = format!("cd {ROOT}\n{checks}");
    let unused = format!("test ! -e keep\ntest ! -L keep\n{history}");
    // Signed OTA right after keep, in the same running session.
    let ota = match key {
        Some(key) => {
            let [dispatcher, watch, bootstrap, commit] =
                crate::ota::browser(key, expected, &digest(manifest.as_bytes()))?;
            json!({"dispatcher":dispatcher, "watch":watch, "bootstrap":bootstrap, "commit":commit})
        }
        None => Value::Null,
    };
    // Only the known OEM pair can be described as factory firmware.
    let restore = if expected == STOCK {
        Some(format!(
            "cd @WORK@\ntest ! -e {ROOT}/keep\n{}",
            template("restore-stock.sh")?
        ))
    } else {
        None
    };
    Ok(json!({
        "ota":ota,
        "restore":restore,
        "restart":format!(r#"
test -x /sbin/reboot
test {ROOT}/launcher -ef {START}
test ! -e {ROOT}/keep
test ! -e {CONTROL}
sync
# Detach from the ADB terminal so the browser receives its acknowledgement.
trap '' HUP
(sleep 3 && test {ROOT}/launcher -ef {START} && test ! -e {CONTROL} && /sbin/reboot) </dev/null >/dev/null 2>&1 &
"#),
        "restartKept":format!(r#"
test {BASE}/ota/dispatcher -ef {START}
test -f {ROOT}/keep
test "$(cat {CONTROL}/session)" = @WORK@
test -s {CONTROL}/ready
cd @WORK@
test -s shutdown.token
test ! -e shutdown.request
test ! -e return.request
test ! -e usb.restart
test ! -L usb.restart
: >usb.restart
"#),
        "original":expected, "manifest":manifest, "launcher":launcher,
        "fresh":format!("{ready_new}\n{fresh}\ntest ! -e {BASE}/.usb-previous\n"),
        "reuse":format!("{ready_same}\n{verify}\n{unused}\n{data}"),
        "verify":verify, "temporary":format!("cd @TMP@\n{checks}"),
        "publish":publish(&ready_new,&fresh,"@TMP@",&checks),
        "arm":arm(expected,&checks,&history),
        "activate":activate("@WORK@",&checks),
    }))
}

/// `key` is the raw 32-byte release public key. With it the plan also enables
/// signed OTA updates after keep.
pub fn prepare_web(out: &Path, key: Option<&[u8]>) -> Result<()> {
    let guard = out.join("appliance-guard.sh");
    fs::write(&guard, template("appliance-guard.sh")?)?;
    let station = out.join("air-service");
    let panel = out.join("air-display");
    // Never advertise early-board support with stale ARM artifacts.
    let pair = check_pair(
        &station,
        &panel,
        &guard,
        [&["scd30_triggle_measure"], &["Sensirion SCD30"]],
    )?;
    let assets = pair
        .hashes
        .iter()
        .zip([&station, &panel, &guard])
        .map(|(hash, path)| {
            Ok(
                json!({"name":path.file_name().unwrap().to_str().unwrap(), "hash":hash,
            "size":fs::metadata(path)?.len()}),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let plan = json!({
        "version":env!("CARGO_PKG_VERSION"), "assets":assets, "reserve":RESERVE,
        "variants":{(FACTORY_APP):variant(STOCK,&pair.hashes,key)?,(DASHBOARD_APP):variant(ORIGINAL,&pair.hashes,key)?},
        "key":key.map(|k| k.iter().map(|b| format!("{b:02x}")).collect::<String>()),
        "co2_types":[1,2], "co2":"grep '^co2_type=' /data/etc/setting.ini",
        "hardware":hardware(),
        "state":format!(r#"
test ! -L {CONTROL}
test ! -L {ROOT}/keep
if test -e {ROOT}/keep; then
    test {ROOT}/launcher -ef {START} || test {BASE}/ota/dispatcher -ef {START}
    echo kept
elif test -e {CONTROL}; then
    test -s {CONTROL}/ready
    test ! -e {CONTROL}/returned
    test ! -e {CONTROL}/result
    cmp -s {ROOT}/original {START}
    cat {CONTROL}/session
elif test {ROOT}/launcher -ef {START}; then echo armed
elif test -d {ROOT}; then echo reuse
else echo fresh; fi
"#),
        "ram":ram_check("@KIB@"),
        "allocate":"mktemp -d /tmp/air-usb.XXXXXX",
        "cleanup":format!("cd @TMP@\nrm -f {}\nrmdir @TMP@",FILES.join(" ")),
        "ota_cleanup":"cd @TMP@\nrm -f dispatcher watch public.key\nrmdir @TMP@",
        "sample":format!("test \"$(cat {CONTROL}/session)\" = @WORK@\ntest \"$(cat @WORK@/panel.version)\" = base\n{}",sample_script("@WORK@",&format!("{ROOT}/air-display"), device_paths::Programs::CURRENT)),
        "history":format!("{ROOT}/air-service --device-history"),
        "reports":(["health","v1/state","v1/history/24h","v1/history/30d"].map(|route|format!("curl --noproxy '*' -fsS -m 2 http://127.0.0.1:18787/{route}"))),
    });
    fs::write(out.join("plan.json"), serde_json::to_vec(&plan)?)?;
    Ok(())
}

#[test]
fn dual_sensor_web_commands_fit_the_legacy_adb_shell() -> Result<()> {
    for profile in [STOCK, ORIGINAL] {
        let v = variant(
            profile,
            &std::array::from_fn(|_| "a".repeat(64)),
            Some(&[1; 32]),
        )?;
        for (name, value) in v
            .as_object()
            .unwrap()
            .iter()
            .chain(v["ota"].as_object().unwrap())
        {
            if matches!(
                name.as_str(),
                "launcher" | "manifest" | "dispatcher" | "watch"
            ) {
                continue;
            }
            if let Some(script) = value.as_str() {
                let cmd = script
                    .replace("@WORK@", "/tmp/air-station.123456")
                    .replace("@TMP@", "/tmp/air-usb.123456")
                    .replace("@LAUNCHER@", &"b".repeat(64))
                    .replace("@SPACE@", "25000");
                assert!(cmd.len() < 4000, "{name} uses {} bytes", cmd.len());
            }
        }
    }
    Ok(())
}
