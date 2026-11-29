//! Per minute request limits for what can flood the instance.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::http::StatusCode;

use crate::{Error, Result};

const WINDOW: Duration = Duration::from_secs(60);

/// Fixed window counters by action and id.
// shortcut: in memory, per process: move to a shared store when running replicas.
#[derive(Clone, Default)]
pub struct Limiter(Arc<Mutex<HashMap<Key, Window>>>);

type Key = (&'static str, i64);
/// Calls counted since the window started.
type Window = (u32, Instant);

impl Limiter {
    /// Counts one call, refusing it past `max` per minute.
    pub fn check(&self, action: &'static str, id: i64, max: u32) -> Result<()> {
        let mut windows = self.0.lock().unwrap_or_else(|e| e.into_inner());
        windows.retain(|_, (_, start)| start.elapsed() < WINDOW);
        let (count, _) = windows.entry((action, id)).or_insert((0, Instant::now()));
        if *count >= max {
            return Err(Error(
                StatusCode::TOO_MANY_REQUESTS,
                "muitas requisições: aguarde um minuto",
            ));
        }
        *count += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_each_key_separately() {
        let limiter = Limiter::default();
        assert!(limiter.check("hook", 1, 2).is_ok());
        assert!(limiter.check("hook", 1, 2).is_ok());
        assert!(limiter.check("hook", 1, 2).is_err());
        assert!(limiter.check("hook", 2, 2).is_ok());
        assert!(limiter.check("upload", 1, 2).is_ok());
    }
}
