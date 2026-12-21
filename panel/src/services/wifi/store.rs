//! Saved networks live in the supplicant's own configuration, as with the
//! stock firmware. Blocks this driver cannot use are kept byte for byte.
use super::*;

const HEADER: &str = "ctrl_interface=/var/run/wpa_supplicant\nupdate_config=1\n";
const MAX_SIZE: u64 = 32768;

enum Item {
    Text(String),
    Block(Vec<String>),
}

fn parse(text: &str) -> Vec<Item> {
    let mut items = Vec::new();
    let mut block: Option<Vec<String>> = None;
    for line in text.lines() {
        match &mut block {
            Some(lines) => {
                lines.push(line.to_owned());
                if line.trim() == "}" {
                    items.push(Item::Block(block.take().unwrap_or_default()));
                }
            }
            None if line.trim_start().starts_with("network={") => {
                block = Some(vec![line.to_owned()]);
            }
            None => items.push(Item::Text(line.to_owned())),
        }
    }
    // An unterminated block is not ours to repair.
    if let Some(lines) = block {
        items.extend(lines.into_iter().map(Item::Text));
    }
    items
}

fn value<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    lines.iter().find_map(|line| {
        let (k, v) = line.trim().split_once('=')?;
        (k == key).then_some(v)
    })
}

fn unquote(v: &str) -> Option<&str> {
    let inner = v.strip_prefix('"')?;
    Some(&inner[..inner.rfind('"')?])
}

fn block_ssid(lines: &[String]) -> Option<String> {
    let raw = value(lines, "ssid")?;
    let bytes = match unquote(raw) {
        Some(text) => text.as_bytes().to_vec(),
        None if raw.len() % 2 == 0 && raw.bytes().all(|b| b.is_ascii_hexdigit()) => (0..raw.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).ok())
            .collect::<Option<_>>()?,
        None => return None,
    };
    String::from_utf8(bytes).ok().filter(|s| valid_ssid(s))
}

fn block_profile(lines: &[String]) -> Option<Profile> {
    const FOREIGN: [&str; 9] = [
        "wep_key0",
        "wep_key1",
        "wep_key2",
        "wep_key3",
        "eap",
        "identity",
        "password",
        "sae_password",
        "ieee80211w",
    ];
    if FOREIGN.iter().any(|key| value(lines, key).is_some()) {
        return None;
    }
    let ssid = block_ssid(lines)?;
    let hidden = value(lines, "scan_ssid") == Some("1");
    let psk = value(lines, "psk");
    let open = match value(lines, "key_mgmt") {
        Some("NONE") => true,
        Some(mgmt)
            if mgmt
                .split(' ')
                .all(|m| matches!(m, "WPA-PSK" | "WPA-PSK-SHA256")) =>
        {
            false
        }
        None if psk.is_some() => false,
        _ => return None,
    };
    if open {
        return psk
            .is_none()
            .then(|| Profile::new(ssid, String::new(), Security::Open, hidden).ok())
            .flatten();
    }
    let security = match value(lines, "proto") {
        Some("WPA") => Security::Wpa,
        _ => Security::Wpa2,
    };
    let psk = psk?;
    let secret = unquote(psk).unwrap_or(psk).to_owned();
    Profile::new(ssid, secret, security, hidden).ok()
}

fn enabled(lines: &[String]) -> bool {
    value(lines, "disabled").is_none_or(|v| v == "0")
}

fn set_enabled(lines: &mut Vec<String>, on: bool) {
    lines.retain(|line| {
        line.trim()
            .split_once('=')
            .is_none_or(|(k, _)| k != "disabled")
    });
    if !on {
        let end = lines.len().saturating_sub(1);
        lines.insert(end, "\tdisabled=1".into());
    }
}

