use std::{collections::HashMap, fmt, sync::Arc, time::Duration as StdDuration};

use chrono::{DateTime, Duration, Utc};
use redis::{
    AsyncCommands, ExistenceCheck, FromRedisValue, SetExpiry, SetOptions, aio::ConnectionManager,
};
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::RwLock;

use crate::{
    core::error::{AppError, AppResult},
    models::magma::StoredToken,
};

// CF-01: MAGMA daily quota resets at 00:00 UTC; keep each daily bucket alive for ~25 hours.
const DAILY_QUOTA_TTL_SECS: u64 = 90_000;
const MAX_MEMORY_TTL_SECS: u64 = 365 * 24 * 60 * 60 * 10;
const MAX_MEMORY_ENTRIES: usize = 4_096;
const TOKEN_KEY_PREFIX: &str = "magma:token:";
const BACKOFF_KEY_PREFIX: &str = "magma:backoff:";
const REDIS_RECONNECT_RETRY_TIMEOUT: StdDuration = StdDuration::from_secs(2);

#[derive(Clone)]
pub struct RedisCache {
    backend: CacheBackend,
}

#[derive(Clone)]
enum CacheBackend {
    Redis(Box<ConnectionManager>),
    Memory(Arc<RwLock<MemoryCache>>),
}

struct MemoryEntry {
    bytes: Vec<u8>,
    expires_at: DateTime<Utc>,
}

struct CounterEntry {
    value: u64,
    expires_at: DateTime<Utc>,
}

struct MemoryCache {
    entries: HashMap<String, MemoryEntry>,
    counters: HashMap<String, CounterEntry>,
    max_entries: usize,
}

impl Default for MemoryCache {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            counters: HashMap::new(),
            max_entries: MAX_MEMORY_ENTRIES,
        }
    }
}

impl MemoryCache {
    fn insert_entry(
        &mut self,
        key: &str,
        bytes: Vec<u8>,
        now: DateTime<Utc>,
        expires_at: DateTime<Utc>,
    ) {
        if !self.entries.contains_key(key) && self.entries.len() >= self.max_entries {
            self.entries.retain(|_, entry| entry.expires_at > now);

            while self.entries.len() >= self.max_entries {
                let victim = self
                    .entries
                    .iter()
                    .filter(|(k, _)| !is_critical_key(k))
                    .min_by_key(|(_, entry)| entry.expires_at)
                    .map(|(k, _)| k.clone());

                match victim {
                    Some(victim_key) => {
                        self.entries.remove(&victim_key);
                    }
                    None if !is_critical_key(key) => {
                        tracing::warn!(
                            key,
                            max_entries = self.max_entries,
                            "memory cache at capacity with critical keys; skipping non-critical entry"
                        );
                        return;
                    }
                    None => break,
                }
            }
        }

        self.entries
            .insert(key.to_owned(), MemoryEntry { bytes, expires_at });
    }
}

impl fmt::Debug for RedisCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedisCache")
            .field("redis_connected", &self.is_redis_connected())
            .finish()
    }
}

impl RedisCache {
    pub async fn connect(redis_url: Option<&str>) -> AppResult<Self> {
        let Some(url) = redis_url.map(str::trim).filter(|u| !u.is_empty()) else {
            tracing::info!("redis url not configured; using in-memory TTL cache");
            return Ok(Self::new_in_memory());
        };

        let client = redis::Client::open(url)
            .map_err(|err| AppError::Storage(format!("failed to open redis client: {err}")))?;
        let manager = ConnectionManager::new(client)
            .await
            .map_err(|err| AppError::Storage(format!("failed to connect to redis: {err}")))?;

        tracing::info!("connected to redis cache");
        Ok(Self {
            backend: CacheBackend::Redis(Box::new(manager)),
        })
    }

    pub fn new_in_memory() -> Self {
        Self {
            backend: CacheBackend::Memory(Arc::new(RwLock::new(MemoryCache::default()))),
        }
    }

    pub fn is_redis_connected(&self) -> bool {
        matches!(self.backend, CacheBackend::Redis(_))
    }

    pub async fn get_json<T: DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>> {
        let Some(bytes) = self.get_bytes(key).await? else {
            return Ok(None);
        };

        let value = serde_json::from_slice(&bytes).map_err(|err| {
            AppError::Storage(format!(
                "failed to deserialize cached json for key '{key}': {err}"
            ))
        })?;
        Ok(Some(value))
    }

