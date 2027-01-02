//! Native QUIC client over `quinn` with TLS 1.3 WebPKI or pinned SHA-256 certificate verification.

use std::net::SocketAddr;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

use super::peer::{Peer, QuicError, TransportLimits, sha256_der};

/// How a native client verifies the server's TLS 1.3 certificate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerTrust {
    /// Standard public WebPKI roots (`webpki-roots`), for servers using `--tls-cert`.
    WebPki,
    /// Exact SHA-256 digest of the server's leaf DER certificate, for self-signed certificates.
    PinnedSha256([u8; 32]),
}

/// Configuration for [`QuicClient`].
#[derive(Clone, Debug)]
pub struct ClientConfig {
    /// Application-Layer Protocol Negotiation token (e.g. `b"dotaoss/1"`).
    pub alpn: Vec<u8>,
    pub trust: ServerTrust,
    pub transport: TransportLimits,
}

impl ClientConfig {
    pub fn pinned(alpn: impl Into<Vec<u8>>, sha256: [u8; 32]) -> Self {
        Self {
            alpn: alpn.into(),
            trust: ServerTrust::PinnedSha256(sha256),
            transport: TransportLimits::client_default(),
        }
    }

    pub fn webpki(alpn: impl Into<Vec<u8>>) -> Self {
        Self {
            alpn: alpn.into(),
            trust: ServerTrust::WebPki,
            transport: TransportLimits::client_default(),
        }
    }
}

#[derive(Debug)]
struct PinnedCertVerifier {
    expected_sha256: [u8; 32],
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let actual = sha256_der(end_entity.as_ref());
        let mut diff = 0u8;
        for (a, b) in actual.iter().zip(self.expected_sha256.iter()) {
            diff |= a ^ b;
        }
        if diff == 0 {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "certificate hash mismatch".to_owned(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not allowed".to_owned()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Native QUIC client endpoint.
#[derive(Clone)]
pub struct QuicClient {
    endpoint: quinn::Endpoint,
}

impl QuicClient {
    /// Binds a local UDP socket and configures TLS 1.3 QUIC client settings.
    pub fn bind(bind_addr: SocketAddr, config: ClientConfig) -> Result<Self, QuicError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let algorithms = provider.signature_verification_algorithms;
        let builder = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?;
        let mut tls = match config.trust {
            ServerTrust::WebPki => {
                let roots = rustls::RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                };
                builder.with_root_certificates(roots).with_no_client_auth()
            }
            ServerTrust::PinnedSha256(expected_sha256) => builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedCertVerifier {
                    expected_sha256,
                    algorithms,
                }))
                .with_no_client_auth(),
        };
        tls.alpn_protocols = vec![config.alpn];
        tls.enable_early_data = false;

        let crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls)?;
        let mut quic_config = quinn::ClientConfig::new(Arc::new(crypto));
        quic_config.transport_config(config.transport.build()?);

        let mut endpoint = quinn::Endpoint::client(bind_addr)?;
        endpoint.set_default_client_config(quic_config);
        Ok(Self { endpoint })
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.endpoint.local_addr()
    }

    pub fn endpoint(&self) -> &quinn::Endpoint {
        &self.endpoint
    }

    /// Connects to a server over QUIC and returns a native [`Peer`].
    pub async fn connect(&self, addr: SocketAddr, server_name: &str) -> Result<Peer, QuicError> {
        let conn = self.endpoint.connect(addr, server_name)?.await?;
        Ok(Peer::native(conn))
    }
}
