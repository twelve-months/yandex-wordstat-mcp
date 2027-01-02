// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Persistent SQLite WAL store for response caching and atomic kopeck budget ledger.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::BudgetConfig;
use crate::error::{BudgetPeriod, WordstatError};
use crate::rate_limit::Clock;

/// Ledger entry lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerState {
    /// Reserved before issuing an upstream billed request.
    Reserved,
    /// Upstream request succeeded.
    Succeeded,
    /// Upstream failed or timed out with unknown billing outcome.
    FailedUnknown,
}

impl LedgerState {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Reserved => "reserved",
            Self::Succeeded => "succeeded",
            Self::FailedUnknown => "failed_unknown",
        }
    }
}

const MAX_SNAPSHOTS_PER_KEY: i64 = 20;

/// Summary of persistent response cache entries.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    /// Total cached rows currently stored.
    pub total_entries: usize,
    /// Non-expired entries.
    pub active_entries: usize,
    /// Expired entries awaiting cleanup.
    pub expired_entries: usize,
    /// Combined UTF-8 payload byte length.
    pub total_bytes: i64,
    /// Total historical snapshots retained for diff analysis.
    pub snapshot_entries: usize,
    /// Entry counts per API endpoint.
    pub by_endpoint: BTreeMap<String, usize>,
}

/// Summary of rolling budget spend in the SQLite ledger.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BudgetStatus {
    /// Spend in the last 60 minutes (kopecks).
    pub spent_hour_kopecks: i64,
    /// Spend in the last 24 hours (kopecks).
    pub spent_day_kopecks: i64,
    /// Spend in the last 60 minutes (RUB).
    pub spent_hour_rub: f64,
    /// Spend in the last 24 hours (RUB).
    pub spent_day_rub: f64,
    /// Configured hourly cap in kopecks, if any.
    pub limit_hour_kopecks: Option<i64>,
    /// Configured daily cap in kopecks, if any.
    pub limit_day_kopecks: Option<i64>,
    /// Request counts in the last 24h grouped by ledger state.
    pub attempts_24h_by_state: BTreeMap<String, i64>,
}

/// Thread-safe SQLite WAL store backing response cache and budget ledger.
pub struct StateStore {
    conn: Mutex<Connection>,
    clock: Arc<dyn Clock>,
    seq: AtomicU64,
}

impl StateStore {
    /// Opens or initializes the SQLite database on disk (auto-creating parent directories).
    pub fn open(path: &Path, clock: Arc<dyn Clock>) -> Result<Self, WordstatError> {
        if path != Path::new(":memory:")
            && let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(storage_err)?;
        Self::from_connection(conn, clock)
    }

    /// Creates an isolated in-memory SQLite store (ideal for unit tests).
    pub fn open_in_memory(clock: Arc<dyn Clock>) -> Result<Self, WordstatError> {
        let conn = Connection::open_in_memory().map_err(storage_err)?;
        Self::from_connection(conn, clock)
    }

