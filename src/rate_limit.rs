// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Async sliding-window rate limiter with injectable clock for deterministic tests.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::Mutex;

use crate::error::WordstatError;

/// Time source abstraction used by rate limiter, SQLite store, and HTTP retries.
pub trait Clock: Send + Sync {
    /// Current Unix timestamp in milliseconds.
    fn now_millis(&self) -> i64;

    /// Sleeps asynchronously for `ms` milliseconds.
    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// Real wall-clock backed by `jiff::Timestamp` and `tokio::time::sleep`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_millis(&self) -> i64 {
        Timestamp::now().as_millisecond()
    }

    fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(tokio::time::sleep(Duration::from_millis(ms)))
    }
}

#[derive(Debug, Default)]
struct Bucket {
    timestamps: VecDeque<i64>,
    last_seen: i64,
}

/// Per-folder sliding-window rate limiter enforcing both RPS and RPH caps.
pub struct SlidingWindowLimiter {
    per_second: u32,
    per_hour: u32,
    max_buckets: usize,
    clock: Arc<dyn Clock>,
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl SlidingWindowLimiter {
    /// Creates a new limiter with explicit `per_second` and `per_hour` ceilings.
    #[must_use]
    pub fn new(per_second: u32, per_hour: u32, clock: Arc<dyn Clock>) -> Self {
        Self {
            per_second: per_second.max(1),
            per_hour: per_hour.max(1),
            max_buckets: 1024,
            clock,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Acquires a request slot for `key`. Sleeps briefly when RPS burst is hit;
    /// fails immediately with [`WordstatError::RateLimit`] when hourly quota is exhausted.
    pub async fn acquire(&self, key: &str) -> Result<(), WordstatError> {
        loop {
            let sleep_ms = {
                let mut guard = self.buckets.lock().await;
                let now = self.clock.now_millis();
                sweep_stale(&mut guard, now);

                if !guard.contains_key(key) && guard.len() >= self.max_buckets {
                    return Err(WordstatError::RateLimit {
                        message: "Достигнут лимит активных бакетов rate limiter".to_owned(),
                        retry_after_secs: 60,
                    });
                }

                let bucket = guard.entry(key.to_owned()).or_default();
                prune_older_than(&mut bucket.timestamps, now - 3_600_000);

                if bucket.timestamps.len() >= self.per_hour as usize {
                    let oldest = bucket.timestamps.front().copied().unwrap_or(now);
                    let wait_ms = (oldest + 3_600_000 - now).max(1);
                    let retry_after_secs = u64::try_from((wait_ms + 999) / 1000).unwrap_or(1);
                    return Err(WordstatError::RateLimit {
                        message: format!(
                            "Достигнут локальный часовой лимит ({} req/h). Повторите через {retry_after_secs} с.",
                            self.per_hour
                        ),
                        retry_after_secs,
                    });
                }

                let sec_cutoff = now - 1_000;
                let mut recent_count = 0usize;
                let mut earliest_recent = now;
                for &ts in bucket.timestamps.iter().rev() {
                    if ts > sec_cutoff {
                        recent_count += 1;
                        earliest_recent = ts;
                    } else {
                        break;
                    }
                }

                if recent_count < self.per_second as usize {
                    bucket.timestamps.push_back(now);
                    bucket.last_seen = now;
                    return Ok(());
                }

                u64::try_from((earliest_recent + 1_000 - now).max(1)).unwrap_or(1)
            };

            self.clock.sleep(sleep_ms).await;
        }
    }

    /// Returns number of active tracked buckets (useful for tests/diagnostics).
    pub async fn bucket_count(&self) -> usize {
        self.buckets.lock().await.len()
    }
}

fn prune_older_than(entries: &mut VecDeque<i64>, cutoff_inclusive: i64) {
    while let Some(&front) = entries.front() {
        if front <= cutoff_inclusive {
            entries.pop_front();
        } else {
            break;
        }
    }
}

fn sweep_stale(buckets: &mut HashMap<String, Bucket>, now: i64) {
    buckets.retain(|_, b| {
        prune_older_than(&mut b.timestamps, now - 3_600_000);
        !(b.timestamps.is_empty() && now - b.last_seen >= 3_600_000)
    });
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    struct TestClock {
        now: AtomicI64,
        slept: Mutex<Vec<u64>>,
    }

    impl TestClock {
        fn new(start: i64) -> Self {
            Self {
                now: AtomicI64::new(start),
                slept: Mutex::new(Vec::new()),
            }
        }
    }

    impl Clock for TestClock {
        fn now_millis(&self) -> i64 {
            self.now.load(Ordering::SeqCst)
        }

        fn sleep(&self, ms: u64) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            Box::pin(async move {
                self.slept.lock().await.push(ms);
                self.now
                    .fetch_add(i64::try_from(ms).unwrap_or(1), Ordering::SeqCst);
            })
        }
    }

    #[tokio::test]
    async fn enforces_per_second_pacing_and_hourly_rejection() {
        let clock = Arc::new(TestClock::new(10_000_000));
        let limiter = SlidingWindowLimiter::new(2, 4, clock.clone());

        limiter.acquire("fld-1").await.expect("1");
        limiter.acquire("fld-1").await.expect("2");
        // 3rd call in the same second sleeps 1000ms and succeeds
        limiter.acquire("fld-1").await.expect("3");
        assert_eq!(clock.slept.lock().await.as_slice(), &[1000]);

        limiter.acquire("fld-1").await.expect("4");
        // 5th call hits hourly limit (4) immediately
        let err = limiter.acquire("fld-1").await.expect_err("rph");
        assert_eq!(err.kind(), "rate_limit_error");
        assert_eq!(limiter.bucket_count().await, 1);

        // Advance > 1 hour to sweep stale entries
        clock.now.fetch_add(3_700_000, Ordering::SeqCst);
        limiter.acquire("fld-2").await.expect("new key");
        assert_eq!(limiter.bucket_count().await, 1);

        let sys = SystemClock;
        assert!(sys.now_millis() > 0);
        sys.sleep(1).await;
    }
}
