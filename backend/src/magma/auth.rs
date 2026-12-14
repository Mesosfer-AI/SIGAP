use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use http::StatusCode;
use http::header::{HeaderMap, RETRY_AFTER};
use jiff::{SignedDuration as Duration, Timestamp};
use serde::Serialize;
use tokio::sync::{Mutex, RwLock};
use utoipa::ToSchema;

use crate::config::AppConfig;
use crate::core::error::{AppError, AppResult};
use crate::models::magma::{LoginResponse, StoredToken};
use crate::storage::postgres::PgStore;
use crate::storage::redis_cache::RedisCache;

const LOGIN_BACKOFF_KEY: &str = "login";
const TOKEN_EXPIRY_SAFETY_MARGIN_MINUTES: i64 = 5;
const DEFAULT_RETRY_AFTER_SECS: u64 = 3600;
const AUTH_FAILURE_BACKOFF_SECS: u64 = 300;
const MAX_BACKOFF_SECS: u64 = 365 * 86_400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TokenStatus {
    MissingCredentials,
    Valid {
        #[schema(value_type = String, format = DateTime)]
        expires_at: Timestamp,
    },
    Backoff {
        retry_after_secs: u64,
    },
    Uninitialized,
}

#[derive(Clone)]
pub struct TokenManager {
    config: AppConfig,
    http: reqwest::Client,
    pg: Arc<PgStore>,
    cache: Arc<RedisCache>,
    memory_token: Arc<RwLock<Option<StoredToken>>>,
    memory_backoff_until: Arc<RwLock<Option<Timestamp>>>,
    refresh_lock: Arc<Mutex<()>>,
    refresh_generation: Arc<AtomicU64>,
}

impl fmt::Debug for TokenManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenManager")
            .field("magma_base_url", &self.config.magma_base_url)
            .field("has_credentials", &self.config.has_magma_credentials())
            .finish()
    }
}

impl TokenManager {
    pub fn new(
        config: AppConfig,
        http: reqwest::Client,
        pg: Arc<PgStore>,
        cache: Arc<RedisCache>,
    ) -> Self {
        Self {
            config,
            http,
            pg,
            cache,
            memory_token: Arc::new(RwLock::new(None)),
            memory_backoff_until: Arc::new(RwLock::new(None)),
            refresh_lock: Arc::new(Mutex::new(())),
            refresh_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub async fn get_valid_token(&self) -> AppResult<String> {
        let (app_id, secret_key) = self.credentials()?;

        if let Some(stored) = self.lookup_valid_token(app_id).await {
            return Ok(stored.token);
        }

        // CF-01: serialize login attempts so concurrent callers execute only one stakeholder login.
        let _guard = self.refresh_lock.lock().await;

        if let Some(stored) = self.lookup_valid_token(app_id).await {
            return Ok(stored.token);
        }

        self.ensure_not_in_backoff(app_id).await?;
        self.execute_login(app_id, secret_key).await
    }

    pub async fn force_refresh(&self) -> AppResult<String> {
        self.force_refresh_if_stale(None).await
    }

    pub async fn force_refresh_if_stale(&self, failed_token: Option<&str>) -> AppResult<String> {
        let (app_id, secret_key) = self.credentials()?;
        let failed_token = failed_token.map(str::trim).filter(|s| !s.is_empty());

        let seen_generation = self.refresh_generation.load(Ordering::Acquire);
        let observed_token = self
            .lookup_valid_token(app_id)
            .await
            .map(|stored| stored.token);

        if let Some(ft) = failed_token
            && let Some(current) = observed_token.as_deref()
            && current != ft
        {
            return Ok(current.to_owned());
        }

        let _guard = self.refresh_lock.lock().await;

        // Reuse the freshly minted token if another in-process task finished refreshing while we waited
        // or if the caller's rejected token has already been superseded.
        let generation_advanced =
            self.refresh_generation.load(Ordering::Acquire) != seen_generation;
        if let Some(fresh) = self.lookup_valid_token(app_id).await
            && (generation_advanced || failed_token.is_some_and(|ft| fresh.token != ft))
        {
            return Ok(fresh.token);
        }

        // Also check Redis/Postgres directly in case another BFF instance already rotated the token
        // while this process still cached the stale token in memory.
        let now = Timestamp::now();
        let stale_ref = failed_token.or(observed_token.as_deref());
        if let Some(fresh) = self.lookup_external_valid_token(app_id, now).await
            && stale_ref != Some(fresh.token.as_str())
        {
            *self.memory_token.write().await = Some(fresh.clone());
            return Ok(fresh.token);
        }

        self.ensure_not_in_backoff(app_id).await?;
        self.execute_login(app_id, secret_key).await
    }

    pub async fn status(&self) -> TokenStatus {
        if !self.config.has_magma_credentials() {
            return TokenStatus::MissingCredentials;
        }

        let Some(app_id) = self
            .config
            .magma_app_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return TokenStatus::MissingCredentials;
        };

        if let Some(token) = self.lookup_valid_token(app_id).await {
            return TokenStatus::Valid {
                expires_at: token.expired_at,
            };
        }

        let retry_after_secs = self.login_wait_secs(app_id).await;
        if retry_after_secs > 0 {
            return TokenStatus::Backoff { retry_after_secs };
        }
        TokenStatus::Uninitialized
    }

    fn credentials(&self) -> AppResult<(&str, &str)> {
        let app_id = self
            .config
            .magma_app_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let secret_key = self
            .config
            .magma_secret_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match (app_id, secret_key) {
            (Some(app_id), Some(secret_key)) => Ok((app_id, secret_key)),
            _ => Err(AppError::Unauthorized(
                "MAGMA credentials (MAGMA_APP_ID / MAGMA_SECRET_KEY) are not configured".to_owned(),
            )),
        }
    }

    async fn lookup_valid_token(&self, app_id: &str) -> Option<StoredToken> {
        let now = Timestamp::now();

        {
            let guard = self.memory_token.read().await;
            if let Some(token) = guard.as_ref()
                && token.app_id == app_id
                && is_token_valid(token, now)
            {
                return Some(token.clone());
            }
        }

        if let Some(token) = self.lookup_external_valid_token(app_id, now).await {
            *self.memory_token.write().await = Some(token.clone());
            return Some(token);
        }

        None
    }

    async fn lookup_external_valid_token(
        &self,
        app_id: &str,
        now: Timestamp,
    ) -> Option<StoredToken> {
        match self.cache.get_token(app_id).await {
            Ok(Some(token)) if token.app_id == app_id && is_token_valid(&token, now) => {
                return Some(token);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to load MAGMA token from redis cache"
                );
            }
        }

        match self.pg.load_token(app_id).await {
            Ok(Some(token)) if token.app_id == app_id && is_token_valid(&token, now) => {
                let ttl_secs = remaining_ttl_secs(token.expired_at, now);
                if let Err(err) = self.cache.set_token_ex(&token, ttl_secs).await {
                    tracing::warn!(
                        error = %err,
                        "failed to backfill MAGMA token into redis cache"
                    );
                }
                return Some(token);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to load MAGMA token from postgres"
                );
            }
        }