    pub async fn set_json_ex<T: Serialize + Sync>(
        &self,
        key: &str,
        value: &T,
        ttl_secs: u64,
    ) -> AppResult<()> {
        let bytes = serde_json::to_vec(value).map_err(|err| {
            AppError::Storage(format!(
                "failed to serialize json for cache key '{key}': {err}"
            ))
        })?;
        self.set_bytes_ex(key, &bytes, ttl_secs).await
    }

    pub async fn get_bytes(&self, key: &str) -> AppResult<Option<Vec<u8>>> {
        match &self.backend {
            CacheBackend::Redis(conn) => {
                let mut conn = conn.as_ref().clone();
                let value = redis_get(&mut conn, key).await.map_err(|err| {
                    AppError::Storage(format!("redis GET failed for key '{key}': {err}"))
                })?;
                Ok(value)
            }
            CacheBackend::Memory(store) => {
                let now = Utc::now();
                {
                    let guard = store.read().await;
                    match guard.entries.get(key) {
                        None => return Ok(None),
                        Some(entry) if entry.expires_at > now => {
                            return Ok(Some(entry.bytes.clone()));
                        }
                        Some(_) => {}
                    }
                }

                // Lazily evict expired entries while re-checking against concurrent refreshes.
                let mut guard = store.write().await;
                if let Some(bytes) = guard
                    .entries
                    .get(key)
                    .filter(|entry| entry.expires_at > Utc::now())
                    .map(|entry| entry.bytes.clone())
                {
                    return Ok(Some(bytes));
                }
                guard.entries.remove(key);
                Ok(None)
            }
        }
    }

    pub async fn set_bytes_ex(&self, key: &str, bytes: &[u8], ttl_secs: u64) -> AppResult<()> {
        let ttl = clamp_ttl_secs(ttl_secs);
        match &self.backend {
            CacheBackend::Redis(conn) => {
                let mut conn = conn.as_ref().clone();
                let result: redis::RedisResult<()> = conn.set_ex(key, bytes, ttl).await;
                let result = match result {
                    Err(err) if err.is_connection_dropped() => {
                        // A lost reply may follow a successful write. Fill a missing key only,
                        // so reconnecting cannot overwrite a value published in the meantime.
                        let options = SetOptions::default()
                            .conditional_set(ExistenceCheck::NX)
                            .with_expiration(SetExpiry::EX(ttl));
                        tokio::time::timeout(
                            REDIS_RECONNECT_RETRY_TIMEOUT,
                            conn.set_options::<_, _, Option<()>>(key, bytes, options),
                        )
                        .await
                        .unwrap_or(Err(err))
                        .map(|_| ())
                    }
                    result => result,
                };
                result.map_err(|err| {
                    AppError::Storage(format!("redis SETEX failed for key '{key}': {err}"))
                })
            }
            CacheBackend::Memory(store) => {
                let now = Utc::now();
                let expires_at = compute_expires_at(now, ttl);
                let mut guard = store.write().await;
                guard.insert_entry(key, bytes.to_vec(), now, expires_at);
                Ok(())
            }
        }
    }

    pub async fn get_token(&self, app_id: &str) -> AppResult<Option<StoredToken>> {
        self.get_json(&token_key(app_id)).await
    }

    pub async fn set_token_ex(&self, token: &StoredToken, ttl_secs: u64) -> AppResult<()> {
        self.set_json_ex(&token_key(&token.app_id), token, ttl_secs)
            .await
    }

    pub async fn get_backoff_until(&self, key: &str) -> AppResult<Option<DateTime<Utc>>> {
        self.get_json(&backoff_key(key)).await
    }

    pub async fn set_backoff_until(&self, key: &str, until: DateTime<Utc>) -> AppResult<()> {
        let ttl_secs = compute_backoff_ttl_secs(Utc::now(), until);
        self.set_json_ex(&backoff_key(key), &until, ttl_secs).await
    }

