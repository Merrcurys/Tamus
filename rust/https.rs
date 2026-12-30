//! HTTPS used by the public release client and the selected AI provider.
//! The team client's optional per-server CA remains scoped to that server.
use ureq::tls::TlsConfig;

pub fn client_tls() -> TlsConfig {
    let tls = TlsConfig::builder();
    #[cfg(any(windows, target_os = "macos"))]
    let tls = tls
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier);
    #[cfg(target_os = "linux")]
    let tls = {
        use std::sync::LazyLock;
        use ureq::tls::{Certificate, RootCerts};
        // Read trusted roots from the OS, never from a project or a response.
        // On minimal distributions without a CA bundle keep the bundled roots.
        static ROOTS: LazyLock<RootCerts> = LazyLock::new(|| {
            let store = rustls_native_certs::load_native_certs();
            if store.certs.is_empty()
                && std::env::var_os("SSL_CERT_FILE").is_none()
                && std::env::var_os("SSL_CERT_DIR").is_none()
            {
                return RootCerts::WebPki;
            }
            RootCerts::from(
                store
                    .certs
                    .iter()
                    .map(|der| Certificate::from_der(der.as_ref()).to_owned()),
            )
        });
        tls.root_certs(ROOTS.clone())
    };
    tls.build()
}

#[test]
fn public_clients_verify_hosts_and_use_the_configured_trust_store() {
    let config = client_tls();
    assert!(config.use_sni());
    assert!(!config.disable_verification());
    #[cfg(any(windows, target_os = "macos"))]
    assert!(matches!(
        config.root_certs(),
        ureq::tls::RootCerts::PlatformVerifier
    ));
    #[cfg(target_os = "linux")]
    {
        let expected = rustls_native_certs::load_native_certs().certs;
        if !expected.is_empty() {
            let ureq::tls::RootCerts::Specific(roots) = config.root_certs() else {
                panic!("Не загружены доверенные сертификаты Linux");
            };
            assert_eq!(roots.len(), expected.len());
            assert!(roots.iter().any(|r| r.der() == expected[0].as_ref()));
        }
    }
}