        None
    }

    async fn active_backoff_until(&self, app_id: &str, now: Timestamp) -> Option<Timestamp> {
        let mut latest: Option<Timestamp> = None;

        let mut consider = |candidate: Option<Timestamp>| {
            if let Some(until) = candidate.filter(|&dt| dt > now) {
                latest = Some(latest.map_or(until, |current| current.max(until)));
            }
        };

        {
            consider(*self.memory_backoff_until.read().await);
            let mem_token_backoff = self
                .memory_token
                .read()
                .await
                .as_ref()
                .filter(|token| token.app_id == app_id)
                .and_then(|token| token.backoff_until);
            consider(mem_token_backoff);
        }

        match self.cache.get_backoff_until(LOGIN_BACKOFF_KEY).await {
            Ok(until) => consider(until),
            Err(err) => {
                tracing::warn!(error = %err, "failed to load login backoff from redis cache");
            }
        }

        match self.cache.get_token(app_id).await {
            Ok(Some(token)) => consider(token.backoff_until),
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to load stored token backoff from redis cache"
                );
            }
        }

        match self.pg.load_token(app_id).await {
            Ok(Some(token)) => consider(token.backoff_until),
            Ok(None) => {}
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to load stored token backoff from postgres"
                );
            }
        }

        latest
    }

    async fn login_wait_secs(&self, app_id: &str) -> u64 {
        let now = Timestamp::now();
        let backoff = self
            .active_backoff_until(app_id, now)
            .await
            .and_then(|until| retry_after_secs_from(until, now))
            .unwrap_or_default();
        // reserve_login remains the authoritative atomic check before sending.
        match self.pg.login_wait_secs(app_id).await {
            Ok(window) => window.max(backoff),
            Err(err) => {
                tracing::warn!(error = %err, "failed to read MAGMA login window");
                backoff
            }
        }
    }

    async fn ensure_not_in_backoff(&self, app_id: &str) -> AppResult<()> {
        let retry_after_secs = self.login_wait_secs(app_id).await;
        if retry_after_secs > 0 {
            return Err(AppError::RateLimited {
                message: "MAGMA login is in rate-limit backoff; skipping login call".to_owned(),
                retry_after_secs,
            });
        }
        Ok(())
    }

    async fn execute_login(&self, app_id: &str, secret_key: &str) -> AppResult<String> {
        let base = self.config.magma_base_url.trim_end_matches('/');
        let url = format!("{base}/api/login/stakeholder");

        if !self.pg.reserve_login(app_id).await? {
            return Err(AppError::RateLimited {
                message: "MAGMA login already attempted within the last hour".to_owned(),
                retry_after_secs: self.pg.login_wait_secs(app_id).await?.max(1),
            });
        }
        tracing::info!("requesting MAGMA stakeholder token");

        // Strip URLs from reqwest errors so the secret_key query parameter is never leaked.
        let response = self
            .http
            .post(&url)
            .query(&[("app_id", app_id), ("secret_key", secret_key)])
            .send()
            .await
            .map_err(|err| {
                AppError::Upstream(format!("MAGMA login request failed: {}", err.without_url()))
            })?;

        let status = response.status();
        match status {
            StatusCode::OK => {
                let login: LoginResponse = response.json().await.map_err(|err| {
                    AppError::Upstream(format!(
                        "failed to decode MAGMA login response: {}",
                        err.without_url()
                    ))
                })?;

                let token_value = login.token.trim();
                if token_value.is_empty() {
                    return Err(AppError::Upstream(
                        "MAGMA login response returned an empty token".to_owned(),
                    ));
                }

                let expired_at = parse_magma_expired_at(&login.expired_at)?;
                let token_type = if login.token_type.trim().is_empty() {
                    "Bearer".to_owned()
                } else {
                    login.token_type.trim().to_owned()
                };

                let stored = StoredToken {
                    app_id: app_id.to_owned(),
                    token: token_value.to_owned(),
                    token_type,
                    expired_at,
                    backoff_until: None,
                };

                self.persist_token(&stored).await;
                self.refresh_generation.fetch_add(1, Ordering::Release);

                tracing::info!(
                    expires_at = %stored.expired_at,
                    "MAGMA stakeholder token acquired"
                );

                Ok(stored.token)
            }
            StatusCode::TOO_MANY_REQUESTS => {
                let retry_after_secs = parse_retry_after_secs(response.headers());
                let backoff_until = Timestamp::now() + Duration::from_secs(retry_after_secs as i64);

                self.record_backoff(app_id, backoff_until).await;

                tracing::warn!(
                    retry_after_secs,
                    backoff_until = %backoff_until,
                    "MAGMA login rate limited (429); stored backoff"
                );

                Err(AppError::RateLimited {
                    message: "MAGMA login rate limit reached; reuse existing token or wait"
                        .to_owned(),
                    retry_after_secs: self.login_wait_secs(app_id).await.max(retry_after_secs),
                })
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                let backoff_until =
                    Timestamp::now() + Duration::from_secs(AUTH_FAILURE_BACKOFF_SECS as i64);
                self.invalidate_token_with_backoff(app_id, backoff_until)
                    .await;

                tracing::warn!(
                    status = status.as_u16(),
                    response_format = login_response_format(response.headers()),
                    endpoint_changed = response.url().as_str().split('?').next() != Some(url.as_str()),
                    proxy_header = response.headers().contains_key("via"),
                    cf_ray_present = response.headers().contains_key("cf-ray"),
                    request_id_present = response.headers().contains_key("x-request-id"),
                    challenge = response.headers().get("cf-mitigated").is_some_and(|v| v == "challenge"),
                    backoff_until = %backoff_until,
                    "MAGMA login denied; invalidated cached token and stored backoff"
                );

                Err(AppError::Unauthorized(format!(
                    "MAGMA login denied with HTTP {}",
                    status.as_u16()
                )))
            }
            other => {
                tracing::warn!(
                    status = other.as_u16(),
                    "MAGMA login returned unexpected status"
                );

                Err(AppError::Upstream(format!(
                    "MAGMA login returned unexpected HTTP {}",
                    other.as_u16()
                )))
            }
        }
    }

    async fn persist_token(&self, token: &StoredToken) {
        {
            *self.memory_token.write().await = Some(token.clone());
            *self.memory_backoff_until.write().await = None;
        }

        if let Err(err) = self.pg.upsert_token(token).await {
            tracing::warn!(
                error = %err,
                "failed to persist MAGMA token in postgres"
            );
        }

        let ttl_secs = remaining_ttl_secs(token.expired_at, Timestamp::now());
        if let Err(err) = self.cache.set_token_ex(token, ttl_secs).await {
            tracing::warn!(
                error = %err,
                "failed to cache MAGMA token in redis"
            );
        }
    }

    async fn record_backoff(&self, app_id: &str, backoff_until: Timestamp) {
        {
            *self.memory_backoff_until.write().await = Some(backoff_until);
            let mut guard = self.memory_token.write().await;
            if let Some(token) = guard.as_mut()
                && token.app_id == app_id
            {
                token.backoff_until = Some(backoff_until);
            }
        }

        if let Err(err) = self
            .cache
            .set_backoff_until(LOGIN_BACKOFF_KEY, backoff_until)
            .await
        {
            tracing::warn!(error = %err, "failed to persist login backoff in redis cache");
        }

        let token_to_upsert = match self.pg.load_token(app_id).await {
            Ok(Some(mut existing)) => {
                existing.backoff_until = Some(backoff_until);
                Some(existing)
            }
            Ok(None) => Some(placeholder_token(app_id, Some(backoff_until))),
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "failed to inspect postgres token while storing login backoff"
                );
                None
            }
        };

        if let Some(record) = token_to_upsert
            && let Err(err) = self.pg.upsert_token(&record).await
        {
            tracing::warn!(
                error = %err,
                "failed to persist login backoff in postgres"
            );
        }
    }

    async fn invalidate_token_with_backoff(&self, app_id: &str, backoff_until: Timestamp) {
        {
            *self.memory_token.write().await = None;
            *self.memory_backoff_until.write().await = Some(backoff_until);
        }

        let placeholder = placeholder_token(app_id, Some(backoff_until));

        if let Err(err) = self
            .cache
            .set_token_ex(&placeholder, AUTH_FAILURE_BACKOFF_SECS)
            .await
        {
            tracing::warn!(
                error = %err,
                "failed to invalidate revoked MAGMA token in redis cache"
            );
        }

        if let Err(err) = self
            .cache
            .set_backoff_until(LOGIN_BACKOFF_KEY, backoff_until)
            .await
        {
            tracing::warn!(
                error = %err,
                "failed to persist credential-failure backoff in redis cache"
            );
        }

        if let Err(err) = self.pg.upsert_token(&placeholder).await {
            tracing::warn!(
                error = %err,
                "failed to invalidate revoked MAGMA token in postgres"
            );
        }
    }
}

