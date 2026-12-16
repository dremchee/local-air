//! HTTPS identity kept across restarts so the fingerprint on the LCD only
//! changes when the certificate must name a new address.
use super::auth::{read_private, write_private};
use rcgen::{CertificateParams, KeyPair};
use ring::digest;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use std::{net::Ipv4Addr, path::Path};

const KEY: &str = "web-key.v1";
// IPv4 in the SAN, SHA-256 of the public key, then the DER certificate.
const CERT: &str = "web-cert.v1";
const HEAD: usize = 4 + 32;

pub(super) struct Identity {
    pub cert: CertificateDer<'static>,
    pub key: PrivatePkcs8KeyDer<'static>,
}

/// Loads or creates the key pair and re-issues the certificate only when the
/// address changes. Storage errors fall back to an identity for this run.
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
    let public = digest::digest(&digest::SHA256, key.public_key_raw());
    let reuse = read_private(dir, CERT, 8192)
        .ok()
        .flatten()
        .filter(|b| b.len() > HEAD && b[..4] == ip.octets() && b[4..HEAD] == *public.as_ref())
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
            record.extend_from_slice(public.as_ref());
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
