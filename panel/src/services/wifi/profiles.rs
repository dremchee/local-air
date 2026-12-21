//! Network profiles, the legacy private file and parsing of supplicant status and scan results.
use super::*;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    pub(super) ssid: String,
    pub(super) security: Security,
    pub(super) hidden: bool,
    pub(super) psk: Option<String>,
}

pub(super) fn valid_ssid(s: &str) -> bool {
    (1..=32).contains(&s.len()) && !s.chars().any(char::is_control)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub(super) fn valid_psk(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Profile {
    pub(super) fn new(
        ssid: String,
        password: String,
        security: Security,
        hidden: bool,
    ) -> Result<Self> {
        if !valid_ssid(&ssid) || !security.supported() {
            return Err(Failure::Unsupported);
        }
        let mut bytes = password.into_bytes();
        let psk = match security {
            Security::Open if bytes.is_empty() => None,
            Security::Open => return Err(Failure::Password),
            _ if bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit) => {
                Some(String::from_utf8(bytes.clone()).map_err(|_| Failure::Password)?)
            }
            _ if (8..=63).contains(&bytes.len())
                && bytes.iter().all(|b| (32..=126).contains(b)) =>
            {
                let mut key =
                    pbkdf2::pbkdf2_hmac_array::<sha1::Sha1, 32>(&bytes, ssid.as_bytes(), 4096);
                let key_hex = hex(&key);
                key.fill(0);
                Some(key_hex)
            }
            _ => return Err(Failure::Password),
        };
        bytes.fill(0);
        Ok(Self {
            ssid,
            security,
            hidden,
            psk,
        })
    }

    pub(super) fn valid(&self) -> bool {
        valid_ssid(&self.ssid)
            && self.security.supported()
            && match (&self.security, &self.psk) {
                (Security::Open, None) => true,
                (Security::Wpa | Security::Wpa2, Some(key)) => valid_psk(key),
                _ => false,
            }
    }
}

/// Profiles saved by panels before the supplicant configuration was used.
pub(super) fn legacy_profiles(path: &Path, uid: u32) -> Result<Vec<Profile>> {
    let dir = fs::symlink_metadata(path.parent().ok_or(Failure::Unavailable)?)
        .map_err(|_| Failure::Unavailable)?;
    if !dir.is_dir() || dir.uid() != uid || dir.mode() & 0o077 != 0 {
        return Err(Failure::Unavailable);
    }
    let file = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(Failure::Unavailable),
    };
    if !file.is_file()
        || file.uid() != uid
        || file.mode() & 0o077 != 0
        || file.nlink() != 1
        || file.len() > 32768
    {
        return Err(Failure::Unavailable);
    }
    let entries: Vec<Profile> =
        serde_json::from_slice(&fs::read(path).map_err(|_| Failure::Unavailable)?)
            .map_err(|_| Failure::Unavailable)?;
    if entries.len() > MAX_PROFILES
        || entries
            .iter()
            .enumerate()
            .any(|(i, p)| !p.valid() || entries[..i].iter().any(|other| other.ssid == p.ssid))
    {
        return Err(Failure::Unavailable);
    }
    Ok(entries)
}

#[cfg(test)]
pub(super) fn save(path: &Path, entries: &[Profile]) -> Result<()> {
    save_if_active(path, entries, None, || Ok(()))
}

// Handle the escaping used by wpa_ssid_txt without treating non-UTF8 names
// or invisible control characters as aliases for some other network.
pub(super) fn decode_ssid(input: &str) -> Option<String> {
    let mut chars = input.bytes();
    let mut out = Vec::new();
    while let Some(b) = chars.next() {
        out.push(if b == b'\\' {
            match chars.next()? {
                b'x' => {
                    let hi = char::from(chars.next()?).to_digit(16)?;
                    let lo = char::from(chars.next()?).to_digit(16)?;
                    (hi * 16 + lo) as u8
                }
                escaped @ (b'\\' | b'"') => escaped,
                _ => return None,
            }
        } else {
            b
        });
    }
    String::from_utf8(out).ok().filter(|s| valid_ssid(s))
}