pub fn parse_magma_expired_at(raw: &str) -> AppResult<Timestamp> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Upstream(
            "MAGMA login response missing expired_at".to_owned(),
        ));
    }

    if let Ok(dt) = trimmed.parse::<Timestamp>() {
        return Ok(dt);
    }

    for fmt in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(naive) = jiff::civil::DateTime::strptime(fmt, trimmed) {
            return jiff::tz::TimeZone::UTC
                .to_timestamp(naive)
                .map_err(|e| AppError::Upstream(e.to_string()));
        }
    }

    Err(AppError::Upstream(format!(
        "invalid MAGMA expired_at timestamp: {trimmed}"
    )))
}

// Never log raw headers, URLs or response bodies from the login endpoint.
fn login_response_format(headers: &HeaderMap) -> &'static str {
    let mime = headers
        .get(http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or_default()
        .trim();
    if mime.eq_ignore_ascii_case("application/json") {
        "json"
    } else if mime.eq_ignore_ascii_case("text/html") {
        "html"
    } else {
        "other"
    }
}

fn placeholder_token(app_id: &str, backoff_until: Option<Timestamp>) -> StoredToken {
    StoredToken {
        app_id: app_id.to_owned(),
        token: String::new(),
        token_type: "Bearer".to_owned(),
        expired_at: Timestamp::UNIX_EPOCH,
        backoff_until,
    }
}

