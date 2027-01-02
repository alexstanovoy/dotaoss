//! TLS 1.3 certificates for the one-port QUIC/WebTransport server: either an ephemeral 13-day
//! self-signed ECDSA P-256 certificate (within browsers' 14-day `serverCertificateHashes` cap)
//! or a certificate chain and private key loaded from PEM files.

use std::io;
use std::path::Path;

use rcgen::{CertificateParams, IsCa, KeyPair, KeyUsagePurpose, PKCS_ECDSA_P256_SHA256};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use time::{Duration as TimeDuration, OffsetDateTime};

use super::peer::{QuicError, format_sha256_hex, sha256_der};

/// Default lifetime in days for self-signed ECDSA P-256 certificates (browsers cap at 14 days).
pub const SELF_SIGNED_DAYS: u8 = 13;

/// Certificate chain, private key, and leaf SHA-256 digest for [`crate::quic::QuicServer`].
pub struct ServerCertificate {
    chain: Vec<CertificateDer<'static>>,
    key: PrivateKeyDer<'static>,
    sha256: [u8; 32],
    not_after_unix: Option<i64>,
    self_signed: bool,
}

impl ServerCertificate {
    /// Generates an ECDSA P-256 self-signed certificate valid from one hour ago for `valid_days`
    /// days (use [`SELF_SIGNED_DAYS`] = 13 for browsers, which reject certificates over 14 days).
    pub fn self_signed(hostnames: &[&str], valid_days: u8) -> Result<Self, QuicError> {
        Self::self_signed_at(hostnames, OffsetDateTime::now_utc(), valid_days)
    }

    /// Deterministic constructor taking the reference UTC timestamp explicitly.
    pub fn self_signed_at(
        hostnames: &[&str],
        now: OffsetDateTime,
        valid_days: u8,
    ) -> Result<Self, QuicError> {
        let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map_err(|error| QuicError::Certificate(error.to_string()))?;
        let names: Vec<String> = hostnames.iter().map(|&name| name.to_owned()).collect();
        let mut params = CertificateParams::new(names)
            .map_err(|error| QuicError::Certificate(error.to_string()))?;
        params.is_ca = IsCa::NoCa;
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.not_before = now
            .checked_sub(TimeDuration::hours(1))
            .ok_or_else(|| QuicError::Certificate("certificate start time underflow".to_owned()))?;
        let not_after = now
            .checked_add(TimeDuration::days(i64::from(valid_days)))
            .ok_or_else(|| QuicError::Certificate("certificate end time overflow".to_owned()))?;
        params.not_after = not_after;

        let cert = params
            .self_signed(&key_pair)
            .map_err(|error| QuicError::Certificate(error.to_string()))?;
        let leaf: CertificateDer<'static> = cert.der().clone().into_owned();
        let sha256 = sha256_der(leaf.as_ref());
        let key = PrivateKeyDer::Pkcs8(key_pair.serialize_der().into());
        Ok(Self {
            chain: vec![leaf],
            key,
            sha256,
            not_after_unix: Some(not_after.unix_timestamp()),
            self_signed: true,
        })
    }

    /// Loads a certificate chain (leaf first) and private key from two PEM files.
    pub fn from_pem_files(cert_path: &Path, key_path: &Path) -> io::Result<Self> {
        let invalid = |path: &Path, error: String| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {error}", path.display()),
            )
        };
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(cert_path)
            .and_then(Iterator::collect)
            .map_err(|error| invalid(cert_path, error.to_string()))?;
        let Some(leaf) = chain.first() else {
            return Err(invalid(cert_path, "no certificate".to_owned()));
        };
        let sha256 = sha256_der(leaf.as_ref());
        let key = PrivateKeyDer::from_pem_file(key_path)
            .map_err(|error| invalid(key_path, error.to_string()))?;
        Ok(Self {
            chain,
            key,
            sha256,
            not_after_unix: None,
            self_signed: false,
        })
    }

    pub fn chain(&self) -> &[CertificateDer<'static>] {
        &self.chain
    }

    pub fn clone_key(&self) -> PrivateKeyDer<'static> {
        self.key.clone_key()
    }

    pub const fn sha256(&self) -> [u8; 32] {
        self.sha256
    }

    pub fn sha256_hex(&self) -> String {
        format_sha256_hex(&self.sha256)
    }

    pub const fn not_after_unix(&self) -> Option<i64> {
        self.not_after_unix
    }

    pub const fn is_self_signed(&self) -> bool {
        self.self_signed
    }

    /// Formats the `CERT sha256=<64 hex> not_after=<unix>` announcement line printed before
    /// `READY` when using a self-signed certificate.
    pub fn cert_line(&self) -> Option<String> {
        let not_after = self.not_after_unix?;
        self.self_signed
            .then(|| format!("CERT sha256={} not_after={not_after}", self.sha256_hex()))
    }
}

impl Clone for ServerCertificate {
    fn clone(&self) -> Self {
        Self {
            chain: self.chain.clone(),
            key: self.key.clone_key(),
            sha256: self.sha256,
            not_after_unix: self.not_after_unix,
            self_signed: self.self_signed,
        }
    }
}