pub(super) fn security(flags: &str) -> Security {
    if flags.contains("[WPA2-PSK") || flags.contains("[RSN-PSK") {
        Security::Wpa2
    } else if flags.contains("[WPA-PSK") {
        Security::Wpa
    } else if flags.contains("SAE") {
        Security::Wpa3
    } else if flags.contains("[WEP]") {
        Security::Wep
    } else if flags.contains("[ESS]") && flags.split(']').all(|v| matches!(v, "[ESS" | "[WPS" | ""))
    {
        Security::Open
    } else {
        Security::Unsupported
    }
}

pub(super) fn field<'a>(status: &'a str, name: &str) -> Option<&'a str> {
    status.lines().find_map(|s| s.strip_prefix(name))
}

pub(super) fn connected(status: &str) -> Option<u32> {
    if field(status, "wpa_state=")? != "COMPLETED" {
        return None;
    }
    field(status, "id=")?.parse().ok()
}

pub(super) fn current_ssid(status: &str) -> Option<String> {
    connected(status)?;
    decode_ssid(field(status, "ssid=")?)
}

/// The list from `wpa_cli` replies alone, for the read-only Mac preview:
/// `scan_results`, `status` and `list_networks`. No keys are involved.
pub fn observed(scan: &str, status: &str, listed: &str) -> Vec<Network> {
    let mut entries = scan_results(scan, status, &[]);
    for ssid in listed
        .lines()
        .skip(1)
        .filter_map(|row| row.split('\t').nth(1).and_then(decode_ssid))
    {
        match entries.iter_mut().find(|n| n.ssid == ssid) {
            Some(n) => n.saved = true,
            None => entries.push(Network {
                ssid,
                signal: 1,
                saved: true,
                away: true,
                ..Network::default()
            }),
        }
    }
    entries.sort_by_key(|n| (n.away, !n.connected, !n.saved, std::cmp::Reverse(n.signal)));
    entries
}

pub(super) fn scan_results(data: &str, status: &str, saved: &[Profile]) -> Vec<Network> {
    let current = current_ssid(status);
    let mut entries: Vec<Network> = Vec::new();
    for row in data.lines().skip(1) {
        let mut parts = row.splitn(5, '\t');
        let Some(level) = parts.nth(2).and_then(|s| s.parse::<i16>().ok()) else {
            continue;
        };
        let Some(flags) = parts.next() else { continue };
        let Some(ssid) = parts.next().and_then(decode_ssid) else {
            continue;
        };
        let security = security(flags);
        let signal = bars(level);
        let level = dbm(level);
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == ssid) {
            // Prefer a protected BSS over an open namesake, even if weaker.
            if n.security == security {
                n.signal = n.signal.max(signal);
                n.level = n.level.max(level);
            } else if n.security == Security::Open || security == Security::Wpa2 {
                n.security = security;
                n.signal = signal;
                n.level = level;
            }
            continue;
        }
        entries.push(Network {
            ssid,
            signal,
            security,
            saved: false,
            connected: false,
            no_address: false,
            away: false,
            address: None,
            level,
        });
    }
    for p in saved {
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == p.ssid) {
            n.saved = true;
            n.security = p.security;
        } else {
            entries.push(Network {
                ssid: p.ssid.clone(),
                security: p.security,
                signal: 1,
                saved: true,
                connected: false,
                no_address: false,
                away: true,
                address: None,
                level: None,
            });
        }
    }
    if let Some(ssid) = current {
        let no_address = !has_ip(status);
        let address = field(status, "ip_address=")
            .and_then(|s| s.parse().ok())
            .filter(|_| !no_address);
        if let Some(n) = entries.iter_mut().find(|n| n.ssid == ssid) {
            n.connected = true;
            n.no_address = no_address;
            n.away = false;
            n.address = address;
        } else {
            entries.push(Network {
                ssid,
                security: Security::Unsupported,
                signal: 1,
                saved: false,
                connected: true,
                no_address,
                away: false,
                address,
                level: None,
            });
        }
    }
    entries.sort_by_key(|n| (n.away, !n.connected, !n.saved, std::cmp::Reverse(n.signal)));
    entries
}
