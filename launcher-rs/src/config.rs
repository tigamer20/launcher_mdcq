//! launcher.config.json is built in, like the Electron app's require('../../launcher.config.json').
use serde::Deserialize;
use std::sync::OnceLock;

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub server_url: String,
    pub azure_client_id: String,
    pub update_repo: String,
}

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn get() -> &'static Config {
    static CONFIG: OnceLock<Config> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let mut c: Config = serde_json::from_str(include_str!("../../launcher.config.json"))
            .expect("launcher.config.json");
        // ATM_SERVER_URL lets you test against a local admin panel without editing the config.
        if let Ok(url) = std::env::var("ATM_SERVER_URL") {
            if !url.is_empty() {
                c.server_url = url;
            }
        }
        if !c.server_url.ends_with('/') {
            c.server_url.push('/');
        }
        c
    })
}

/// serverUrl + "api/..." (the server URL always ends with '/').
pub fn server(path: &str) -> String {
    format!("{}{}", get().server_url, path.trim_start_matches('/'))
}

/// GitHub API base; ATM_GITHUB_API points the updater at a local fake for tests.
pub fn github_api() -> String {
    std::env::var("ATM_GITHUB_API")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://api.github.com".into())
}