fn is_token_valid(token: &StoredToken, now: Timestamp) -> bool {
    !token.token.trim().is_empty()
        && token.expired_at > now + Duration::from_mins(TOKEN_EXPIRY_SAFETY_MARGIN_MINUTES)
}

fn remaining_ttl_secs(expired_at: Timestamp, now: Timestamp) -> u64 {
    expired_at.duration_since(now).as_secs().max(1) as u64
}

fn retry_after_secs_from(until: Timestamp, now: Timestamp) -> Option<u64> {
    if until <= now {
        return None;
    }
    let millis = until.duration_since(now).as_millis();
    let secs = millis.saturating_add(999) / 1000;
    Some(secs.max(1) as u64)
}

fn parse_retry_after_secs(headers: &HeaderMap) -> u64 {
    headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
        .map(|secs| secs.min(MAX_BACKOFF_SECS))
        .unwrap_or(DEFAULT_RETRY_AFTER_SECS)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::AtomicUsize;

    use axum::{
        Json, Router,
        extract::{Query, State},
        response::IntoResponse,
        routing::post,
    };
    use http::header::HeaderValue;
    use serde_json::json;

    use super::*;

    #[test]
    fn login_diagnostics_only_return_known_formats() {
        let mut headers = HeaderMap::new();
        for (value, expected) in [
            ("text/html; charset=UTF-8", "html"),
            ("application/json", "json"),
            ("unexpected-sensitive-value", "other"),
        ] {
            headers.insert(http::header::CONTENT_TYPE, HeaderValue::from_static(value));
            assert_eq!(login_response_format(&headers), expected);
        }
    }

    #[tokio::test]
    async fn health_uses_hourly_window_even_without_cached_token_or_backoff() {
        let pg = Arc::new(PgStore::new_in_memory());
        assert!(pg.reserve_login("sigap-test-app").await.unwrap());
        let manager = TokenManager::new(
            live_config("http://127.0.0.1"),
            test_http_client(),
            pg,
            Arc::new(RedisCache::new_in_memory()),
        );
        assert!(matches!(
            manager.status().await,
            TokenStatus::Backoff {
                retry_after_secs: 3590..=3600
            }
        ));
    }

    fn test_http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build reqwest client")
    }

    fn live_config(base_url: &str) -> AppConfig {
        let mut cfg = AppConfig::default_for_tests();
        cfg.magma_base_url = base_url.to_owned();
        cfg.magma_app_id = Some("sigap-test-app".to_owned());
        cfg.magma_secret_key = Some("super-secret-value".to_owned());
        cfg
    }

    fn sample_token(
        app_id: &str,
        token: &str,
        expired_at: Timestamp,
        backoff_until: Option<Timestamp>,
    ) -> StoredToken {
        StoredToken {
            app_id: app_id.to_owned(),
            token: token.to_owned(),
            token_type: "Bearer".to_owned(),
            expired_at,
            backoff_until,
        }
    }

    #[derive(Clone)]
    struct MockLoginState {
        hits: Arc<AtomicUsize>,
        status: StatusCode,
        retry_after: Option<String>,
        delay_ms: u64,
        token: String,
    }

    async fn spawn_mock_login(state: MockLoginState) -> (String, Arc<AtomicUsize>) {
        let hits = state.hits.clone();
        let app = Router::new()
            .route(
                "/api/login/stakeholder",
                post(
                    |State(st): State<MockLoginState>,
                     Query(params): Query<HashMap<String, String>>| async move {
                        st.hits.fetch_add(1, Ordering::SeqCst);
                        assert_eq!(
                            params.get("app_id").map(String::as_str),
                            Some("sigap-test-app")
                        );
                        assert_eq!(
                            params.get("secret_key").map(String::as_str),
                            Some("super-secret-value")
                        );

                        if st.delay_ms > 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(st.delay_ms)).await;
                        }

                        if st.status == StatusCode::OK {
                            return (
                                StatusCode::OK,
                                Json(json!({
                                    "token": st.token,
                                    "type": "Bearer",
                                    "days_remaining": 624,
                                    "expired_at": "2028-04-09 00:00:00"
                                })),
                            )
                                .into_response();
                        }

                        let mut response =
                            (st.status, Json(json!({ "message": "mock error" }))).into_response();
                        if let Some(ra) = st.retry_after {
                            response.headers_mut().insert(
                                RETRY_AFTER,
                                HeaderValue::from_str(&ra).expect("valid retry-after header"),
                            );
                        }
                        response
                    },
                ),
            )
            .with_state(state);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock listener");
        let addr = listener.local_addr().expect("mock listener addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        (format!("http://{addr}"), hits)
    }

    #[tokio::test]
    async fn parse_magma_expired_at_handles_magma_and_rfc3339_formats() {
        let expected = "2028-04-09T00:00:00Z".parse::<Timestamp>().unwrap();

        assert_eq!(
            parse_magma_expired_at("2028-04-09 00:00:00").expect("magma format"),
            expected
        );
        assert_eq!(
            parse_magma_expired_at("  2028-04-09T00:00:00Z  ").expect("rfc3339 utc"),
            expected
        );
        assert_eq!(
            parse_magma_expired_at("2028-04-09T07:00:00+07:00").expect("rfc3339 wib offset"),
            expected
        );

        assert_eq!(
            parse_magma_expired_at("").unwrap_err().error_code(),
            "UPSTREAM_ERROR"
        );
        assert_eq!(
            parse_magma_expired_at("not-a-timestamp")
                .unwrap_err()
                .error_code(),
            "UPSTREAM_ERROR"
        );
    }

    #[tokio::test]
    async fn missing_credentials_reports_status_and_rejects_token_requests() {
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let manager = TokenManager::new(
            AppConfig::default_for_tests(),
            test_http_client(),
            pg,
            cache,
        );

        let status = manager.status().await;
        assert_eq!(status, TokenStatus::MissingCredentials);
        assert_eq!(
            serde_json::to_value(&status).expect("serialize status"),
            json!({ "state": "missing_credentials" })
        );

        let err = manager
            .get_valid_token()
            .await
            .expect_err("missing credentials should not request live tokens");
        assert_eq!(err.error_code(), "UNAUTHORIZED");

        let live_manager = TokenManager::new(
            live_config("http://127.0.0.1:1"),
            test_http_client(),
            Arc::new(PgStore::new_in_memory()),
            Arc::new(RedisCache::new_in_memory()),
        );
        assert_eq!(live_manager.status().await, TokenStatus::Uninitialized);
        let debug_repr = format!("{live_manager:?}");
        assert!(!debug_repr.contains("super-secret-value"));
    }

    #[tokio::test]
    async fn reuses_preseeded_valid_token_from_redis_without_http_calls() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::OK,
            retry_after: None,
            delay_ms: 0,
            token: "should-not-be-called".to_owned(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let expires_at = Timestamp::now() + Duration::from_hours(2);
        cache
            .set_token_ex(
                &sample_token("sigap-test-app", "redis-seeded-token", expires_at, None),
                7200,
            )
            .await
            .expect("seed redis token");

        let manager = TokenManager::new(live_config(&base_url), test_http_client(), pg, cache);

        let token = manager
            .get_valid_token()
            .await
            .expect("should reuse redis token");
        assert_eq!(token, "redis-seeded-token");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        assert_eq!(manager.status().await, TokenStatus::Valid { expires_at });
    }

    #[tokio::test]
    async fn reuses_preseeded_valid_token_from_postgres_without_http_calls_and_backfills_redis() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::OK,
            retry_after: None,
            delay_ms: 0,
            token: "should-not-be-called".to_owned(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let expires_at = Timestamp::now() + Duration::from_hours(3);
        pg.upsert_token(&sample_token(
            "sigap-test-app",
            "pg-seeded-token",
            expires_at,
            None,
        ))
        .await
        .expect("seed postgres token");

        let manager = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg,
            cache.clone(),
        );

        let token = manager
            .get_valid_token()
            .await
            .expect("should reuse postgres token");
        assert_eq!(token, "pg-seeded-token");
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        let backfilled = cache
            .get_token("sigap-test-app")
            .await
            .expect("read backfilled redis token")
            .expect("redis token should be backfilled");
        assert_eq!(backfilled.token, "pg-seeded-token");
    }

    #[tokio::test]
    async fn active_backoff_in_redis_or_stored_token_blocks_login_without_http_call() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::OK,
            retry_after: None,
            delay_ms: 0,
            token: "should-not-be-called".to_owned(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let backoff_until = Timestamp::now() + Duration::from_secs(1800);
        cache
            .set_backoff_until(LOGIN_BACKOFF_KEY, backoff_until)
            .await
            .expect("seed redis backoff");

        let manager = TokenManager::new(live_config(&base_url), test_http_client(), pg, cache);

        let err = manager
            .get_valid_token()
            .await
            .expect_err("active redis backoff must block login");
        match err {
            AppError::RateLimited {
                retry_after_secs, ..
            } => assert!((1700..=1805).contains(&retry_after_secs)),
            other => panic!("expected RateLimited, got {other:?}"),
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        match manager.status().await {
            TokenStatus::Backoff { retry_after_secs } => {
                assert!((1700..=1805).contains(&retry_after_secs));
            }
            other => panic!("expected Backoff status, got {other:?}"),
        }

        // Verify stored token backoff_until in Postgres also blocks login when token is near expiry.
        let pg_with_backoff = Arc::new(PgStore::new_in_memory());
        let empty_cache = Arc::new(RedisCache::new_in_memory());
        pg_with_backoff
            .upsert_token(&sample_token(
                "sigap-test-app",
                "expiring-soon-token",
                Timestamp::now() + Duration::from_mins(4),
                Some(Timestamp::now() + Duration::from_secs(600)),
            ))
            .await
            .expect("seed expiring token with backoff");

        let manager2 = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg_with_backoff,
            empty_cache,
        );

        let err2 = manager2
            .get_valid_token()
            .await
            .expect_err("stored token backoff_until must block login");
        assert_eq!(err2.error_code(), "RATE_LIMITED");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn login_429_stores_backoff_and_blocks_subsequent_attempts() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::TOO_MANY_REQUESTS,
            retry_after: Some("120".to_owned()),
            delay_ms: 0,
            token: String::new(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let manager = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg,
            cache.clone(),
        );

        let first = manager
            .get_valid_token()
            .await
            .expect_err("429 should surface RateLimited");
        match first {
            AppError::RateLimited {
                retry_after_secs, ..
            } => assert!((3590..=3600).contains(&retry_after_secs)),
            other => panic!("expected hourly limit, got {other:?}"),
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(
            cache
                .get_backoff_until(LOGIN_BACKOFF_KEY)
                .await
                .expect("read stored backoff")
                .is_some()
        );

        let second = manager
            .get_valid_token()
            .await
            .expect_err("subsequent call during backoff must not call login");
        assert_eq!(second.error_code(), "RATE_LIMITED");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        let mut headers = HeaderMap::new();
        assert_eq!(parse_retry_after_secs(&headers), DEFAULT_RETRY_AFTER_SECS);
        headers.insert(RETRY_AFTER, HeaderValue::from_static("invalid"));
        assert_eq!(parse_retry_after_secs(&headers), DEFAULT_RETRY_AFTER_SECS);
        headers.insert(RETRY_AFTER, HeaderValue::from_static("0"));
        assert_eq!(parse_retry_after_secs(&headers), DEFAULT_RETRY_AFTER_SECS);
        headers.insert(RETRY_AFTER, HeaderValue::from_static("3599"));
        assert_eq!(parse_retry_after_secs(&headers), 3599);
        headers.insert(RETRY_AFTER, HeaderValue::from_static("999999999999"));
        assert_eq!(parse_retry_after_secs(&headers), MAX_BACKOFF_SECS);
    }

    #[tokio::test]
    async fn login_401_and_403_return_unauthorized_without_retrying() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (base_url, hits) = spawn_mock_login(MockLoginState {
                hits: Arc::new(AtomicUsize::new(0)),
                status,
                retry_after: None,
                delay_ms: 0,
                token: String::new(),
            })
            .await;

            let pg = Arc::new(PgStore::new_in_memory());
            let cache = Arc::new(RedisCache::new_in_memory());
            let manager = TokenManager::new(live_config(&base_url), test_http_client(), pg, cache);

            let err = manager
                .get_valid_token()
                .await
                .expect_err("401/403 must return Unauthorized");
            assert_eq!(err.error_code(), "UNAUTHORIZED");
            assert_eq!(hits.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn concurrent_force_refresh_executes_single_flight_login_once() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::OK,
            retry_after: None,
            delay_ms: 50,
            token: "rotated-fresh-token".to_owned(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let old_token = sample_token(
            "sigap-test-app",
            "revoked-old-token",
            Timestamp::now() + Duration::from_hours(24),
            None,
        );
        pg.upsert_token(&old_token)
            .await
            .expect("seed old pg token");
        cache
            .set_token_ex(&old_token, 3600)
            .await
            .expect("seed old redis token");

        let manager = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg.clone(),
            cache.clone(),
        );

        let barrier = Arc::new(tokio::sync::Barrier::new(8));
        let mut tasks = tokio::task::JoinSet::new();
        for _ in 0..8 {
            let tm = manager.clone();
            let start = barrier.clone();
            tasks.spawn(async move {
                start.wait().await;
                tm.force_refresh().await
            });
        }

        while let Some(result) = tasks.join_next().await {
            let token = result
                .expect("task should not panic")
                .expect("force_refresh should succeed");
            assert_eq!(token, "rotated-fresh-token");
        }

        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            pg.load_token("sigap-test-app")
                .await
                .expect("load pg token")
                .expect("pg token persisted")
                .token,
            "rotated-fresh-token"
        );
        assert_eq!(
            cache
                .get_token("sigap-test-app")
                .await
                .expect("load redis token")
                .expect("redis token persisted")
                .token,
            "rotated-fresh-token"
        );
    }

    #[tokio::test]
    async fn cold_start_429_persists_backoff_in_postgres_across_empty_redis_restart() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::TOO_MANY_REQUESTS,
            retry_after: Some("900".to_owned()),
            delay_ms: 0,
            token: String::new(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let manager = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg.clone(),
            cache,
        );

        let err = manager
            .get_valid_token()
            .await
            .expect_err("cold-start 429 must return RateLimited");
        match err {
            AppError::RateLimited {
                retry_after_secs, ..
            } => assert!((3590..=3600).contains(&retry_after_secs)),
            other => panic!("expected hourly limit, got {other:?}"),
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        let persisted = pg
            .load_token("sigap-test-app")
            .await
            .expect("load persisted placeholder from postgres")
            .expect("cold-start 429 must persist placeholder token in postgres");
        assert!(persisted.token.is_empty());
        assert_eq!(persisted.expired_at, Timestamp::UNIX_EPOCH);
        assert!(persisted.backoff_until.is_some());

        // Simulate a process restart with an empty Redis cache; Postgres backoff must still block login.
        let restarted = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg,
            Arc::new(RedisCache::new_in_memory()),
        );
        let restarted_err = restarted
            .get_valid_token()
            .await
            .expect_err("persisted postgres backoff must block login after restart");
        assert_eq!(restarted_err.error_code(), "RATE_LIMITED");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert!(matches!(
            restarted.status().await,
            TokenStatus::Backoff { .. }
        ));
    }

    #[tokio::test]
    async fn staggered_401_force_refresh_if_stale_reuses_rotated_token_without_second_login() {
        let (base_url, hits) = spawn_mock_login(MockLoginState {
            hits: Arc::new(AtomicUsize::new(0)),
            status: StatusCode::OK,
            retry_after: None,
            delay_ms: 0,
            token: "rotated-token-v2".to_owned(),
        })
        .await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let old_token = sample_token(
            "sigap-test-app",
            "old-token-v1",
            Timestamp::now() + Duration::from_hours(24),
            None,
        );
        pg.upsert_token(&old_token)
            .await
            .expect("seed old pg token");
        cache
            .set_token_ex(&old_token, 3600)
            .await
            .expect("seed old redis token");

        let manager = TokenManager::new(
            live_config(&base_url),
            test_http_client(),
            pg.clone(),
            cache.clone(),
        );
        let sibling_instance =
            TokenManager::new(live_config(&base_url), test_http_client(), pg, cache);

        // Warm both instances' in-memory caches with old-token-v1.
        assert_eq!(
            manager.get_valid_token().await.expect("warm primary"),
            "old-token-v1"
        );
        assert_eq!(
            sibling_instance
                .get_valid_token()
                .await
                .expect("warm sibling"),
            "old-token-v1"
        );

        // Task 1 completes rotation and releases refresh_lock.
        let rotated = manager
            .force_refresh_if_stale(Some("old-token-v1"))
            .await
            .expect("first refresh should succeed");
        assert_eq!(rotated, "rotated-token-v2");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Task 2 arrives later with a staggered 401 for old-token-v1; must reuse rotated-token-v2.
        let reused_same_instance = manager
            .force_refresh_if_stale(Some("old-token-v1"))
            .await
            .expect("staggered refresh on same instance should reuse rotated token");
        assert_eq!(reused_same_instance, "rotated-token-v2");
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Sibling instance still holding old-token-v1 in memory must also pick up Redis/Postgres rotation.
        let reused_sibling = sibling_instance
            .force_refresh_if_stale(Some("old-token-v1"))
            .await
            .expect("staggered refresh on sibling instance should reuse rotated token");
        assert_eq!(reused_sibling, "rotated-token-v2");
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn concurrent_get_valid_token_on_401_and_403_hits_login_once() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (base_url, hits) = spawn_mock_login(MockLoginState {
                hits: Arc::new(AtomicUsize::new(0)),
                status,
                retry_after: None,
                delay_ms: 40,
                token: String::new(),
            })
            .await;

            let pg = Arc::new(PgStore::new_in_memory());
            let cache = Arc::new(RedisCache::new_in_memory());
            let manager = TokenManager::new(live_config(&base_url), test_http_client(), pg, cache);

            let barrier = Arc::new(tokio::sync::Barrier::new(8));
            let mut tasks = tokio::task::JoinSet::new();
            for _ in 0..8 {
                let tm = manager.clone();
                let start = barrier.clone();
                tasks.spawn(async move {
                    start.wait().await;
                    tm.get_valid_token().await
                });
            }

            let mut unauthorized = 0usize;
            let mut rate_limited = 0usize;
            while let Some(result) = tasks.join_next().await {
                let err = result
                    .expect("task should not panic")
                    .expect_err("all callers must fail on 401/403");
                match err.error_code() {
                    "UNAUTHORIZED" => unauthorized += 1,
                    "RATE_LIMITED" => rate_limited += 1,
                    other => panic!("unexpected error code: {other}"),
                }
            }

            assert_eq!(hits.load(Ordering::SeqCst), 1);
            assert_eq!(unauthorized, 1);
            assert_eq!(rate_limited, 7);
            assert!(matches!(
                manager.status().await,
                TokenStatus::Backoff { .. }
            ));
        }
    }

    #[tokio::test]
    async fn revoked_token_in_redis_and_postgres_is_invalidated_after_login_401_or_403() {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
            let (base_url, hits) = spawn_mock_login(MockLoginState {
                hits: Arc::new(AtomicUsize::new(0)),
                status,
                retry_after: None,
                delay_ms: 0,
                token: String::new(),
            })
            .await;

            let pg = Arc::new(PgStore::new_in_memory());
            let cache = Arc::new(RedisCache::new_in_memory());
            let revoked = sample_token(
                "sigap-test-app",
                "revoked-stale-token",
                Timestamp::now() + Duration::from_hours(24),
                None,
            );
            pg.upsert_token(&revoked)
                .await
                .expect("seed revoked pg token");
            cache
                .set_token_ex(&revoked, 3600)
                .await
                .expect("seed revoked redis token");

            let manager = TokenManager::new(
                live_config(&base_url),
                test_http_client(),
                pg.clone(),
                cache.clone(),
            );
            assert_eq!(
                manager.get_valid_token().await.expect("warm revoked token"),
                "revoked-stale-token"
            );

            let refresh_err = manager
                .force_refresh_if_stale(Some("revoked-stale-token"))
                .await
                .expect_err("401/403 login rejection must return Unauthorized");
            assert_eq!(refresh_err.error_code(), "UNAUTHORIZED");
            assert_eq!(hits.load(Ordering::SeqCst), 1);

            // Subsequent lookups must never re-serve the revoked token or hit login again.
            let next_err = manager
                .get_valid_token()
                .await
                .expect_err("revoked token must not be re-served");
            assert_eq!(next_err.error_code(), "RATE_LIMITED");
            assert_eq!(hits.load(Ordering::SeqCst), 1);

            let fresh_manager = TokenManager::new(
                live_config(&base_url),
                test_http_client(),
                pg.clone(),
                cache.clone(),
            );
            let fresh_err = fresh_manager
                .get_valid_token()
                .await
                .expect_err("new instance must not reload revoked token from redis/postgres");
            assert_eq!(fresh_err.error_code(), "RATE_LIMITED");
            assert_eq!(hits.load(Ordering::SeqCst), 1);

            let redis_record = cache
                .get_token("sigap-test-app")
                .await
                .expect("read invalidated redis token")
                .expect("placeholder should overwrite redis token");
            assert!(redis_record.token.is_empty());
            assert_eq!(redis_record.expired_at, Timestamp::UNIX_EPOCH);
            assert!(redis_record.backoff_until.is_some());

            let pg_record = pg
                .load_token("sigap-test-app")
                .await
                .expect("read invalidated pg token")
                .expect("placeholder should overwrite postgres token");
            assert!(pg_record.token.is_empty());
            assert_eq!(pg_record.expired_at, Timestamp::UNIX_EPOCH);
            assert!(pg_record.backoff_until.is_some());
        }
    }
}