    pub async fn incr_daily_quota(&self) -> AppResult<u64> {
        let now = Utc::now();
        let key = daily_quota_key(now);

        match &self.backend {
            CacheBackend::Redis(conn) => {
                let mut conn = conn.as_ref().clone();
                let mut pipe = redis::pipe();
                pipe.atomic()
                    .incr(key.as_str(), 1_u64)
                    .expire(key.as_str(), DAILY_QUOTA_TTL_SECS as i64)
                    .ignore();
                let (count,): (u64,) = pipe.query_async(&mut conn).await.map_err(|err| {
                    AppError::Storage(format!(
                        "redis quota pipeline failed for key '{key}': {err}"
                    ))
                })?;
                Ok(count)
            }
            CacheBackend::Memory(store) => {
                let mut guard = store.write().await;
                guard.counters.retain(|_, entry| entry.expires_at > now);
                let expires_at = compute_expires_at(now, DAILY_QUOTA_TTL_SECS);
                let entry = guard.counters.entry(key).or_insert(CounterEntry {
                    value: 0,
                    expires_at,
                });
                entry.value = entry.value.saturating_add(1);
                Ok(entry.value)
            }
        }
    }

    pub async fn get_daily_quota(&self) -> AppResult<u64> {
        let now = Utc::now();
        let key = daily_quota_key(now);

        match &self.backend {
            CacheBackend::Redis(conn) => {
                let mut conn = conn.as_ref().clone();
                let count: Option<u64> = redis_get(&mut conn, &key).await.map_err(|err| {
                    AppError::Storage(format!("redis GET failed for key '{key}': {err}"))
                })?;
                Ok(count.unwrap_or(0))
            }
            CacheBackend::Memory(store) => {
                {
                    let guard = store.read().await;
                    match guard.counters.get(&key) {
                        None => return Ok(0),
                        Some(entry) if entry.expires_at > now => return Ok(entry.value),
                        Some(_) => {}
                    }
                }

                let mut guard = store.write().await;
                if let Some(value) = guard
                    .counters
                    .get(&key)
                    .filter(|entry| entry.expires_at > Utc::now())
                    .map(|entry| entry.value)
                {
                    return Ok(value);
                }
                guard.counters.remove(&key);
                Ok(0)
            }
        }
    }
}

async fn redis_get<T: FromRedisValue>(
    conn: &mut ConnectionManager,
    key: &str,
) -> redis::RedisResult<T> {
    match conn.get(key).await {
        Err(err) if err.is_connection_dropped() => {
            tokio::time::timeout(REDIS_RECONNECT_RETRY_TIMEOUT, conn.get(key))
                .await
                .unwrap_or(Err(err))
        }
        result => result,
    }
}

fn clamp_ttl_secs(ttl_secs: u64) -> u64 {
    ttl_secs.max(1)
}

fn compute_expires_at(now: DateTime<Utc>, ttl_secs: u64) -> DateTime<Utc> {
    let clamped = clamp_ttl_secs(ttl_secs).min(MAX_MEMORY_TTL_SECS) as i64;
    now + Duration::seconds(clamped)
}

fn compute_backoff_ttl_secs(now: DateTime<Utc>, until: DateTime<Utc>) -> u64 {
    let remaining = until - now;
    if remaining <= Duration::zero() {
        return 1;
    }

    let extra_sec = i64::from(remaining.subsec_nanos() > 0);
    remaining.num_seconds().saturating_add(extra_sec).max(1) as u64
}

fn token_key(app_id: &str) -> String {
    format!("{TOKEN_KEY_PREFIX}{app_id}")
}

fn backoff_key(key: &str) -> String {
    format!("{BACKOFF_KEY_PREFIX}{key}")
}

fn is_critical_key(key: &str) -> bool {
    key.starts_with(TOKEN_KEY_PREFIX) || key.starts_with(BACKOFF_KEY_PREFIX)
}

