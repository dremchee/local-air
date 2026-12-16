//! HTTPS identity kept across restarts so the fingerprint on the LCD only
//! changes on address change or identity recovery.
use super::auth::{read_private, write_private};
use rcgen::{CertificateParams, KeyPair};
use ring::digest;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{net::Ipv4Addr, path::Path};

const KEY: &str = "web-key.v1";
// IPv4 in the SAN, checksum binding the address, public key and DER, then DER.
const CERT: &str = "web-cert.v1";
const HEAD: usize = 4 + 32;

pub(super) struct Identity {
    pub cert: CertificateDer<'static>,
    pub key: PrivatePkcs8KeyDer<'static>,
}

/// Loads or creates the key pair and re-issues the certificate when the
/// address changes or the cache is invalid. Storage errors fall back to an identity for this run.
pub(super) fn identity(dir: &Path, ip: Ipv4Addr) -> crate::Result<Identity> {
    let stored = read_private(dir, KEY, 4096)
        .ok()
        .flatten()
        .and_then(|der| KeyPair::try_from(der.as_slice()).ok());
    let key = match stored {
        Some(key) => key,
        None => {
            let key = KeyPair::generate()?;
            let _ = write_private(dir, KEY, key.serialized_der());
            key
        }
    };
    // Cover the complete certificate: the key alone cannot detect a torn
    // certificate file. A bad cache must not prevent the web server starting.
    let checksum = |der: &[u8]| {
        let mut hash = digest::Context::new(&digest::SHA256);
        hash.update(&ip.octets());
        hash.update(key.public_key_raw());
        hash.update(der);
        hash.finish()
    };
    let reuse = read_private(dir, CERT, 8192)
        .ok()
        .flatten()
        .filter(|b| {
            b.len() > HEAD && b[..4] == ip.octets() && b[4..HEAD] == *checksum(&b[HEAD..]).as_ref()
        })
        .map(|b| b[HEAD..].to_vec());
    let cert = match reuse {
        Some(der) => der,
        None => {
            let der = CertificateParams::new(vec![ip.to_string()])?
                .self_signed(&key)?
                .der()
                .to_vec();
            let mut record = Vec::with_capacity(HEAD + der.len());
            record.extend_from_slice(&ip.octets());
            record.extend_from_slice(checksum(&der).as_ref());
            record.extend_from_slice(&der);
            let _ = write_private(dir, CERT, &record);
            der
        }
    };
    Ok(Identity {
        cert: CertificateDer::from(cert),
        key: PrivatePkcs8KeyDer::from(key.serialize_der()),
    })
}