    fn from_connection(conn: Connection, clock: Arc<dyn Clock>) -> Result<Self, WordstatError> {
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(storage_err)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS response_cache (
                 cache_key TEXT PRIMARY KEY,
                 endpoint TEXT NOT NULL,
                 payload_json TEXT NOT NULL,
                 created_at_ms INTEGER NOT NULL,
                 expires_at_ms INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_response_cache_expires
                 ON response_cache(expires_at_ms);
             CREATE TABLE IF NOT EXISTS response_snapshots (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 cache_key TEXT NOT NULL,
                 endpoint TEXT NOT NULL,
                 payload_json TEXT NOT NULL,
                 created_at_ms INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_response_snapshots_key_time
                 ON response_snapshots(cache_key, created_at_ms DESC, id DESC);
             CREATE TABLE IF NOT EXISTS budget_ledger (
                 id TEXT PRIMARY KEY,
                 folder_hash TEXT NOT NULL,
                 method TEXT NOT NULL,
                 cost_kopecks INTEGER NOT NULL CHECK (cost_kopecks >= 0),
                 state TEXT NOT NULL CHECK (state IN ('reserved','succeeded','failed_unknown')),
                 created_at_ms INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_budget_ledger_subject_time
                 ON budget_ledger(folder_hash, created_at_ms);",
        )
        .map_err(storage_err)?;

        Ok(Self {
            conn: Mutex::new(conn),
            clock,
            seq: AtomicU64::new(1),
        })
    }

    /// Computes a deterministic SHA-256 cache key ignoring `folderId` and JSON key order.
    #[must_use]
    pub fn canonical_cache_key(endpoint: &str, payload: &Value) -> String {
        let mut hasher = Sha256::new();
        hasher.update(endpoint.as_bytes());
        hasher.update(b":");
        let mut writer = HashWriter(&mut hasher);
        hash_canonical_json(payload, true, &mut writer);
        let digest = hasher.finalize();
        hex_lower(&digest)
    }

    /// Returns true if a non-expired response exists in `response_cache` without mutating rows.
    pub fn cache_has_fresh(&self, key: &str) -> Result<bool, WordstatError> {
        let now = self.clock.now_millis();
        let conn = self.lock_conn()?;
        let fresh: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM response_cache WHERE cache_key = ?1 AND expires_at_ms > ?2",
                params![key, now],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_err)?;
        Ok(fresh.is_some())
    }

    /// Returns the store clock timestamp in Unix milliseconds.
    #[must_use]
    pub fn now_millis(&self) -> i64 {
        self.clock.now_millis()
    }

    /// Fetches a non-expired cached JSON response alongside its creation timestamp (Unix ms).
    pub fn cache_get_with_meta(&self, key: &str) -> Result<Option<(String, i64)>, WordstatError> {
        let now = self.clock.now_millis();
        let conn = self.lock_conn()?;
        let row: Option<(String, i64, i64)> = conn
            .query_row(
                "SELECT payload_json, created_at_ms, expires_at_ms FROM response_cache WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(storage_err)?;

        match row {
            Some((payload, created_at, expires_at)) if expires_at > now => {
                Ok(Some((payload, created_at)))
            }
            Some(_) => {
                conn.execute(
                    "DELETE FROM response_cache WHERE cache_key = ?1",
                    params![key],
                )
                .map_err(storage_err)?;
                Ok(None)
            }
            None => Ok(None),
        }
    }

    /// Fetches a non-expired cached JSON response, lazily pruning expired entries.
    pub fn cache_get(&self, key: &str) -> Result<Option<String>, WordstatError> {
        self.cache_get_with_meta(key)
            .map(|opt| opt.map(|(payload, _)| payload))
    }

    /// Stores a JSON payload with `ttl_sec` lifetime (no-op if `ttl_sec == 0`),
    /// and retains rolling historical snapshots for `topRequests` and `regions`.
    pub fn cache_put(
        &self,
        key: &str,
        endpoint: &str,
        payload_json: &str,
        ttl_sec: u64,
    ) -> Result<(), WordstatError> {
        if ttl_sec == 0 {
            return Ok(());
        }
        let now = self.clock.now_millis();
        let ttl_ms = i64::try_from(ttl_sec)
            .unwrap_or(i64::MAX / 1000)
            .saturating_mul(1000);
        let expires_at = now.saturating_add(ttl_ms);
        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(storage_err)?;
        tx.execute(
            "INSERT INTO response_cache (cache_key, endpoint, payload_json, created_at_ms, expires_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(cache_key) DO UPDATE SET
                 endpoint = excluded.endpoint,
                 payload_json = excluded.payload_json,
                 created_at_ms = excluded.created_at_ms,
                 expires_at_ms = excluded.expires_at_ms",
            params![key, endpoint, payload_json, now, expires_at],
        )
        .map_err(storage_err)?;

        if endpoint == "v2/wordstat/topRequests" || endpoint == "v2/wordstat/regions" {
            tx.execute(
                "INSERT INTO response_snapshots (cache_key, endpoint, payload_json, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![key, endpoint, payload_json, now],
            )
            .map_err(storage_err)?;
            tx.execute(
                "DELETE FROM response_snapshots
                 WHERE cache_key = ?1
                   AND id NOT IN (
                       SELECT id FROM response_snapshots
                       WHERE cache_key = ?1
                       ORDER BY created_at_ms DESC, id DESC
                       LIMIT ?2
                   )",
                params![key, MAX_SNAPSHOTS_PER_KEY],
            )
            .map_err(storage_err)?;
        }

        tx.commit().map_err(storage_err)?;
        Ok(())
    }

    /// Returns up to two most recent `(payload_json, created_at_ms)` snapshots for `key` (newest first).
    pub fn snapshots_latest_pair(&self, key: &str) -> Result<Vec<(String, i64)>, WordstatError> {
        let conn = self.lock_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT payload_json, created_at_ms FROM response_snapshots
                 WHERE cache_key = ?1
                 ORDER BY created_at_ms DESC, id DESC
                 LIMIT 2",
            )
            .map_err(storage_err)?;
        let rows = stmt
            .query_map(params![key], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(storage_err)?;
        let mut out = Vec::with_capacity(2);
        for item in rows {
            out.push(item.map_err(storage_err)?);
        }
        Ok(out)
    }

    /// Removes retained historical snapshots (all or matching `endpoint`).
    pub fn snapshots_clear(&self, endpoint: Option<&str>) -> Result<usize, WordstatError> {
        let conn = self.lock_conn()?;
        match endpoint {
            Some(ep) => conn
                .execute(
                    "DELETE FROM response_snapshots WHERE endpoint = ?1",
                    params![ep],
                )
                .map_err(storage_err),
            None => conn
                .execute("DELETE FROM response_snapshots", [])
                .map_err(storage_err),
        }
    }

    /// Removes expired rows from `response_cache`, returning deleted row count.
    pub fn cache_prune(&self) -> Result<usize, WordstatError> {
        let now = self.clock.now_millis();
        let conn = self.lock_conn()?;
        conn.execute(
            "DELETE FROM response_cache WHERE expires_at_ms <= ?1",
            params![now],
        )
        .map_err(storage_err)
    }

    /// Clears all cached responses (or only rows matching `endpoint`).
    pub fn cache_clear(&self, endpoint: Option<&str>) -> Result<usize, WordstatError> {
        let conn = self.lock_conn()?;
        match endpoint {
            Some(ep) => conn
                .execute(
                    "DELETE FROM response_cache WHERE endpoint = ?1",
                    params![ep],
                )
                .map_err(storage_err),
            None => conn
                .execute("DELETE FROM response_cache", [])
                .map_err(storage_err),
        }
    }

    /// Returns detailed statistics for `response_cache`.
    pub fn cache_stats(&self) -> Result<CacheStats, WordstatError> {
        let now = self.clock.now_millis();
        let conn = self.lock_conn()?;
        let (total_entries, active_entries, total_bytes): (i64, i64, i64) = conn
            .query_row(
                "SELECT COUNT(*),
                        COALESCE(SUM(CASE WHEN expires_at_ms > ?1 THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(LENGTH(CAST(payload_json AS BLOB))), 0)
                 FROM response_cache",
                params![now],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(storage_err)?;

        let mut stmt = conn
            .prepare("SELECT endpoint, COUNT(*) FROM response_cache GROUP BY endpoint")
            .map_err(storage_err)?;
        let mut by_endpoint = BTreeMap::new();
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
            .map_err(storage_err)?;
        for item in rows {
            let (ep, count) = item.map_err(storage_err)?;
            by_endpoint.insert(ep, usize::try_from(count).unwrap_or(0));
        }

        let snapshot_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM response_snapshots", [], |r| r.get(0))
            .map_err(storage_err)?;

        let total = usize::try_from(total_entries).unwrap_or(0);
        let active = usize::try_from(active_entries).unwrap_or(0);
        let snapshot_entries = usize::try_from(snapshot_count).unwrap_or(0);
        Ok(CacheStats {
            total_entries: total,
            active_entries: active,
            expired_entries: total.saturating_sub(active),
            total_bytes,
            snapshot_entries,
            by_endpoint,
        })
    }

    /// Atomically reserves `cost_kopecks` against optional hourly/daily limits inside `BEGIN IMMEDIATE`.
    pub fn budget_reserve(
        &self,
        folder_id: &str,
        method: &str,
        cost_kopecks: i64,
        caps: Option<BudgetConfig>,
    ) -> Result<String, WordstatError> {
        let now = self.clock.now_millis();
        let folder_hash = hash_str(folder_id);
        let seq = self.seq.fetch_add(1, Ordering::Relaxed);
        let attempt_id = format!("{now}-{seq}");

        let mut conn = self.lock_conn()?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(storage_err)?;

        if let Some(limit) = caps {
            let spent_hour = sum_since(&tx, &folder_hash, now - 3_600_000)?;
            if spent_hour + cost_kopecks > limit.max_kopecks_per_hour {
                return Err(WordstatError::BudgetExceeded {
                    period: BudgetPeriod::Hour,
                    spent_kopecks: spent_hour,
                    limit_kopecks: limit.max_kopecks_per_hour,
                });
            }
            let spent_day = sum_since(&tx, &folder_hash, now - 86_400_000)?;
            if spent_day + cost_kopecks > limit.max_kopecks_per_day {
                return Err(WordstatError::BudgetExceeded {
                    period: BudgetPeriod::Day,
                    spent_kopecks: spent_day,
                    limit_kopecks: limit.max_kopecks_per_day,
                });
            }
        }

        tx.execute(
            "INSERT INTO budget_ledger (id, folder_hash, method, cost_kopecks, state, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                attempt_id,
                folder_hash,
                method,
                cost_kopecks,
                LedgerState::Reserved.as_str(),
                now
            ],
        )
        .map_err(storage_err)?;
        tx.commit().map_err(storage_err)?;
        Ok(attempt_id)
    }

    /// Updates a `reserved` ledger row to `succeeded` or `failed_unknown`.
    pub fn budget_mark(&self, attempt_id: &str, state: LedgerState) -> Result<(), WordstatError> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE budget_ledger SET state = ?1 WHERE id = ?2 AND state = 'reserved'",
            params![state.as_str(), attempt_id],
        )
        .map_err(storage_err)?;
        Ok(())
    }

    /// Reads rolling hourly and daily spend metrics (for a folder or across all folders).
    pub fn budget_status(
        &self,
        folder_id: Option<&str>,
        caps: Option<BudgetConfig>,
    ) -> Result<BudgetStatus, WordstatError> {
        let now = self.clock.now_millis();
        let conn = self.lock_conn()?;
        let hour_cutoff = now - 3_600_000;
        let day_cutoff = now - 86_400_000;

        let folder_hash = folder_id.map(hash_str);
        let (spent_hour_kopecks, spent_day_kopecks) = match folder_hash.as_deref() {
            Some(fhash) => (
                sum_since(&conn, fhash, hour_cutoff)?,
                sum_since(&conn, fhash, day_cutoff)?,
            ),
            None => (
                sum_since_all(&conn, hour_cutoff)?,
                sum_since_all(&conn, day_cutoff)?,
            ),
        };

        let mut attempts_24h_by_state = BTreeMap::new();
        if let Some(fhash) = folder_hash.as_deref() {
            let mut stmt = conn
                .prepare(
                    "SELECT state, COUNT(*) FROM budget_ledger
                     WHERE folder_hash = ?1 AND created_at_ms > ?2
                     GROUP BY state",
                )
                .map_err(storage_err)?;
            collect_state_counts(
                stmt.query_map(params![fhash, day_cutoff], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                }),
                &mut attempts_24h_by_state,
            )?;
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT state, COUNT(*) FROM budget_ledger
                     WHERE created_at_ms > ?1
                     GROUP BY state",
                )
                .map_err(storage_err)?;
            collect_state_counts(
                stmt.query_map(params![day_cutoff], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                }),
                &mut attempts_24h_by_state,
            )?;
        }

        Ok(BudgetStatus {
            spent_hour_kopecks,
            spent_day_kopecks,
            spent_hour_rub: spent_hour_kopecks as f64 / 100.0,
            spent_day_rub: spent_day_kopecks as f64 / 100.0,
            limit_hour_kopecks: caps.map(|c| c.max_kopecks_per_hour),
            limit_day_kopecks: caps.map(|c| c.max_kopecks_per_day),
            attempts_24h_by_state,
        })
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>, WordstatError> {
        self.conn.lock().map_err(|_| {
            WordstatError::Storage("Внутренняя блокировка SQLite повреждена".to_owned())
        })
    }
}

