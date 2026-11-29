//! Keeps the session between runs in the operating system's credential store,
//! never in a plain file. Failing to do so only means signing in again.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub url: String,
    pub token: String,
}

/// `HYPINU_PROFILE` keeps a separate session, to run two accounts side by side.
fn entry() -> keyring::Result<keyring::Entry> {
    let name = match std::env::var("HYPINU_PROFILE") {
        Ok(profile) => format!("session-{profile}"),
        Err(_) => "session".into(),
    };
    keyring::Entry::new("hypinu", &name)
}

pub fn save(saved: &Saved) {
    let result = serde_json::to_string(saved)
        .map_err(|e| e.to_string())
        .and_then(|json| {
            entry()
                .and_then(|e| e.set_password(&json))
                .map_err(|e| e.to_string())
        });
    if let Err(error) = result {
        eprintln!("sessão não salva: {error}");
    }
}

pub fn load() -> Option<Saved> {
    let json = entry().ok()?.get_password().ok()?;
    serde_json::from_str(&json).ok()
}

pub fn forget() {
    // Nothing stored is not a problem.
    let _ = entry().and_then(|e| e.delete_credential());
}