fn daily_quota_key(now: DateTime<Utc>) -> String {
    format!("magma:quota:{}", now.format("%Y-%m-%d"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SamplePayload {
        code: String,
        level: u8,
    }

    #[tokio::test]
    async fn connect_without_url_uses_in_memory_fallback() {
        let none_cache = RedisCache::connect(None).await.expect("in-memory fallback");
        assert!(!none_cache.is_redis_connected());

        let blank_cache = RedisCache::connect(Some("   "))
            .await
            .expect("blank url falls back to in-memory");
        assert!(!blank_cache.is_redis_connected());

        let mem_cache = RedisCache::new_in_memory();
        assert!(!mem_cache.is_redis_connected());
    }

    #[tokio::test]
    async fn json_cache_round_trip_and_error_handling() {
        let cache = RedisCache::new_in_memory();
        assert_eq!(
            cache
                .get_json::<SamplePayload>("missing")
                .await
                .expect("missing lookup"),
            None
        );

        let payload = SamplePayload {
            code: "SMR".to_owned(),
            level: 3,
        };
        cache
            .set_json_ex("volcano:smr", &payload, 60)
            .await
            .expect("json write");
        assert_eq!(
            cache
                .get_json::<SamplePayload>("volcano:smr")
                .await
                .expect("json read"),
            Some(payload.clone())
        );

        // Zero TTL clamps to 1s so immediate reads succeed.
        cache
            .set_json_ex("volcano:clamped", &payload, 0)
            .await
            .expect("clamped json write");
        assert_eq!(
            cache
                .get_json::<SamplePayload>("volcano:clamped")
                .await
                .expect("clamped json read"),
            Some(payload)
        );

        // Malformed JSON bytes surface as AppError::Storage.
        cache
            .set_bytes_ex("volcano:bad", b"{not-json", 60)
            .await
            .expect("raw write");
        let err = cache
            .get_json::<SamplePayload>("volcano:bad")
            .await
            .expect_err("invalid json should fail");
        assert_eq!(err.error_code(), "STORAGE_ERROR");
    }

    #[tokio::test]
    async fn bytes_cache_round_trip_and_lazy_eviction() {
        let cache = RedisCache::new_in_memory();
        let raw = vec![0x00, 0xFF, 0x10, 0xAB, 0x42];

        assert_eq!(cache.get_bytes("blob:1").await.expect("miss"), None);
        cache
            .set_bytes_ex("blob:1", &raw, 120)
            .await
            .expect("bytes write");
        assert_eq!(cache.get_bytes("blob:1").await.expect("hit"), Some(raw));

        // Force expiration and confirm read lazily evicts the entry.
        if let CacheBackend::Memory(store) = &cache.backend {
            let mut guard = store.write().await;
            let entry = guard.entries.get_mut("blob:1").expect("stored entry");
            entry.expires_at = Utc::now() - Duration::seconds(5);
        }

        assert_eq!(cache.get_bytes("blob:1").await.expect("expired read"), None);
        if let CacheBackend::Memory(store) = &cache.backend {
            assert!(!store.read().await.entries.contains_key("blob:1"));
        }
    }

    #[tokio::test]
    async fn token_storage_round_trip_uses_expected_key() {
        let cache = RedisCache::new_in_memory();
        assert!(
            cache
                .get_token("sigap-rute")
                .await
                .expect("missing token")
                .is_none()
        );

        let expired_at = DateTime::parse_from_rfc3339("2028-04-09T00:00:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let backoff_until = DateTime::parse_from_rfc3339("2026-12-10T10:00:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let stored = StoredToken {
            app_id: "sigap-rute".to_owned(),
            token: "secret-jwt".to_owned(),
            token_type: "Bearer".to_owned(),
            expired_at,
            backoff_until: Some(backoff_until),
        };

        cache
            .set_token_ex(&stored, 3600)
            .await
            .expect("token write");

        let loaded = cache
            .get_token("sigap-rute")
            .await
            .expect("token read")
            .expect("token should exist");
        assert_eq!(loaded.app_id, "sigap-rute");
        assert_eq!(loaded.token, "secret-jwt");
        assert_eq!(loaded.token_type, "Bearer");
        assert_eq!(loaded.expired_at, expired_at);
        assert_eq!(loaded.backoff_until, Some(backoff_until));

        let by_raw_key = cache
            .get_json::<StoredToken>("magma:token:sigap-rute")
            .await
            .expect("raw token key lookup");
        assert!(by_raw_key.is_some());
    }

    #[tokio::test]
    async fn backoff_storage_round_trip_and_past_timestamp_clamping() {
        let cache = RedisCache::new_in_memory();
        assert_eq!(
            cache
                .get_backoff_until("login")
                .await
                .expect("missing backoff"),
            None
        );

        let until = Utc::now() + Duration::seconds(90);
        cache
            .set_backoff_until("login", until)
            .await
            .expect("backoff write");
        assert_eq!(
            cache
                .get_backoff_until("login")
                .await
                .expect("backoff read"),
            Some(until)
        );
        assert_eq!(
            cache
                .get_json::<DateTime<Utc>>("magma:backoff:login")
                .await
                .expect("raw backoff key lookup"),
            Some(until)
        );

        // Past timestamps clamp TTL to >= 1s instead of failing SETEX.
        let past = Utc::now() - Duration::seconds(30);
        cache
            .set_backoff_until("past", past)
            .await
            .expect("clamped backoff write");
        assert_eq!(
            cache
                .get_backoff_until("past")
                .await
                .expect("clamped backoff read"),
            Some(past)
        );
    }

    #[tokio::test]
    async fn daily_quota_increment_read_and_utc_key_format() {
        let cache = RedisCache::new_in_memory();
        assert_eq!(cache.get_daily_quota().await.expect("initial quota"), 0);

        assert_eq!(cache.incr_daily_quota().await.expect("first incr"), 1);
        assert_eq!(cache.incr_daily_quota().await.expect("second incr"), 2);
        assert_eq!(cache.incr_daily_quota().await.expect("third incr"), 3);
        assert_eq!(cache.get_daily_quota().await.expect("read after incr"), 3);

        let before_midnight = DateTime::parse_from_rfc3339("2026-12-10T23:59:59Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let at_midnight = DateTime::parse_from_rfc3339("2026-12-11T00:00:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        assert_eq!(daily_quota_key(before_midnight), "magma:quota:2026-12-10");
        assert_eq!(daily_quota_key(at_midnight), "magma:quota:2026-12-11");

        // Expired counter lazily evicts on read and restarts at 1 on next increment.
        let today_key = daily_quota_key(Utc::now());
        if let CacheBackend::Memory(store) = &cache.backend {
            let mut guard = store.write().await;
            let counter = guard.counters.get_mut(&today_key).expect("today counter");
            counter.expires_at = Utc::now() - Duration::seconds(5);
        }

        assert_eq!(cache.get_daily_quota().await.expect("expired quota"), 0);
        assert_eq!(cache.incr_daily_quota().await.expect("restarted quota"), 1);
    }

    #[tokio::test]
    async fn backoff_ttl_rounds_up_subsecond_remainders() {
        let now = DateTime::parse_from_rfc3339("2026-12-10T09:00:00.000Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);

        assert_eq!(
            compute_backoff_ttl_secs(now, now - Duration::seconds(15)),
            1
        );
        assert_eq!(compute_backoff_ttl_secs(now, now), 1);
        assert_eq!(
            compute_backoff_ttl_secs(now, now + Duration::nanoseconds(1)),
            1
        );
        assert_eq!(compute_backoff_ttl_secs(now, now + Duration::seconds(1)), 1);
        assert_eq!(
            compute_backoff_ttl_secs(now, now + Duration::seconds(1) + Duration::nanoseconds(1)),
            2
        );
        assert_eq!(
            compute_backoff_ttl_secs(now, now + Duration::milliseconds(59_500)),
            60
        );
        assert_eq!(
            compute_backoff_ttl_secs(now, now + Duration::seconds(60)),
            60
        );
        assert_eq!(
            compute_backoff_ttl_secs(now, now + Duration::milliseconds(60_001)),
            61
        );

        let cache = RedisCache::new_in_memory();
        let until = Utc::now() + Duration::milliseconds(2_250);
        cache
            .set_backoff_until("ceil-check", until)
            .await
            .expect("backoff write");

        if let CacheBackend::Memory(store) = &cache.backend {
            let guard = store.read().await;
            let entry = guard
                .entries
                .get("magma:backoff:ceil-check")
                .expect("stored backoff");
            assert!(entry.expires_at >= until);
        }
    }

    #[tokio::test]
    async fn memory_cache_cap_prunes_expired_and_preserves_critical_keys() {
        let expired_at = DateTime::parse_from_rfc3339("2028-04-09T00:00:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc);
        let token = StoredToken {
            app_id: "sigap-rute".to_owned(),
            token: "secret-jwt".to_owned(),
            token_type: "Bearer".to_owned(),
            expired_at,
            backoff_until: None,
        };

        // Prunes expired entries before evicting live entries.
        let prune_cache = RedisCache::new_in_memory();
        if let CacheBackend::Memory(store) = &prune_cache.backend {
            store.write().await.max_entries = 3;
        }
        prune_cache.set_bytes_ex("k1", b"1", 60).await.unwrap();
        prune_cache.set_bytes_ex("k2", b"2", 60).await.unwrap();
        prune_cache.set_bytes_ex("k3", b"3", 60).await.unwrap();
        if let CacheBackend::Memory(store) = &prune_cache.backend {
            let mut guard = store.write().await;
            guard.entries.get_mut("k1").unwrap().expires_at = Utc::now() - Duration::seconds(5);
        }
        prune_cache.set_bytes_ex("k4", b"4", 60).await.unwrap();
        assert_eq!(prune_cache.get_bytes("k1").await.unwrap(), None);
        assert_eq!(
            prune_cache.get_bytes("k2").await.unwrap(),
            Some(b"2".to_vec())
        );
        assert_eq!(
            prune_cache.get_bytes("k3").await.unwrap(),
            Some(b"3".to_vec())
        );
        assert_eq!(
            prune_cache.get_bytes("k4").await.unwrap(),
            Some(b"4".to_vec())
        );

        // Preserves critical token/backoff keys even when they expire earlier than non-critical keys.
        let cache = RedisCache::new_in_memory();
        if let CacheBackend::Memory(store) = &cache.backend {
            store.write().await.max_entries = 4;
        }
        let backoff_until = Utc::now() + Duration::seconds(45);
        cache.set_token_ex(&token, 30).await.unwrap();
        cache
            .set_backoff_until("login", backoff_until)
            .await
            .unwrap();
        cache
            .set_bytes_ex("wms:later", b"later", 600)
            .await
            .unwrap();
        cache
            .set_bytes_ex("wms:earlier", b"earlier", 120)
            .await
            .unwrap();

        cache.set_bytes_ex("wms:new", b"new", 900).await.unwrap();

        assert!(cache.get_token("sigap-rute").await.unwrap().is_some());
        assert_eq!(
            cache.get_backoff_until("login").await.unwrap(),
            Some(backoff_until)
        );
        assert_eq!(cache.get_bytes("wms:earlier").await.unwrap(), None);
        assert_eq!(
            cache.get_bytes("wms:later").await.unwrap(),
            Some(b"later".to_vec())
        );
        assert_eq!(
            cache.get_bytes("wms:new").await.unwrap(),
            Some(b"new".to_vec())
        );

        // When full of critical keys, skips non-critical writes but still stores critical keys.
        let critical_only = RedisCache::new_in_memory();
        if let CacheBackend::Memory(store) = &critical_only.backend {
            store.write().await.max_entries = 2;
        }
        critical_only.set_token_ex(&token, 300).await.unwrap();
        critical_only
            .set_backoff_until("login", backoff_until)
            .await
            .unwrap();

        critical_only
            .set_bytes_ex("wms:skipped", b"skip", 300)
            .await
            .unwrap();
        assert_eq!(critical_only.get_bytes("wms:skipped").await.unwrap(), None);
        assert!(
            critical_only
                .get_token("sigap-rute")
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            critical_only.get_backoff_until("login").await.unwrap(),
            Some(backoff_until)
        );

        let second_backoff = Utc::now() + Duration::seconds(45);
        critical_only
            .set_backoff_until("var", second_backoff)
            .await
            .unwrap();
        assert!(
            critical_only
                .get_token("sigap-rute")
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            critical_only.get_backoff_until("login").await.unwrap(),
            Some(backoff_until)
        );
        assert_eq!(
            critical_only.get_backoff_until("var").await.unwrap(),
            Some(second_backoff)
        );

        // Default MAX_MEMORY_ENTRIES cap holds under bulk non-critical writes while preserving critical keys.
        let bulk = RedisCache::new_in_memory();
        bulk.set_token_ex(&token, 30).await.unwrap();
        bulk.set_backoff_until("login", backoff_until)
            .await
            .unwrap();
        for i in 0..(MAX_MEMORY_ENTRIES + 5) {
            bulk.set_bytes_ex(&format!("wms:tile:{i}"), b"tile", 300)
                .await
                .unwrap();
        }
        if let CacheBackend::Memory(store) = &bulk.backend {
            assert_eq!(store.read().await.entries.len(), MAX_MEMORY_ENTRIES);
        }
        assert!(bulk.get_token("sigap-rute").await.unwrap().is_some());
        assert_eq!(
            bulk.get_backoff_until("login").await.unwrap(),
            Some(backoff_until)
        );
    }
}
