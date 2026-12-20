//! Wire format shared by the offline signer and the device. No archive paths,
//! compression or optional components. The signature covers the exact JSON bytes.
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};

pub const MAGIC: &[u8; 8] = b"LAIRPKG1";
pub const HEADER: usize = 4096;
pub const LIMIT: usize = 16 * 1024 * 1024;
pub const MAX_BYTES: usize = 2 * LIMIT + HEADER + 76;
pub const TARGET: &str = "CGS1-r1-4.1.8_0287-pair-v1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Image {
    pub bytes: usize,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub target: String,
    pub layout: String,
    pub sequence: u32,
    pub version: String,
    pub notes: String,
    pub station: Image,
    pub panel: Image,
}

pub fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid CGS1 update")
}

pub fn sha(bytes: &[u8]) -> String {
    super::hex(digest::digest(&digest::SHA256, bytes).as_ref())
}

impl Release {
    pub fn check(&self) -> io::Result<()> {
        if self.target != TARGET
            || self.layout != device_paths::LAYOUT
            || self.sequence == 0
            || self.version.is_empty()
            || self.version.len() > 32
            || !self
                .version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-+_".contains(&c))
            || self.notes.len() > 2048
            || self.notes.chars().any(|c| c.is_control() && c != '\n')
        {
            return Err(invalid());
        }
        for image in [&self.station, &self.panel] {
            if !(52..=LIMIT).contains(&image.bytes)
                || image.sha256.len() != 64
                || !image
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

pub(super) fn read(input: &mut impl Read, key: &[u8]) -> io::Result<(Release, Vec<u8>)> {
    let mut prefix = [0; 12];
    input.read_exact(&mut prefix)?;
    let len = u32::from_be_bytes(prefix[8..].try_into().unwrap()) as usize;
    if &prefix[..8] != MAGIC || len > HEADER {
        return Err(invalid());
    }
    let mut header = prefix.to_vec();
    header.resize(12 + len + 64, 0);
    input.read_exact(&mut header[12..])?;
    let (signed, sig) = header.split_at(12 + len);
    signature::UnparsedPublicKey::new(&signature::ED25519, key)
        .verify(signed, sig)
        .map_err(|_| invalid())?;
    let release: Release = serde_json::from_slice(&signed[12..]).map_err(|_| invalid())?;
    release.check()?;
    Ok((release, header))
}
