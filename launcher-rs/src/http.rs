//! One HTTPS client for the whole launcher: rustls with the ring provider and the system's certificates.
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::Agent;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

fn build(global: Option<Duration>, response: Option<Duration>) -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        // ring has no post-quantum key exchange; it is the provider that builds without a C/asm toolchain on CI.
        .unversioned_rustls_crypto_provider(Arc::new(#[allow(deprecated)] rustls::crypto::ring::default_provider()))
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .user_agent(format!("ATM-Launcher/{}", crate::config::VERSION))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(global)
        .timeout_recv_response(response)
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// For API calls: 20 s for the whole request.
pub fn api() -> &'static Agent {
    static A: OnceLock<Agent> = OnceLock::new();
    A.get_or_init(|| build(Some(Duration::from_secs(20)), None))
}

/// For file downloads: no total limit (big files), but a server that doesn't answer still fails.
pub fn files() -> &'static Agent {
    static A: OnceLock<Agent> = OnceLock::new();
    A.get_or_init(|| build(None, Some(Duration::from_secs(30))))
}

fn check(res: ureq::http::Response<ureq::Body>, url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} en téléchargeant {url}").into());
    }
    Ok(res)
}

/// GET a JSON document (no cache).
pub fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T> {
    let res = api().get(url).header("Cache-Control", "no-store").call()?;
    let mut res = check(res, url)?;
    Ok(res.body_mut().with_config().limit(64 * 1024 * 1024).read_json()?)
}

/// GET raw bytes (small files: images, JSON).
pub fn get_bytes(url: &str, limit: u64) -> Result<Vec<u8>> {
    let res = api().get(url).call()?;
    let mut res = check(res, url)?;
    Ok(res.body_mut().with_config().limit(limit).read_to_vec()?)
}

/// POST JSON, returns (status, parsed body or Null).
pub fn post_json(url: &str, body: &serde_json::Value) -> Result<(u16, serde_json::Value)> {
    let mut res = api().post(url).send_json(body)?;
    let status = res.status().as_u16();
    let value = res.body_mut().read_json().unwrap_or(serde_json::Value::Null);
    Ok((status, value))
}