fn sum_since(conn: &Connection, folder_hash: &str, since_ms: i64) -> Result<i64, WordstatError> {
    conn.query_row(
        "SELECT COALESCE(SUM(cost_kopecks), 0) FROM budget_ledger
         WHERE folder_hash = ?1 AND created_at_ms > ?2",
        params![folder_hash, since_ms],
        |r| r.get(0),
    )
    .map_err(storage_err)
}

fn sum_since_all(conn: &Connection, since_ms: i64) -> Result<i64, WordstatError> {
    conn.query_row(
        "SELECT COALESCE(SUM(cost_kopecks), 0) FROM budget_ledger WHERE created_at_ms > ?1",
        params![since_ms],
        |r| r.get(0),
    )
    .map_err(storage_err)
}

struct HashWriter<'a>(&'a mut Sha256);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn collect_state_counts(
    rows: rusqlite::Result<
        rusqlite::MappedRows<'_, impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<(String, i64)>>,
    >,
    out: &mut BTreeMap<String, i64>,
) -> Result<(), WordstatError> {
    for row in rows.map_err(storage_err)? {
        let (st, cnt) = row.map_err(storage_err)?;
        out.insert(st, cnt);
    }
    Ok(())
}

fn hash_canonical_json(val: &Value, skip_folder_id: bool, writer: &mut HashWriter<'_>) {
    use std::io::Write as _;
    match val {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map
                .iter()
                .filter(|(k, _)| !(skip_folder_id && k.as_str() == "folderId"))
                .collect();
            entries.sort_by_key(|(k, _)| *k);
            let _ = writer.write_all(b"{");
            for (idx, (k, v)) in entries.into_iter().enumerate() {
                if idx > 0 {
                    let _ = writer.write_all(b",");
                }
                let _ = serde_json::to_writer(&mut *writer, k);
                let _ = writer.write_all(b":");
                hash_canonical_json(v, false, writer);
            }
            let _ = writer.write_all(b"}");
        }
        Value::Array(arr) => {
            let _ = writer.write_all(b"[");
            for (idx, item) in arr.iter().enumerate() {
                if idx > 0 {
                    let _ = writer.write_all(b",");
                }
                hash_canonical_json(item, false, writer);
            }
            let _ = writer.write_all(b"]");
        }
        other => {
            let _ = serde_json::to_writer(&mut *writer, other);
        }
    }
}

