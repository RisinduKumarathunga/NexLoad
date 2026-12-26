use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

struct LimiterState {
    limit: u64,
    tokens: f64,
    last_refill: Instant,
}

impl LimiterState {
    fn refill(&mut self, now: Instant, capacity: f64) {
        if self.limit == 0 {
            self.tokens = 0.0;
            self.last_refill = now;
            return;
        }
        let elapsed = now.saturating_duration_since(self.last_refill).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.limit as f64).min(capacity);
        self.last_refill = now;
    }
}

fn capacity_for(limit: u64) -> f64 {
    // Roughly 125 ms of burst, capped so the global rate stays responsive.
    (limit / 8).clamp(1024, 256 * 1024) as f64
}

/// Global token bucket shared by every active connection of every download.
pub struct SpeedLimiter {
    state: Mutex<LimiterState>,
    notify: Notify,
}

impl SpeedLimiter {
    pub fn new(limit: u64) -> Self {
        let capacity = capacity_for(limit);
        Self {
            state: Mutex::new(LimiterState {
                limit,
                tokens: if limit == 0 { 0.0 } else { capacity },
                last_refill: Instant::now(),
            }),
            notify: Notify::new(),
        }
    }

    pub fn set_limit(&self, limit: u64) {
        {
            let mut state = self.state.lock().unwrap();
            state.limit = limit;
            state.tokens = if limit == 0 { 0.0 } else { capacity_for(limit) };
            state.last_refill = Instant::now();
        }
        self.notify.notify_waiters();
    }

    /// Wait until `bytes` may be transferred. Returns `false` if cancelled while waiting.
    pub async fn acquire(&self, bytes: u64, cancel: &CancellationToken) -> bool {
        let mut remaining = bytes;
        while remaining > 0 {
            if cancel.is_cancelled() {
                return false;
            }
            enum Step {
                Consumed,
                Wait(Duration),
            }

            let step = {
                let mut state = self.state.lock().unwrap();
                if state.limit == 0 {
                    return true;
                }
                let now = Instant::now();
                let capacity = capacity_for(state.limit);
                state.refill(now, capacity);
                let amount = remaining.min(capacity as u64).max(1);
                if state.tokens >= amount as f64 {
                    state.tokens -= amount as f64;
                    remaining = remaining.saturating_sub(amount);
                    Step::Consumed
                } else {
                    let missing = amount as f64 - state.tokens;
                    let seconds = (missing / state.limit as f64).max(0.0005);
                    Step::Wait(Duration::from_secs_f64(seconds.min(1.0)))
                }
            };

            match step {
                Step::Consumed => continue,
                Step::Wait(wait) => {
                    tokio::select! {
                        _ = cancel.cancelled() => return false,
                        _ = tokio::time::sleep(wait) => {}
                        _ = self.notify.notified() => {}
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unlimited_acquires_immediately() {
        let limiter = SpeedLimiter::new(0);
        let cancel = CancellationToken::new();
        let started = Instant::now();
        assert!(limiter.acquire(10 * 1024 * 1024, &cancel).await);
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[tokio::test]
    async fn limited_acquire_is_paced() {
        let limiter = SpeedLimiter::new(100 * 1024);
        let cancel = CancellationToken::new();
        // 25 KiB is larger than the initial burst (12.5 KiB), so at least ~125 ms is needed.
        let started = Instant::now();
        assert!(limiter.acquire(25 * 1024, &cancel).await);
        assert!(started.elapsed() >= Duration::from_millis(80));
    }

    #[tokio::test]
    async fn cancellation_interrupts_wait() {
        let limiter = SpeedLimiter::new(1024);
        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel_clone.cancel();
        });
        let started = Instant::now();
        assert!(!limiter.acquire(64 * 1024, &cancel).await);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn raising_limit_wakes_waiters() {
        let limiter = std::sync::Arc::new(SpeedLimiter::new(1024));
        let waiter = {
            let limiter = limiter.clone();
            tokio::spawn(async move {
                let cancel = CancellationToken::new();
                limiter.acquire(256 * 1024, &cancel).await
            })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        limiter.set_limit(0);
        let result = tokio::time::timeout(Duration::from_millis(200), waiter)
            .await
            .expect("waiter should wake after limit is removed")
            .unwrap();
        assert!(result);
    }
}