fn priority(lines: &[String]) -> i64 {
    value(lines, "priority")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn set_priority(lines: &mut Vec<String>, preferred: bool) {
    lines.retain(|line| {
        line.trim()
            .split_once('=')
            .is_none_or(|(k, _)| k != "priority")
    });
    if preferred {
        let end = lines.len().saturating_sub(1);
        lines.insert(end, "\tpriority=1".into());
    }
}

fn render(p: &Profile) -> Vec<String> {
    let printable = p
        .ssid
        .bytes()
        .all(|b| (0x20..0x7f).contains(&b) && b != b'"');
    let ssid = if printable {
        format!("\"{}\"", p.ssid)
    } else {
        hex(p.ssid.as_bytes())
    };
    let mut lines = vec!["network={".to_owned(), format!("\tssid={ssid}")];
    if p.hidden {
        lines.push("\tscan_ssid=1".into());
    }
    match &p.psk {
        Some(key) => {
            lines.push(format!("\tpsk={key}"));
            lines.push("\tkey_mgmt=WPA-PSK".into());
            if p.security == Security::Wpa {
                lines.push("\tproto=WPA".into());
            }
        }
        None => lines.push("\tkey_mgmt=NONE".into()),
    }
    lines.push("}".into());
    lines
}

fn read(path: &Path, uid: u32, limit: u64) -> Result<Option<String>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Failure::Unavailable),
    };
    if !meta.is_file() || meta.uid() != uid || meta.nlink() != 1 || meta.len() > limit {
        return Err(Failure::Unavailable);
    }
    let bytes = fs::read(path).map_err(|_| Failure::Unavailable)?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| Failure::Unavailable)
}

