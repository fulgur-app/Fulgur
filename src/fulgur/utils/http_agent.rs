//! Construction of every `ureq` agent Fulgur uses (sync, SSE, shares, update check).
//!
//! ureq is built without its `ring` fallback, so an agent must carry its own rustls
//! provider. Building agents only through [`new_http_agent`] pins that provider to
//! `aws-lc-rs`, which negotiates the post-quantum `X25519MLKEM768` key exchange first,
//! whatever else has or has not installed a process-wide rustls default.

use std::sync::Arc;
use std::time::Duration;
use ureq::tls::{TlsConfig, TlsProvider};

/// Build a `ureq` agent whose TLS uses the post-quantum `aws-lc-rs` provider
///
/// ### Arguments
/// - `timeout_connect`: Maximum time to establish the connection, `None` for no limit
/// - `timeout_global`: Maximum time for a whole request, `None` for no limit
///
/// ### Returns
/// - `ureq::Agent`: An agent configured with the given timeouts and the pinned TLS provider
#[must_use]
#[allow(clippy::disallowed_methods)]
pub fn new_http_agent(
    timeout_connect: Option<Duration>,
    timeout_global: Option<Duration>,
) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(post_quantum_tls_config())
        .timeout_connect(timeout_connect)
        .timeout_global(timeout_global)
        .build()
        .new_agent()
}

/// Build the TLS configuration shared by every agent
///
/// ### Returns
/// - `TlsConfig`: rustls with the `aws-lc-rs` provider and ureq's default root certificates
fn post_quantum_tls_config() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .build()
}

#[cfg(test)]
mod tests {
    use super::new_http_agent;
    use rustls::NamedGroup;

    #[test]
    fn test_http_agent_offers_post_quantum_key_exchange_first() {
        let agent = new_http_agent(None, None);
        let provider = agent
            .config()
            .tls_config()
            .unversioned_rustls_crypto_provider()
            .as_ref()
            .expect("every agent must carry an explicit rustls provider");
        let preferred_group = provider
            .kx_groups
            .first()
            .expect("the provider must offer at least one key exchange group")
            .name();
        assert_eq!(preferred_group, NamedGroup::X25519MLKEM768);
    }
}
