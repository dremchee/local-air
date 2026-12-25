//! Boot an ordinary isolated HA Core with a disposable MQTT entry. The
//! automation exports live states and Rust checks HA's own entity registry.
use super::*;
fn validate(states: &Value, mode: &str, physical: Option<&Value>) -> Result<()> {
    let light = mode == "observe" || physical.is_some_and(|p| p.get(LIGHT).is_some());
    channels(states, light)?;
    let read = |key: &str| -> Result<f64> {
        let n = strval(&states[key])?.parse::<f64>()?;
        ensure!(n.is_finite());
        Ok(n)
    };
    if light {
        let lux = read(LIGHT)?;
        ensure!((0.0..=65535.).contains(&lux) && lux.fract() == 0.);
        if let Some(expected) = physical {
            ensure!(lux == number(&expected[LIGHT])?);
        }
    }
    if mode == "on" {
        ensure!((read("pm25")? - 8.5128).abs() < 0.001)
    } else {
        ensure!(states["pm25"] == "unavailable")
    }
    if mode == "observe" {
        ensure!(
            read("co2")? > 0.
                && (0.0..=100.).contains(&read("humidity")?)
                && read("temperature")? >= -273.15
                && read("tvoc")? >= 0.
        );
    } else {
        if let Some(expected) = physical {
            for key in &CHANNELS[..4] {
                ensure!(
                    (read(key)? - number(&expected[key])?).abs() <= 0.001,
                    "{key}: replay mismatch"
                );
            }
        } else {
            ensure!(read("co2")? == 747.)
        }
        for key in ["temperature", "humidity", "tvoc"] {
            ensure!(read(key)? > 0.)
        }
    }
    Ok(())
}
fn read_states(input: impl Read) -> Result<Value> {
    const LIMIT: u64 = 64 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= LIMIT, "HA states exceed 64 KiB");
    serde_json::from_slice(&bytes).context("invalid HA states JSON")
}

pub fn validate_cli(args: Vec<String>) -> Result<()> {
    let mode = args.first().context("expected on, off or observe")?;
    ensure!(matches!(mode.as_str(), "on" | "off" | "observe") && args.len() <= 2);
    let states = read_states(std::io::stdin().lock())?;
    let expected = args.get(1).map(|s| parse(s)).transpose()?;
    validate(&states, mode, expected.as_ref())?;
    println!("PASS {states}");
    Ok(())
}

pub fn probe(
    broker: &str,
    image: &str,
    mode: &str,
    physical: Option<&Value>,
    mut publish: impl FnMut() -> Result<()>,
) -> Result<Value> {
    let config = json!({"version":1,"minor_version":5,"key":"core.config_entries","data":{"entries":[{
        "entry_id":"01J1MQTT1C0RE1CGS1L00PBACK","domain":"mqtt","source":"user","version":2,"minor_version":1,
        "title":"127.0.0.1","data":{"broker":"127.0.0.1","port":1883},"options":{},
        "unique_id":null,"disabled_by":null,"discovery_keys":{},"subentries":[],"pref_disable_new_entities":false,"pref_disable_polling":false,
        "created_at":"2026-01-01T00:00:00+00:00","modified_at":"2026-01-01T00:00:00+00:00"
    }]}});
    let instance = Container::start(&[
        "--network",
        &format!("container:{broker}"),
        "--entrypoint",
        "sh",
        image,
        "-ec",
        r#"mkdir -p /config/.storage
printf '%s\n' "$1" >/config/.storage/core.config_entries
printf '%s\n' "$2" >/config/configuration.yaml
exec hass --skip-pip -c /config"#,
        "probe",
        &config.to_string(),
        include_str!("probe.yaml"),
    ])?;
    let prefix = if mode == "observe" || physical.is_some() {
        "local_air_lab_"
    } else {
        "local_air_sim_lab_"
    };
    let mut states = json!({});
    let result = until(
        "Home Assistant MQTT entities",
        if mode == "observe" { 42 } else { 26 },
        || {
            publish()?;
            let Ok(snapshot) = exec(
                broker,
                &[
                    "mosquitto_sub",
                    "-W",
                    "2",
                    "-C",
                    "1",
                    "-t",
                    "cgs1-test/entities",
                ],
            ) else {
                return Ok(false);
            };
            let report = parse(&snapshot)?;
            let Ok(registry) = instance.exec(&["cat", "/config/.storage/core.entity_registry"])
            else {
                return Ok(false);
            };
            let registry = parse(&registry)?;
            let entries = registry["data"]["entities"]
                .as_array()
                .context("missing HA registry")?;
            states = json!({});
            let mut devices = BTreeSet::new();
            for entity in entries {
                if entity["platform"] != "mqtt" {
                    continue;
                }
                let Some(key) = strval(&entity["unique_id"])?.strip_prefix(prefix) else {
                    continue;
                };
                ensure!(states.get(key).is_none(), "duplicate MQTT entity {key}");
                states[key] = report[strval(&entity["entity_id"])?].clone();
                devices.insert(strval(&entity["device_id"])?);
            }
            Ok(devices.len() == 1 && validate(&states, mode, physical).is_ok())
        },
    );
    if let Err(e) = result {
        let logs = crate::process::output(
            Command::new("docker").args(["logs", "--tail", "18", &instance.0]),
            5,
        )?;
        bail!(
            "{e}: {states}\n{}{}",
            String::from_utf8_lossy(&logs.stdout),
            String::from_utf8_lossy(&logs.stderr)
        );
    }
    if mode == "observe" {
        println!("OBSERVED {states}")
    }
    println!("PASS Home Assistant {image}, one device {states}");
    Ok(states)
}

#[test]
fn states_input_is_bounded_before_parsing() {
    let mut data = b"{}".to_vec();
    data.resize(64 * 1024, b' ');
    assert_eq!(read_states(&data[..]).unwrap(), json!({}));
    data.push(b' ');
    assert!(read_states(&data[..]).is_err());
}

#[test]
fn unexpected_channels_do_not_print_the_input() {
    let data = json!({"private": "do-not-log"});
    let err = validate(&data, "observe", None).unwrap_err();
    assert!(!format!("{err:#}").contains("do-not-log"));
}

#[test]
fn ha_state_checks() {
    let mut states = json!({"co2":"747", "temperature":"22", "humidity":"33", "tvoc":"213", "pm25":"unavailable"});
    let expected = json!({"co2":747, "temperature":22, "humidity":33, "tvoc":213});
    validate(&states, "off", Some(&expected)).unwrap();
    assert!(validate(&states, "observe", None).is_err());
    states[LIGHT] = json!("0");
    validate(&states, "observe", None).unwrap();
    states.as_object_mut().unwrap().remove(LIGHT);
    assert!(validate(&states, "on", None).is_err());
    states["pm25"] = json!("8.5128");
    validate(&states, "on", None).unwrap();
    assert!(validate(&states, "observe", None).is_err());
    states["pm25"] = json!("unavailable");
    states["humidity"] = json!("101");
    assert!(validate(&states, "observe", None).is_err());
    assert!(validate(&states, "off", Some(&expected)).is_err());
}