fn hash_str(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex_lower(&hasher.finalize())
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn storage_err(err: rusqlite::Error) -> WordstatError {
    WordstatError::Storage(err.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use serde_json::json;

    use super::*;

    struct TestClock(AtomicI64);
    impl Clock for TestClock {
        fn now_millis(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
        fn sleep(
            &self,
            _ms: u64,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + '_>> {
            Box::pin(async {})
        }
    }

    #[test]
    fn canonical_cache_key_ignores_folder_and_key_order() {
        let a = json!({
            "phrase": "авто",
            "numPhrases": 50,
            "folderId": "f1",
            "devices": ["DEVICE_PHONE", "DEVICE_DESKTOP"],
            "nested": { "b": 2, "a": 1 }
        });
        let b = json!({
            "nested": { "a": 1, "b": 2 },
            "numPhrases": 50,
            "folderId": "f2",
            "devices": ["DEVICE_PHONE", "DEVICE_DESKTOP"],
            "phrase": "авто"
        });
        assert_eq!(
            StateStore::canonical_cache_key("v2/wordstat/topRequests", &a),
            StateStore::canonical_cache_key("v2/wordstat/topRequests", &b)
        );
    }

    #[test]
    fn cache_ttl_stats_prune_and_clear_work() {
        let clock = Arc::new(TestClock(AtomicI64::new(1_000_000)));
        let store = StateStore::open_in_memory(clock.clone()).expect("open");

        store
            .cache_put("k1", "v2/wordstat/topRequests", "{\"ok\":1}", 10)
            .expect("put1");
        store
            .cache_put("k2", "v2/wordstat/dynamics", "{\"ok\":2}", 100)
            .expect("put2");
        assert_eq!(
            store.cache_get("k1").expect("get1").as_deref(),
            Some("{\"ok\":1}")
        );
        assert!(store.cache_has_fresh("k1").expect("fresh1"));
        assert!(!store.cache_has_fresh("missing").expect("fresh missing"));

        clock.0.fetch_add(20_000, Ordering::SeqCst);
        assert!(!store.cache_has_fresh("k1").expect("expired fresh"));
        let stats = store.cache_stats().expect("stats");
        assert_eq!(stats.total_entries, 2);
        assert_eq!(stats.active_entries, 1);
        assert_eq!(stats.expired_entries, 1);

        assert_eq!(store.cache_get("k1").expect("expired"), None);
        store
            .cache_put("k3", "v2/wordstat/topRequests", "{\"ok\":3}", 10)
            .expect("put3");
        clock.0.fetch_add(20_000, Ordering::SeqCst);
        assert_eq!(store.cache_prune().expect("prune"), 1);
        assert_eq!(
            store
                .cache_clear(Some("v2/wordstat/dynamics"))
                .expect("clear ep"),
            1
        );
        assert_eq!(store.cache_clear(None).expect("clear all"), 0);
        assert_eq!(stats.snapshot_entries, 1);

        for idx in 0..25_i64 {
            clock.0.fetch_add(1_000, Ordering::SeqCst);
            store
                .cache_put(
                    "k-snap",
                    "v2/wordstat/topRequests",
                    &format!("{{\"seq\":{idx}}}"),
                    60,
                )
                .expect("put snap");
        }
        let pair = store.snapshots_latest_pair("k-snap").expect("pair");
        assert_eq!(pair.len(), 2);
        assert!(pair[0].0.contains("24"));
        assert!(pair[1].0.contains("23"));
        let all_stats = store.cache_stats().expect("stats after snaps");
        assert_eq!(all_stats.snapshot_entries, 22);
        assert_eq!(store.cache_prune().expect("prune keeps snapshots"), 0);
        assert_eq!(store.cache_clear(None).expect("clear cache keeps snaps"), 1);
        assert_eq!(
            store
                .snapshots_clear(Some("v2/wordstat/regions"))
                .expect("clear regions snaps"),
            0
        );
        assert_eq!(store.snapshots_clear(None).expect("clear all snaps"), 22);
    }

    #[test]
    fn budget_ledger_enforces_hourly_and_daily_caps() {
        let clock = Arc::new(TestClock(AtomicI64::new(100_000_000)));
        let store = StateStore::open_in_memory(clock.clone()).expect("open");
        let caps = Some(BudgetConfig {
            max_kopecks_per_hour: 4,
            max_kopecks_per_day: 6,
        });

        let a1 = store.budget_reserve("fld1", "GetTop", 2, caps).expect("r1");
        store.budget_mark(&a1, LedgerState::Succeeded).expect("m1");
        let a2 = store.budget_reserve("fld1", "GetTop", 2, caps).expect("r2");
        store
            .budget_mark(&a2, LedgerState::FailedUnknown)
            .expect("m2");

        let hour_err = store
            .budget_reserve("fld1", "GetTop", 2, caps)
            .expect_err("hour cap");
        assert!(matches!(
            hour_err,
            WordstatError::BudgetExceeded {
                period: BudgetPeriod::Hour,
                ..
            }
        ));

        clock.0.fetch_add(4_000_000, Ordering::SeqCst);
        let a3 = store.budget_reserve("fld1", "GetTop", 2, caps).expect("r3");
        store.budget_mark(&a3, LedgerState::Succeeded).expect("m3");

        let day_err = store
            .budget_reserve("fld1", "GetTop", 2, caps)
            .expect_err("day cap");
        assert!(matches!(
            day_err,
            WordstatError::BudgetExceeded {
                period: BudgetPeriod::Day,
                ..
            }
        ));

        let status = store.budget_status(Some("fld1"), caps).expect("status");
        assert_eq!(status.spent_hour_kopecks, 2);
        assert_eq!(status.spent_day_kopecks, 6);
        assert_eq!(status.attempts_24h_by_state.get("succeeded"), Some(&2));
        assert_eq!(status.attempts_24h_by_state.get("failed_unknown"), Some(&1));

        let all_status = store.budget_status(None, caps).expect("all status");
        assert_eq!(all_status.spent_day_kopecks, 6);
    }
}
