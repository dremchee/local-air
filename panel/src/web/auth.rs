use super::{hex, random};
use ring::{digest, pbkdf2};
use std::{
    fs,
    io::{self, Write},
    num::NonZeroU32,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::{Duration, Instant},
};

const ROUNDS: NonZeroU32 = NonZeroU32::new(120_000).unwrap();
const FILE: &str = "web-login.v1";
const DEFAULT: &str = "root";
pub(super) struct Auth {
    // Random 128-bit salt followed by a derived SHA256 key.
    record: Option<[u8; 48]>,
    sessions: Vec<digest::Digest>,
    failures: u8,
    retry: Instant,
}
impl Auth {
    pub fn load(dir: &Path) -> io::Result<Self> {
        let folder = fs::symlink_metadata(dir)?;
        if !folder.is_dir() || folder.mode() & 0o077 != 0 {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let path = dir.join(FILE);
        let record = match fs::symlink_metadata(&path) {
            Ok(m)
                if m.is_file()
                    && m.len() == 48
                    && m.uid() == folder.uid()
                    && m.mode() & 0o077 == 0
                    && m.nlink() == 1 =>
            {
                Some(
                    fs::read(path)?
                        .try_into()
                        .map_err(|_| io::ErrorKind::InvalidData)?,
                )
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        Ok(Self {
            record,
            sessions: vec![],
            failures: 0,
            retry: Instant::now(),
        })
    }
    pub fn initial(&self) -> bool {
        self.record.is_none()
    }
    pub fn check(&mut self, login: &str, password: &str) -> Result<(), u16> {
        if self.retry > Instant::now() {
            return Err(429);
        }
        let ok = match &self.record {
            Some(bytes) => pbkdf2::verify(
                pbkdf2::PBKDF2_HMAC_SHA256,
                ROUNDS,
                &bytes[..16],
                password.as_bytes(),
                &bytes[16..],
            )
            .is_ok(),
            None => password == DEFAULT,
        };
        if !ok || login != "root" {
            self.failures += 1;
            if self.failures >= 5 {
                self.failures = 0;
                self.retry = Instant::now() + Duration::from_secs(60);
                return Err(429);
            }
            return Err(401);
        }
        self.failures = 0;
        Ok(())
    }
    pub fn change(&mut self, dir: &Path, new: &str) -> io::Result<()> {
        let mut bytes = [0u8; 48];
        let (salt, key) = bytes.split_at_mut(16);
        salt.copy_from_slice(&random::<16>()?);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            ROUNDS,
            salt,
            new.as_bytes(),
            key,
        );
        let tmp = dir.join(format!(".web-{}", hex(&random::<8>()?)));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = (|| {
            f.write_all(&bytes)?;
            f.sync_all()?;
            fs::rename(&tmp, dir.join(FILE))
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result?;
        self.record = Some(bytes);
        self.sessions.clear();
        fs::File::open(dir)?.sync_all()
    }
    pub fn issue(&mut self) -> io::Result<String> {
        let token = hex(&random::<32>()?);
        if self.sessions.len() >= 4 {
            self.sessions.remove(0);
        }
        self.sessions
            .push(digest::digest(&digest::SHA256, token.as_bytes()));
        Ok(token)
    }
    pub fn session(&self, token: &str) -> Option<usize> {
        let id = digest::digest(&digest::SHA256, token.as_bytes());
        self.sessions.iter().position(|s| s.as_ref() == id.as_ref())
    }
    pub fn logout(&mut self, i: usize) {
        self.sessions.remove(i);
    }
}
