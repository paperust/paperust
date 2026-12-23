//! The self-signed certificate a device shows to LocalSend senders.
//!
//! A sender knows a device by the SHA-256 of its certificate, so the certificate must stay the
//! same: it is made from the device's key alone. The signature is deterministic (RFC 6979), the
//! serial number comes from the public key and the dates are fixed, as a reader's clock may never
//! have been set.

use p256::ecdsa::signature::Signer;
use p256::ecdsa::{DerSignature, SigningKey};
use sha2::{Digest, Sha256};

/// The bytes of a private key.
pub const KEY_LEN: usize = 32;

/// `ecdsa-with-SHA256` (1.2.840.10045.4.3.2), as an algorithm identifier.
const ECDSA_SHA256: &[u8] = &[0x30, 0x0A, 0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
/// `prime256v1` (1.2.840.10045.3.1.7).
const PRIME256V1: &[u8] = &[0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
/// `id-ecPublicKey` (1.2.840.10045.2.1).
const EC_PUBLIC_KEY: &[u8] = &[0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
/// `commonName` (2.5.4.3).
const COMMON_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];

const INTEGER: u8 = 0x02;
const BIT_STRING: u8 = 0x03;
const OCTET_STRING: u8 = 0x04;
const UTF8_STRING: u8 = 0x0C;
const UTC_TIME: u8 = 0x17;
const GENERALIZED_TIME: u8 = 0x18;
const SEQUENCE: u8 = 0x30;
const SET: u8 = 0x31;
const EXPLICIT_0: u8 = 0xA0;
const EXPLICIT_1: u8 = 0xA1;

/// One DER element with the `parts` as its content.
fn der(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let content = parts.concat();
    let mut out = vec![tag];
    match content.len() {
        // A certificate made here stays far below 64 KiB.
        len @ 0..=0x7F => out.push(len as u8),
        len @ 0x80..=0xFF => out.extend_from_slice(&[0x81, len as u8]),
        len => out.extend_from_slice(&[0x82, (len >> 8) as u8, len as u8]),
    }
    out.extend_from_slice(&content);
    out
}

/// A device's key and its certificate.
pub struct Identity {
    certificate: Vec<u8>,
    private_key: Vec<u8>,
}

impl Identity {
    /// The identity of the private key `key`, 32 random bytes; `None` for the few values that are
    /// no key (zero, and those from the order of the curve on).
    pub fn from_key(key: &[u8; KEY_LEN], name: &str) -> Option<Self> {
        let signing = SigningKey::from_slice(key).ok()?;
        let public = signing.verifying_key().to_sec1_point(false);
        let public = public.as_bytes();
        // An unused-bits octet comes first in a bit string.
        let public_bits = der(BIT_STRING, &[&[0], public]);

        // Positive and not zero: the top bit clear, the next one set.
        let mut serial: Vec<u8> = Sha256::digest(public).iter().copied().take(16).collect();
        if let Some(first) = serial.first_mut() {
            *first = (*first & 0x3F) | 0x40;
        }
        let name =
            der(SEQUENCE, &[&der(SET, &[&der(SEQUENCE, &[COMMON_NAME, &der(UTF8_STRING, &[name.as_bytes()])])])]);
        // The last date means "no end" (RFC 5280, 4.1.2.5).
        let validity =
            der(SEQUENCE, &[&der(UTC_TIME, &[b"200101000000Z"]), &der(GENERALIZED_TIME, &[b"99991231235959Z"])]);
        let public_info = der(SEQUENCE, &[&der(SEQUENCE, &[EC_PUBLIC_KEY, PRIME256V1]), &public_bits]);
        let to_sign = der(
            SEQUENCE,
            &[
                // Version 3, which TLS libraries ask for.
                &der(EXPLICIT_0, &[&der(INTEGER, &[&[2]])]),
                &der(INTEGER, &[&serial]),
                ECDSA_SHA256,
                &name,
                &validity,
                &name,
                &public_info,
            ],
        );
        let signature: DerSignature = signing.sign(&to_sign);
        let certificate = der(SEQUENCE, &[&to_sign, ECDSA_SHA256, &der(BIT_STRING, &[&[0], signature.as_bytes()])]);
        let private_key = der(
            SEQUENCE,
            &[
                &der(INTEGER, &[&[1]]),
                &der(OCTET_STRING, &[key]),
                &der(EXPLICIT_0, &[PRIME256V1]),
                &der(EXPLICIT_1, &[&public_bits]),
            ],
        );
        Some(Self { certificate, private_key })
    }

    /// The certificate (X.509, DER).
    pub fn certificate(&self) -> &[u8] {
        &self.certificate
    }

    /// The private key (`ECPrivateKey` of SEC 1, DER).
    pub fn private_key(&self) -> &[u8] {
        &self.private_key
    }

    /// The SHA-256 of the certificate in upper-case hex, as LocalSend writes it.
    pub fn fingerprint(&self) -> String {
        Sha256::digest(&self.certificate).iter().map(|byte| format!("{byte:02X}")).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use x509_parser::prelude::*;

    #[test]
    fn the_certificate_is_well_formed_and_signed_by_its_own_key() {
        for first in 1..=40u8 {
            let mut key = [0x5A; KEY_LEN];
            key[0] = first;
            let identity = Identity::from_key(&key, "Paperust").unwrap();
            let (rest, certificate) = X509Certificate::from_der(identity.certificate()).unwrap();
            assert!(rest.is_empty());
            certificate.verify_signature(None).unwrap();
            assert_eq!(certificate.version(), X509Version::V3);
            assert_eq!(certificate.subject().to_string(), "CN=Paperust");
            assert!(certificate.validity().is_valid());
        }
    }

    #[test]
    fn a_key_always_gives_the_same_certificate() {
        let identity = Identity::from_key(&[7; KEY_LEN], "Paperust").unwrap();
        // Senders that know a device would take it for a new one if this changed.
        assert_eq!(identity.fingerprint(), "D1948D8E3CA75F5F6E8FCFCAAF1589CAB621C56682A5D620DF64EB2BF5DF1256");
        let other = Identity::from_key(&[8; KEY_LEN], "Paperust").unwrap();
        assert_ne!(identity.fingerprint(), other.fingerprint());
    }

    #[test]
    fn values_that_are_no_key_are_refused() {
        assert!(Identity::from_key(&[0; KEY_LEN], "Paperust").is_none());
        assert!(Identity::from_key(&[0xFF; KEY_LEN], "Paperust").is_none());
    }
}
