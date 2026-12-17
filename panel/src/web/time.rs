//! NTP servers chosen in the browser. The station reads them from time.json.
use super::settings::Reply;
use air_offsets::time::{Servers, FILE, PUBLIC};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    before: Vec<String>,
    servers: Vec<String>,
}

fn load(dir: &Path) -> Servers {
    Servers::parse(fs::read(dir.join(FILE)).ok().as_deref())
}

pub(super) fn public(dir: &Path) -> Value {
    json!({"servers": load(dir).servers, "defaults": PUBLIC})
}

pub(super) fn apply(dir: &Path, body: &[u8]) -> Reply {
    let edit: Edit = serde_json::from_slice(body).map_err(|_| 422u16)?;
    if edit.before != load(dir).servers {
        return Err(409);
    }
    let next = Servers::new(
        edit.servers
            .iter()
            .map(|s| s.trim().trim_end_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect(),
    );
    if !next.valid() {
        return Err(422);
    }
    let saved = if next.servers.is_empty() {
        match fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => super::auth::sync(dir),
        }
    } else {
        let bytes = serde_json::to_vec(&next).map_err(|_| 500u16)?;
        super::auth::write_private(dir, FILE, &bytes)
    };
    saved.map_err(|_| 500u16)?;
    Ok(json!({"time": public(dir)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_checked_saved_privately_and_cleared() {
        let dir = std::env::temp_dir().join(format!("cgs1-time-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let send = |v: Value| apply(&dir, v.to_string().as_bytes());
        assert_eq!(public(&dir)["servers"], json!([]));
        assert_eq!(public(&dir)["defaults"][2], "pool.ntp.org");
        let saved = send(json!({"before": [], "servers": [" NTP.lan. ", "", "10.0.0.5"]}));
        assert_eq!(
            saved.unwrap()["time"]["servers"],
            json!(["ntp.lan", "10.0.0.5"])
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.join(FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // A stale form never overwrites a newer list.
        assert_eq!(send(json!({"before": [], "servers": ["a.org"]})), Err(409));
        for bad in [
            json!({"before": ["ntp.lan", "10.0.0.5"], "servers": ["a", "b", "c", "d"]}),
            json!({"before": ["ntp.lan", "10.0.0.5"], "servers": ["127.0.0.1"]}),
            json!({"before": ["ntp.lan", "10.0.0.5"], "servers": ["ntp.org:123"]}),
            json!({"before": ["ntp.lan", "10.0.0.5"], "servers": ["a.org", "A.org"]}),
            json!({"servers": []}),
        ] {
            assert_eq!(send(bad), Err(422));
        }
        let cleared = send(json!({"before": ["ntp.lan", "10.0.0.5"], "servers": []}));
        assert_eq!(cleared.unwrap()["time"]["servers"], json!([]));
        assert!(!dir.join(FILE).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
