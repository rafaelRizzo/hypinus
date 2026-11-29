//! Tells when a newer release is published. Only builds made by the release
//! workflow know their version, so development builds never ask.

use std::time::Duration;

use gpui_kit::*;
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

use crate::Hypinu;

pub const VERSION: Option<&str> = option_env!("HYPINUS_VERSION");
/// `owner/name` on GitHub.
const REPOSITORY: Option<&str> = option_env!("HYPINUS_REPOSITORY");
const EVERY: Duration = Duration::from_secs(3600);

/// The browser downloads this and running it updates the installed copy.
// shortcut: no self replacing, add it once the `.exe` is signed.
pub fn download_url() -> String {
    let repository = REPOSITORY.unwrap_or_default();
    format!("https://github.com/{repository}/releases/latest/download/Hypinus-windows-x64.exe")
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    let version = version.strip_prefix('v').unwrap_or(version);
    version.split('.').map(|part| part.parse().ok()).collect()
}

pub fn newer(latest: &str, current: &str) -> bool {
    matches!((numbers(latest), numbers(current)), (Some(l), Some(c)) if l > c)
}

fn latest_release(repository: &str) -> Option<String> {
    let tls = TlsConfig::builder()
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let agent: Agent = Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .into();
    let url = format!("https://api.github.com/repos/{repository}/releases/latest");
    let mut response = agent.get(url).call().ok()?;
    let release: serde_json::Value = response.body_mut().read_json().ok()?;
    Some(release["tag_name"].as_str()?.to_string())
}

impl Hypinu {
    /// Asks on start and then every hour. Failures are silent: it tries again later.
    pub fn watch_updates(&mut self, cx: &mut Context<Self>) {
        let (Some(current), Some(repository)) = (VERSION, REPOSITORY) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            loop {
                let latest = cx
                    .background_spawn(async move { latest_release(repository) })
                    .await;
                if let Some(latest) = latest.filter(|latest| newer(latest, current)) {
                    let shown = this.update(cx, |this, cx| {
                        this.update = Some(latest.into());
                        cx.notify();
                    });
                    if shown.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(EVERY).await;
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("v0.1.10", "0.1.9"));
        assert!(newer("v0.2.0", "0.1.30"));
        assert!(!newer("v0.1.9", "0.1.9"));
        assert!(!newer("nightly", "0.1.9"));
    }
}