/// Usable saved networks. The enabled ones come last, and the newest
/// selection, which has the highest priority, is the last of them. The stock
/// firmware leaves only its selection enabled.
pub(super) fn profiles(path: &Path, uid: u32) -> Result<Vec<Profile>> {
    let text = read(path, uid, MAX_SIZE)?.unwrap_or_default();
    let mut found: Vec<((bool, i64), Profile)> = Vec::new();
    for item in parse(&text) {
        if let Item::Block(lines) = item {
            if let Some(p) = block_profile(&lines) {
                if !found.iter().any(|(_, other)| other.ssid == p.ssid) {
                    let on = enabled(&lines);
                    found.push(((on, if on { priority(&lines) } else { 0 }), p));
                }
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    Ok(found.into_iter().map(|(_, p)| p).collect())
}

/// Rewrite the configuration so it holds exactly `entries` among the usable
/// networks. With `selected`, every saved network stays enabled, so the
/// supplicant joins whichever is in range, and the selection gets the highest
/// priority. Blocks this driver cannot use are disabled, as after
/// SELECT_NETWORK and SAVE_CONFIG in the stock firmware.
pub(super) fn save_if_active(
    path: &Path,
    entries: &[Profile],
    selected: Option<&str>,
    active: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let uid = rustix::process::geteuid().as_raw();
    let text = read(path, uid, MAX_SIZE)?.unwrap_or_else(|| HEADER.into());
    let mut out = Vec::new();
    let mut written = Vec::new();
    for item in parse(&text) {
        let mut lines = match item {
            Item::Text(line) => {
                out.push(line);
                continue;
            }
            Item::Block(lines) => lines,
        };
        let ssid = block_ssid(&lines);
        let known = block_profile(&lines);
        if let Some(ssid) = &ssid {
            match entries.iter().find(|p| &p.ssid == ssid) {
                _ if written.contains(ssid) => continue,
                Some(entry) => {
                    if known.as_ref() != Some(entry) {
                        let on = enabled(&lines);
                        lines = render(entry);
                        set_enabled(&mut lines, on);
                    }
                    written.push(ssid.clone());
                }
                None if known.is_some() => continue,
                None => (),
            }
        }
        if let Some(choice) = selected {
            let saved = ssid
                .as_ref()
                .is_some_and(|ssid| entries.iter().any(|p| &p.ssid == ssid));
            set_enabled(&mut lines, saved);
            if saved {
                set_priority(&mut lines, ssid.as_deref() == Some(choice));
            }
        }
        out.extend(lines);
    }
    for entry in entries.iter().filter(|p| !written.contains(&p.ssid)) {
        let mut lines = render(entry);
        if let Some(choice) = selected {
            set_priority(&mut lines, entry.ssid == choice);
        }
        out.push(String::new());
        out.extend(lines);
    }
    let mut data = out.join("\n");
    data.push('\n');
    if data.len() as u64 > MAX_SIZE {
        return Err(Failure::Unavailable);
    }
    replace(path, data.as_bytes(), active)?;
    if let Some(choice) = selected {
        // The stock firmware and the boot restore read the current name here.
        if remember(&path.with_file_name("wifi.conf"), uid, choice).is_err() {
            air_journal::report!("wireless current network not recorded");
        }
    }
    Ok(())
}

fn remember(path: &Path, uid: u32, ssid: &str) -> Result<()> {
    let text = read(path, uid, 4096)?.unwrap_or_default();
    let mut lines: Vec<String> = text
        .lines()
        .filter(|line| !line.starts_with("ssid="))
        .map(str::to_owned)
        .collect();
    lines.insert(0, format!("ssid={ssid}"));
    let mut data = lines.join("\n");
    data.push('\n');
    replace(path, data.as_bytes(), || Ok(()))
}

fn replace(path: &Path, data: &[u8], active: impl FnOnce() -> Result<()>) -> Result<()> {
    use std::io::Write;
    let (temp, mut f) = crate::app::profile::temporary(path).map_err(failure)?;
    let result = (|| -> Result<()> {
        f.write_all(data).map_err(failure)?;
        f.sync_all().map_err(failure)?;
        // Writing to flash can outlast the page. Honour cancellation until
        // the commit point, while the old configuration is authoritative.
        active()?;
        fs::rename(&temp, path).map_err(failure)?;
        // Rename commits the configuration. Never roll back the connection
        // after that point, even when directory sync fails.
        if path
            .parent()
            .is_none_or(|dir| File::open(dir).and_then(|dir| dir.sync_all()).is_err())
        {
            air_journal::report!("wireless configuration directory sync failed");
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// Profiles saved by earlier panels in their own file move into the
/// configuration once. The last one was the selected network.
pub(super) fn migrate(legacy: &Path, path: &Path, uid: u32) -> Result<()> {
    match fs::symlink_metadata(legacy) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        _ => (),
    }
    let old = legacy_profiles(legacy, uid)?;
    if let Some(last) = old.last() {
        let mut entries = profiles(path, uid)?;
        entries.retain(|p| !old.iter().any(|o| o.ssid == p.ssid));
        let selected = last.ssid.clone();
        entries.extend(old);
        save_if_active(path, &entries, Some(&selected), || Ok(()))?;
    }
    fs::remove_file(legacy).map_err(failure)
}

fn network_value(code: &str) -> Option<&str> {
    let (key, value) = code.split_once('=')?;
    (key.trim() == "network").then(|| value.trim())
}

/// Reset removes even hidden, disabled and unsupported networks. Keep global
/// radio settings and unrelated vendor options in the companion file.
pub(crate) fn clear(path: &Path, changes: &mut crate::app::reset::Changes) -> crate::Result<()> {
    changes.change(path.with_file_name("wifi.conf"), |bytes| {
        let mut data = String::new();
        for line in std::str::from_utf8(bytes)?.split_inclusive('\n') {
            if !line
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "ssid")
            {
                data.push_str(line);
            }
        }
        Ok(Some(data.into_bytes()))
    })?;
    changes.change(path.to_owned(), |bytes| {
        let mut data = String::new();
        let mut network = false;
        for line in std::str::from_utf8(bytes)?.split_inclusive('\n') {
            let code = line.split('#').next().unwrap_or("").trim();
            if let Some(value) = network_value(code) {
                if network || value != "{" {
                    return Err("invalid Wi-Fi profile".into());
                }
                network = true;
            } else if network {
                if code == "}" {
                    network = false;
                }
            } else {
                data.push_str(line);
            }
        }
        if network {
            return Err("incomplete Wi-Fi profile".into());
        }
        // Recovery must be able to read the remaining global options.
        if data.len() as u64 > MAX_SIZE {
            return Err("Wi-Fi configuration too large".into());
        }
        Ok(Some(data.into_bytes()))
    })
}

pub(super) fn empty(path: &Path, uid: u32) -> Result<bool> {
    Ok(read(path, uid, MAX_SIZE)?
        .is_none_or(|text| !text.lines().any(|line| network_value(line).is_some())))
}

#[cfg(test)]
mod tests;
