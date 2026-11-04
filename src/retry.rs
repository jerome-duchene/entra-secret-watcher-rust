//! Exponential backoff for transient failures (DNS not ready yet at container start, network blip, ...).

use std::fmt::Display;
use std::future::Future;
use std::time::Duration;

use tracing::warn;

/// `retries` extra attempts after the first one, waiting `initial`, `2 * initial`, ... capped at `max`.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    pub retries: u32,
    pub initial: Duration,
    pub max: Duration,
}

impl Backoff {
    /// Connection errors on a single Graph call: ~2 + 4 + 8 + 16 seconds.
    pub const GRAPH: Self = Self { retries: 4, initial: Duration::from_secs(2), max: Duration::from_secs(30) };

    /// Startup scan: the network (DNS) may need a few minutes to come up, ~5 + 10 + 20 + 40 + 60 * 4 seconds.
    pub const STARTUP: Self = Self { retries: 8, initial: Duration::from_secs(5), max: Duration::from_secs(60) };

    pub fn delay(&self, attempt: u32) -> Duration {
        self.initial.saturating_mul(2u32.saturating_pow(attempt)).min(self.max)
    }
}

/// Runs `operation`, retrying with `backoff` as long as `is_transient` accepts the error.
pub async fn retry<T, E, F, Fut>(
    what: &str,
    backoff: Backoff,
    is_transient: impl Fn(&E) -> bool,
    mut operation: F,
) -> Result<T, E>
where
    E: Display,
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
{
    let mut attempt = 0;
    loop {
        match operation().await {
            Err(e) if attempt < backoff.retries && is_transient(&e) => {
                let delay = backoff.delay(attempt);
                attempt += 1;
                warn!("{what} failed ({e}); retry {attempt}/{} in {delay:?}", backoff.retries);
                tokio::time::sleep(delay).await;
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests;
