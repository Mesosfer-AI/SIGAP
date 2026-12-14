use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use jiff::{SignedDuration as Duration, Timestamp};
use reqwest::StatusCode;
use reqwest::header::{CONTENT_TYPE, HeaderMap, RETRY_AFTER};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::sync::Mutex;

tokio::task_local! {
    static REQUIRE_FRESH_MAGMA: ();
}

pub(crate) async fn with_fresh_magma<T>(future: impl std::future::Future<Output = T>) -> T {
    REQUIRE_FRESH_MAGMA.scope((), future).await
}

use crate::config::AppConfig;
use crate::core::error::{AppError, AppResult};
use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::magma::auth::{TokenManager, TokenStatus};
use crate::magma::cap::{parse_cap_alert, parse_cap_feed};
use crate::magma::normalizer::{
    parse_areas, parse_ground_movements, parse_my_location, parse_press_releases, parse_var_list,
    parse_ven_list, parse_visual_cameras, parse_volcano_list, parse_vona_list,
};
use crate::models::magma::{
    AreaItem, CapAlertDetail, CapFeedEntry, GroundMovementItem, MyLocationData, PressReleaseItem,
    VarItem, VenItem, VisualCameraItem, VolcanoItem, VonaItem,
};
use crate::storage::postgres::PgStore;
use crate::storage::redis_cache::RedisCache;

const HTTP_TIMEOUT_SECS: u64 = 10;
// MAGMA v2 can return headers quickly but take much longer to transfer the JSON body.
const V2_HTTP_TIMEOUT_SECS: u64 = 40;
const USER_AGENT: &str = "SIGAP-Rute-BFF/0.1";

// CF-01: keep a 200-request safety margin below MAGMA's 5,000 req/day /api/v2 ceiling.
const DAILY_QUOTA_CEILING: u64 = 4_800;
const V2_BACKOFF_KEY: &str = "v2";
const DEFAULT_V2_RETRY_AFTER_SECS: u64 = 60;
const MAX_BACKOFF_SECS: u64 = 86_400;

const AREA_CACHE_TTL_SECS: u64 = 3_600;
const PRESS_RELEASE_CACHE_TTL_SECS: u64 = 3_600;
const CAP_DETAIL_CACHE_TTL_SECS: u64 = 3_600;
const CAP_FEED_PATH: &str = "/api/public/cap/feed";
const CAP_FEED_RETRY_DELAY: StdDuration = StdDuration::from_secs(3);
const MY_LOCATION_CACHE_TTL_SECS: u64 = 300;
const WMS_CACHE_TTL_SECS: u64 = 3_600;
const STALE_CACHE_TTL_SECS: u64 = 86_400;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const VOLCANO_LIST_CACHE_KEY: &str = "magma:v2:volcano:list";
const VAR_LIST_CACHE_KEY: &str = "magma:v2:volcano:var";

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum CachedVolcanoList {
    Recorded {
        fetched_at: Timestamp,
        volcanoes: Vec<VolcanoItem>,
    },
    Legacy(Vec<VolcanoItem>),
}

impl CachedVolcanoList {
    fn into_parts(self) -> (Option<Timestamp>, Vec<VolcanoItem>) {
        match self {
            Self::Recorded {
                fetched_at,
                volcanoes,
            } => (Some(fetched_at), volcanoes),
            Self::Legacy(volcanoes) => (None, volcanoes),
        }
    }
}

#[derive(Clone)]
pub struct MagmaClient {
    config: AppConfig,
    http: reqwest::Client,
    cache: Arc<RedisCache>,
    token_manager: TokenManager,
    volcano_list_lock: Arc<Mutex<()>>,
    var_list_lock: Arc<Mutex<()>>,
}

impl fmt::Debug for MagmaClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MagmaClient")
            .field("has_credentials", &self.config.has_magma_credentials())
            .field("magma_base_url", &self.config.magma_base_url)
            .finish()
    }
}

impl MagmaClient {
    pub fn new(config: AppConfig, pg: Arc<PgStore>, cache: Arc<RedisCache>) -> AppResult<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(StdDuration::from_secs(HTTP_TIMEOUT_SECS))
            .user_agent(USER_AGENT);
        if is_loopback_url(&config.magma_base_url) {
            builder = builder.no_proxy();
        }
        builder = add_env_root_certs(builder);
        let http = builder.build().map_err(|err| {
            AppError::Internal(format!("failed to build MAGMA HTTP client: {err}"))
        })?;

        let token_manager = TokenManager::new(config.clone(), http.clone(), pg, cache.clone());

        Ok(Self {
            config,
            http,
            cache,
            token_manager,
            volcano_list_lock: Arc::new(Mutex::new(())),
            var_list_lock: Arc::new(Mutex::new(())),
        })
    }

    pub async fn token_status(&self) -> TokenStatus {
        self.token_manager.status().await
    }

    pub async fn daily_quota_used(&self) -> u64 {
        match self.cache.get_daily_quota().await {
            Ok(used) => used,
            Err(err) => {
                tracing::warn!(error = %err, "failed to read MAGMA daily quota from cache");
                0
            }
        }
    }

    pub async fn fetch_volcano_list(&self) -> AppResult<Vec<VolcanoItem>> {
        self.fetch_volcano_catalog()
            .await
            .map(|(_, volcanoes)| volcanoes)
    }

    pub async fn fetch_volcano_catalog(&self) -> AppResult<(Option<Timestamp>, Vec<VolcanoItem>)> {
        if let Some(cached) = self
            .read_cached_json::<CachedVolcanoList>(VOLCANO_LIST_CACHE_KEY)
            .await
        {
            return Ok(cached.into_parts());
        }
        // The scheduled snapshot and the public catalog share the same cache fill.
        let _guard = self.volcano_list_lock.lock().await;
        self.get_v2_json(
            VOLCANO_LIST_CACHE_KEY,
            self.config.slow_poll_secs,
            "/api/v2/volcano/list",
            &[],
            |value| {
                let volcanoes = parse_volcano_list(value)?;
                if volcanoes.is_empty()
                    || volcanoes
                        .iter()
                        .any(|v| v.ga_code.trim().is_empty() || v.ga_nama_gapi.trim().is_empty())
                {
                    return Err(AppError::Upstream("Invalid MAGMA catalog".into()));
                }
                Ok(CachedVolcanoList::Recorded {
                    volcanoes,
                    fetched_at: Timestamp::now(),
                })
            },
        )
        .await
        .map(CachedVolcanoList::into_parts)
    }

    pub(crate) async fn saved_catalog(&self) -> Option<(Option<Timestamp>, Vec<VolcanoItem>)> {
        self.read_cached_json::<CachedVolcanoList>(&stale_cache_key(VOLCANO_LIST_CACHE_KEY))
            .await
            .map(CachedVolcanoList::into_parts)
    }

    pub async fn fetch_var_list(&self) -> AppResult<Vec<VarItem>> {
        if let Some(cached) = self.read_cached_json(VAR_LIST_CACHE_KEY).await {
            return Ok(cached);
        }
        // The scheduled snapshot and the catalog overlay share the same cache fill.
        let _guard = self.var_list_lock.lock().await;
        self.get_v2_json(
            VAR_LIST_CACHE_KEY,
            self.config.medium_poll_secs,
            "/api/v2/volcano/var",
            &[],
            parse_var_list,
        )
        .await
    }

    pub async fn fetch_ven_list(&self) -> AppResult<Vec<VenItem>> {
        self.get_v2_json(
            "magma:v2:volcano:ven",
            self.config.fast_poll_secs,
            "/api/v2/volcano/ven",
            &[("page", "1")],
            parse_ven_list,
        )
        .await
    }

    pub async fn fetch_vona_list(&self) -> AppResult<Vec<VonaItem>> {
        self.get_v2_json(
            "magma:v2:volcano:vona",
            self.config.fast_poll_secs,
            "/api/v2/volcano/vona",
            &[],
            parse_vona_list,
        )
        .await
    }

    pub async fn fetch_ground_movements(&self) -> AppResult<Vec<GroundMovementItem>> {
        self.get_v2_json(
            "magma:v2:ground-movement",
            self.config.medium_poll_secs,
            "/api/v2/ground-movement",
            &[],
            parse_ground_movements,
        )
        .await
    }

    pub async fn fetch_visual_cameras(
        &self,
        volcano_code: Option<&str>,
    ) -> AppResult<Vec<VisualCameraItem>> {
        let code = volcano_code.map(str::trim).filter(|c| !c.is_empty());

        // CF-07: /api/v2/volcano/visual uses 0-based page indexing and `size` instead of `limit`.
        let mut query = vec![("page", "0"), ("size", "20")];
        let cache_key = match code {
            Some(code) => {
                query.push(("volcano_code", code));
                format!("magma:v2:volcano:visual:{}", code.to_ascii_uppercase())
            }
            None => "magma:v2:volcano:visual:all".to_owned(),
        };

        self.get_v2_json(
            &cache_key,
            self.config.slow_poll_secs,
            "/api/v2/volcano/visual",
            &query,
            parse_visual_cameras,
        )
        .await
    }

    pub async fn fetch_press_releases(&self) -> AppResult<Vec<PressReleaseItem>> {
        // CF-11: cache press releases for 1 hour to minimize server hit-counter churn and quota use.
        self.get_v2_json(
            "magma:v2:press-release",
            PRESS_RELEASE_CACHE_TTL_SECS,
            "/api/v2/press-release",
            &[("page", "1"), ("limit", "20")],
            parse_press_releases,
        )
        .await
    }

    pub async fn fetch_provinces(&self) -> AppResult<Vec<AreaItem>> {
        self.get_v2_json(
            "magma:v2:area:provinces",
            AREA_CACHE_TTL_SECS,
            "/api/v2/area/provinces",
            &[],
            parse_areas,
        )
        .await
    }

    pub async fn fetch_cities(&self, province_id: &str) -> AppResult<Vec<AreaItem>> {
        let province_id = validate_path_segment(province_id, "province_id")?;
        let cache_key = format!("magma:v2:area:cities:{province_id}");
        let path = format!("/api/v2/area/provinces/{province_id}/cities");

        self.get_v2_json(&cache_key, AREA_CACHE_TTL_SECS, &path, &[], parse_areas)
            .await
    }

    pub async fn fetch_cap_feed(&self) -> AppResult<Vec<CapFeedEntry>> {
        let cache_key = "magma:public:cap:feed";
        if let Some(cached) = self.read_cached_json::<Vec<CapFeedEntry>>(cache_key).await {
            return Ok(cached);
        }

        let stale_key = stale_cache_key(cache_key);
        let xml = match self.send_public_text(CAP_FEED_PATH).await {
            Ok(Some(xml)) => xml,
            Ok(None) => return Ok(Vec::new()),
            Err(err) => return self.stale_or_error(&stale_key, err).await,
        };

        let entries = parse_cap_feed(&xml)?;
        self.write_cached_json(cache_key, &entries, self.config.cap_poll_secs)
            .await;
        self.write_cached_json(&stale_key, &entries, STALE_CACHE_TTL_SECS)
            .await;
        Ok(entries)
    }

    pub async fn fetch_cap_vona(&self, notice_number: &str) -> AppResult<Option<CapAlertDetail>> {
        let notice_number = validate_path_segment(notice_number, "notice_number")?;
        let cache_key = format!("magma:public:cap:vona:{notice_number}");
        let path = format!("/api/public/cap/vona/{notice_number}");
        self.fetch_public_cap_detail(&cache_key, &path).await
    }

    pub async fn fetch_cap_ven(&self, uuid: &str) -> AppResult<Option<CapAlertDetail>> {
        let uuid = validate_path_segment(uuid, "uuid")?;
        let cache_key = format!("magma:public:cap:ven:{uuid}");
        let path = format!("/api/public/cap/ven/{uuid}");
        self.fetch_public_cap_detail(&cache_key, &path).await
    }

    pub async fn fetch_my_location(&self, lat: f64, lng: f64) -> AppResult<MyLocationData> {
        // CF-10: enforce Indonesia bounding box before touching upstream public API.
        if !is_in_indonesia_bbox(lat, lng) {
            return Err(AppError::BadRequest(format!(
                "coordinates ({lat}, {lng}) are outside Indonesia bounding box (lat -11.5..=6.5, lng 94.5..=141.5)"
            )));
        }

        let cache_key = format!("magma:public:my-location:{lat:.4}:{lng:.4}");
        if let Some(cached) = self.read_cached_json::<MyLocationData>(&cache_key).await {
            return Ok(cached);
        }

        let path = "/api/public/geohazard/my-location";
        let url = format!("{}{path}", self.base_url());
        let lat_str = lat.to_string();
        let lng_str = lng.to_string();

        let response = self
            .http
            .get(&url)
            .query(&[("lat", lat_str.as_str()), ("lng", lng_str.as_str())])
            .send()
            .await
            .map_err(|err| {
                AppError::Upstream(format!(
                    "MAGMA public request to {path} failed: {}",
                    err.without_url()
                ))
            })?;

        let status = response.status();
        match status {
            StatusCode::OK => {
                let value: serde_json::Value = response.json().await.map_err(|err| {
                    AppError::Upstream(format!(
                        "failed to decode MAGMA {path} response: {}",
                        err.without_url()
                    ))
                })?;
                let parsed = parse_my_location(value)?;
                self.write_cached_json(&cache_key, &parsed, MY_LOCATION_CACHE_TTL_SECS)
                    .await;
                Ok(parsed)
            }
            StatusCode::BAD_REQUEST => Err(AppError::BadRequest(format!(
                "MAGMA rejected my-location coordinates ({lat}, {lng})"
            ))),
            StatusCode::TOO_MANY_REQUESTS => {
                let retry_after_secs =
                    parse_retry_after_secs(response.headers(), DEFAULT_V2_RETRY_AFTER_SECS);
                Err(AppError::RateLimited {
                    message: format!("MAGMA public endpoint {path} rate limited"),
                    retry_after_secs,
                })
            }
            other => Err(AppError::Upstream(format!(
                "MAGMA public endpoint {path} returned HTTP {}",
                other.as_u16()
            ))),
        }
    }

    pub async fn fetch_wms_tile(&self, query_params: &[(String, String)]) -> AppResult<Vec<u8>> {
        let cache_key = build_wms_cache_key(query_params);
        if let Some(cached) = self.read_cached_bytes(&cache_key).await {
            return Ok(cached);
        }

        let path = "/api/public/geohazard/map-layer/wms";
        let url = format!("{}{path}", self.base_url());
        let response = self
            .http
            .get(&url)
            .query(query_params)
            .send()
            .await
            .map_err(|err| {
                AppError::Upstream(format!(
                    "MAGMA WMS request to {path} failed: {}",
                    err.without_url()
                ))
            })?;

        let status = response.status();
        match status {
            StatusCode::OK => {
                // Reject GeoServer XML/HTML error pages returned with HTTP 200 before caching.
                if let Some(raw_ct) = response.headers().get(CONTENT_TYPE) {
                    let media_type = raw_ct
                        .to_str()
                        .ok()
                        .and_then(|s| s.split(';').next())
                        .map(|s| s.trim().to_ascii_lowercase())
                        .unwrap_or_default();
                    if !media_type.starts_with("image/") {
                        return Err(AppError::Upstream(format!(
                            "MAGMA WMS returned unexpected content-type '{media_type}'"
                        )));
                    }
                }

                let bytes = response
                    .bytes()
                    .await
                    .map_err(|err| {
                        AppError::Upstream(format!(
                            "failed to read MAGMA WMS tile bytes: {}",
                            err.without_url()
                        ))
                    })?
                    .to_vec();
                if !bytes.starts_with(PNG_SIGNATURE) {
                    return Err(AppError::Upstream(
                        "MAGMA WMS response body is not a valid PNG image".to_owned(),
                    ));
                }

                self.write_cached_bytes(&cache_key, &bytes, WMS_CACHE_TTL_SECS)
                    .await;
                Ok(bytes)
            }
            StatusCode::BAD_REQUEST => Err(AppError::BadRequest(
                "MAGMA WMS rejected tile request parameters".to_owned(),
            )),
            StatusCode::NOT_FOUND => Err(AppError::NotFound(
                "MAGMA WMS tile or layer not found".to_owned(),
            )),
            StatusCode::TOO_MANY_REQUESTS => {
                let retry_after_secs =
                    parse_retry_after_secs(response.headers(), DEFAULT_V2_RETRY_AFTER_SECS);
                Err(AppError::RateLimited {
                    message: "MAGMA WMS endpoint rate limited".to_owned(),
                    retry_after_secs,
                })
            }
            other => Err(AppError::Upstream(format!(
                "MAGMA WMS endpoint returned HTTP {}",
                other.as_u16()
            ))),
        }
    }

    async fn fetch_public_cap_detail(
        &self,
        cache_key: &str,
        path: &str,
    ) -> AppResult<Option<CapAlertDetail>> {
        if let Some(cached) = self.read_cached_json::<CapAlertDetail>(cache_key).await {
            return Ok(Some(cached));
        }

        let Some(xml) = self.send_public_text(path).await? else {
            return Ok(None);
        };

        let detail = parse_cap_alert(&xml)?;
        self.write_cached_json(cache_key, &detail, CAP_DETAIL_CACHE_TTL_SECS)
            .await;
        Ok(Some(detail))
    }

    // CF-01: /api/public/** endpoints do not send Bearer tokens and do not consume /api/v2 quota.
    async fn send_public_text(&self, path: &str) -> AppResult<Option<String>> {
        let url = format!("{}{path}", self.base_url());
        let mut can_retry = path == CAP_FEED_PATH;

        loop {
            let response = match self.http.get(&url).send().await {
                Ok(response) => response,
                Err(err) if can_retry && (err.is_request() || err.is_timeout()) => {
                    can_retry = false;
                    tokio::time::sleep(CAP_FEED_RETRY_DELAY).await;
                    continue;
                }
                Err(err) => {
                    return Err(AppError::Upstream(format!(
                        "MAGMA public request to {path} failed: {}",
                        err.without_url()
                    )));
                }
            };

            return match response.status() {
                StatusCode::OK => match response.text().await {
                    Ok(body) => Ok(Some(body)),
                    Err(_) if can_retry => {
                        can_retry = false;
                        tokio::time::sleep(CAP_FEED_RETRY_DELAY).await;
                        continue;
                    }
                    Err(err) => Err(AppError::Upstream(format!(
                        "failed to read MAGMA public response from {path}: {}",
                        err.without_url()
                    ))),
                },
                StatusCode::NOT_FOUND => Ok(None),
                StatusCode::TOO_MANY_REQUESTS => {
                    let retry_after_secs =
                        parse_retry_after_secs(response.headers(), DEFAULT_V2_RETRY_AFTER_SECS);
                    Err(AppError::RateLimited {
                        message: format!("MAGMA public endpoint {path} rate limited"),
                        retry_after_secs,
                    })
                }
                other => Err(AppError::Upstream(format!(
                    "MAGMA public endpoint {path} returned HTTP {}",
                    other.as_u16()
                ))),
            };
        }
    }

    async fn get_v2_json<T, F>(
        &self,
        cache_key: &str,
        ttl_secs: u64,
        path: &str,
        query: &[(&str, &str)],
        parser: F,
    ) -> AppResult<T>
    where
        T: Serialize + DeserializeOwned + Sync,
        F: FnOnce(serde_json::Value) -> AppResult<T>,
    {
        if let Some(cached) = self.read_cached_json::<T>(cache_key).await {
            return Ok(cached);
        }

        let stale_key = stale_cache_key(cache_key);

        if let Some(retry_after_secs) = self.active_v2_backoff_secs().await {
            return self
                .stale_or_error(
                    &stale_key,
                    AppError::RateLimited {
                        message: format!("MAGMA v2 API is in rate-limit backoff for {path}"),
                        retry_after_secs,
                    },
                )
                .await;
        }

        let used = self.daily_quota_used().await;
        if used >= DAILY_QUOTA_CEILING {
            return self
                .stale_or_error(
                    &stale_key,
                    AppError::RateLimited {
                        message: format!(
                            "MAGMA daily quota safety ceiling reached ({used}/{DAILY_QUOTA_CEILING})"
                        ),
                        retry_after_secs: secs_until_utc_midnight(Timestamp::now()),
                    },
                )
                .await;
        }

        let token = match self.token_manager.get_valid_token().await {
            Ok(token) => token,
            Err(err @ (AppError::RateLimited { .. } | AppError::Upstream(_))) => {
                return self.stale_or_error(&stale_key, err).await;
            }
            Err(err) => return Err(err),
        };

        let url = format!("{}{path}", self.base_url());
        let mut response = match self.send_v2_request(&url, path, query, &token).await {
            Ok(resp) => resp,
            Err(err) => return self.stale_or_error(&stale_key, err).await,
        };

        if response.status() == StatusCode::UNAUTHORIZED {
            tracing::warn!(
                path,
                "MAGMA v2 returned HTTP 401; forcing token refresh if stale and retrying once"
            );
            let refreshed = match self
                .token_manager
                .force_refresh_if_stale(Some(&token))
                .await
            {
                Ok(token) => token,
                Err(err @ (AppError::RateLimited { .. } | AppError::Upstream(_))) => {
                    return self.stale_or_error(&stale_key, err).await;
                }
                Err(err) => return Err(err),
            };
            response = match self.send_v2_request(&url, path, query, &refreshed).await {
                Ok(resp) => resp,
                Err(err) => return self.stale_or_error(&stale_key, err).await,
            };
        }

        let status = response.status();
        match status {
            StatusCode::OK => {
                let bytes = match response.bytes().await {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        let message = if err.is_timeout() {
                            format!("timed out reading MAGMA {path} response body")
                        } else {
                            format!(
                                "failed to read MAGMA {path} response body: {}",
                                err.without_url()
                            )
                        };
                        return self
                            .stale_or_error(&stale_key, AppError::Upstream(message))
                            .await;
                    }
                };
                let parsed = serde_json::from_slice(&bytes)
                    .map_err(|err| {
                        AppError::Upstream(format!("invalid JSON from MAGMA {path}: {err}"))
                    })
                    .and_then(parser);
                let parsed = match parsed {
                    Ok(parsed) => parsed,
                    Err(err) => return self.stale_or_error(&stale_key, err).await,
                };
                self.write_cached_json(cache_key, &parsed, ttl_secs).await;
                self.write_cached_json(&stale_key, &parsed, STALE_CACHE_TTL_SECS)
                    .await;
                Ok(parsed)
            }
            StatusCode::TOO_MANY_REQUESTS => {
                let retry_after_secs =
                    parse_retry_after_secs(response.headers(), DEFAULT_V2_RETRY_AFTER_SECS);
                let clamped = retry_after_secs.min(MAX_BACKOFF_SECS) as i64;
                let backoff_until = Timestamp::now() + Duration::from_secs(clamped);

                if let Err(err) = self
                    .cache
                    .set_backoff_until(V2_BACKOFF_KEY, backoff_until)
                    .await
                {
                    tracing::warn!(error = %err, "failed to store MAGMA v2 backoff in cache");
                }

                tracing::warn!(
                    path,
                    retry_after_secs,
                    backoff_until = %backoff_until,
                    "MAGMA v2 returned HTTP 429; activating backoff"
                );

                self.stale_or_error(
                    &stale_key,
                    AppError::RateLimited {
                        message: format!("MAGMA v2 endpoint {path} returned HTTP 429"),
                        retry_after_secs,
                    },
                )
                .await
            }
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                Err(AppError::Unauthorized(format!(
                    "MAGMA v2 endpoint {path} rejected token with HTTP {}",
                    status.as_u16()
                )))
            }
            StatusCode::NOT_FOUND => Err(AppError::NotFound(format!(
                "MAGMA v2 endpoint {path} returned HTTP 404"
            ))),
            other => {
                self.stale_or_error(
                    &stale_key,
                    AppError::Upstream(format!(
                        "MAGMA v2 endpoint {path} returned HTTP {}",
                        other.as_u16()
                    )),
                )
                .await
            }
        }
    }

    async fn send_v2_request(
        &self,
        url: &str,
        path: &str,
        query: &[(&str, &str)],
        token: &str,
    ) -> AppResult<reqwest::Response> {
        if let Err(err) = self.cache.incr_daily_quota().await {
            tracing::warn!(path, error = %err, "failed to increment MAGMA daily quota counter");
        }

        self.http
            .get(url)
            .timeout(StdDuration::from_secs(V2_HTTP_TIMEOUT_SECS))
            .query(query)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| {
                AppError::Upstream(format!(
                    "MAGMA v2 request to {path} failed: {}",
                    err.without_url()
                ))
            })
    }

    async fn active_v2_backoff_secs(&self) -> Option<u64> {
        let now = Timestamp::now();
        match self.cache.get_backoff_until(V2_BACKOFF_KEY).await {
            Ok(Some(until)) if until > now => Some(secs_until(until, now)),
            Ok(_) => None,
            Err(err) => {
                tracing::warn!(error = %err, "failed to check MAGMA v2 backoff in cache");
                None
            }
        }
    }

    async fn stale_or_error<T: DeserializeOwned>(
        &self,
        stale_key: &str,
        err: AppError,
    ) -> AppResult<T> {
        if REQUIRE_FRESH_MAGMA.try_with(|_| ()).is_ok() {
            return Err(err);
        }
        if let Some(stale) = self.read_cached_json::<T>(stale_key).await {
            tracing::warn!(
                stale_key,
                error = %err,
                "serving stale cached MAGMA payload after upstream failure"
            );
            return Ok(stale);
        }
        Err(err)
    }

    async fn read_cached_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        match self.cache.get_json::<T>(key).await {
            Ok(value) => value,
            Err(err) => {
                tracing::warn!(key, error = %err, "failed to read cached MAGMA JSON");
                None
            }
        }
    }

    async fn write_cached_json<T: Serialize + Sync>(&self, key: &str, value: &T, ttl_secs: u64) {
        if let Err(err) = self.cache.set_json_ex(key, value, ttl_secs).await {
            tracing::warn!(key, error = %err, "failed to write cached MAGMA JSON");
        }
    }

    async fn read_cached_bytes(&self, key: &str) -> Option<Vec<u8>> {
        match self.cache.get_bytes(key).await {
            Ok(value) => value,
            Err(err) => {
                tracing::warn!(key, error = %err, "failed to read cached MAGMA bytes");
                None
            }
        }
    }

    async fn write_cached_bytes(&self, key: &str, bytes: &[u8], ttl_secs: u64) {
        if let Err(err) = self.cache.set_bytes_ex(key, bytes, ttl_secs).await {
            tracing::warn!(key, error = %err, "failed to write cached MAGMA bytes");
        }
    }

    fn base_url(&self) -> &str {
        self.config.magma_base_url.trim_end_matches('/')
    }
}

fn add_env_root_certs(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    let Ok(raw_path) = std::env::var("SSL_CERT_FILE") else {
        return builder;
    };
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return builder;
    }
    add_root_certs_from_path(builder, std::path::Path::new(trimmed))
}

fn add_root_certs_from_path(
    mut builder: reqwest::ClientBuilder,
    path: &std::path::Path,
) -> reqwest::ClientBuilder {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "failed to read SSL_CERT_FILE root certificate bundle; using default trust store"
            );
            return builder;
        }
    };

    let certs = match reqwest::Certificate::from_pem_bundle(&bytes) {
        Ok(certs) => certs,
        Err(err) => {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "failed to parse PEM certificates from SSL_CERT_FILE; using default trust store"
            );
            return builder;
        }
    };

    if certs.is_empty() {
        tracing::warn!(
            path = %path.display(),
            "SSL_CERT_FILE contained no PEM certificates; using default trust store"
        );
        return builder;
    }

    for cert in certs {
        builder = builder.add_root_certificate(cert);
    }
    builder
}

fn is_loopback_url(url: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }

    let bare_host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    bare_host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn stale_cache_key(fresh_key: &str) -> String {
    format!("stale:{fresh_key}")
}

fn validate_path_segment<'a>(raw: &'a str, label: &str) -> AppResult<&'a str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(AppError::BadRequest(format!(
            "invalid {label} path parameter"
        )));
    }
    Ok(trimmed)
}

fn build_wms_cache_key(query_params: &[(String, String)]) -> String {
    let mut pairs: Vec<(&str, &str)> = query_params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    pairs.sort_unstable();

    let mut key = String::from("magma:public:wms:");
    for (idx, (k, v)) in pairs.into_iter().enumerate() {
        if idx > 0 {
            key.push('&');
        }
        key.push_str(k);
        key.push('=');
        key.push_str(v);
    }
    key
}

fn parse_retry_after_secs(headers: &HeaderMap, default_secs: u64) -> u64 {
    headers
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
        .unwrap_or(default_secs)
}

fn secs_until(until: Timestamp, now: Timestamp) -> u64 {
    let millis = until.duration_since(now).as_millis();
    if millis <= 0 {
        return 1;
    }
    millis.saturating_add(999).div_euclid(1000).max(1) as u64
}

fn secs_until_utc_midnight(now: Timestamp) -> u64 {
    // Unix days are UTC days. Round the remaining interval up to a whole second.
    (86_400 - now.as_second().rem_euclid(86_400)) as u64
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use axum::{
        Json, Router,
        extract::{Query, State},
        response::IntoResponse,
        routing::{get, post},
    };
    use http::{
        HeaderMap as AxumHeaderMap, StatusCode as AxumStatusCode,
        header::{
            AUTHORIZATION, CONTENT_TYPE as HTTP_CONTENT_TYPE, HeaderValue,
            RETRY_AFTER as HTTP_RETRY_AFTER,
        },
    };
    use serde_json::json;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        sync::Notify,
    };

    use super::*;
    use crate::models::magma::StoredToken;

    // Valid 1x1 fully transparent RGBA(0, 0, 0, 0) PNG used by local WMS mock server tests.
    const TRANSPARENT_1X1_PNG: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60,
        0x00, 0x02, 0x00, 0x00, 0x05, 0x00, 0x01, 0x7A, 0x5E, 0xAB, 0x3F, 0x00, 0x00, 0x00, 0x00,
        0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    fn live_config(base_url: &str) -> AppConfig {
        let mut cfg = AppConfig::default_for_tests();
        cfg.magma_base_url = base_url.to_owned();
        cfg.magma_app_id = Some("sigap-test-app".to_owned());
        cfg.magma_secret_key = Some("sigap-test-secret".to_owned());
        cfg
    }

    #[tokio::test]
    async fn missing_credentials_reports_status_and_rejects_v2_requests() {
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let client = MagmaClient::new(AppConfig::default_for_tests(), pg, cache)
            .expect("MagmaClient should initialize without credentials");

        assert_eq!(client.token_status().await, TokenStatus::MissingCredentials);
        assert_eq!(client.daily_quota_used().await, 0);

        let err = client
            .fetch_volcano_list()
            .await
            .expect_err("v2 request without credentials must fail with Unauthorized");
        assert!(matches!(err, AppError::Unauthorized(_)));
        assert_eq!(err.error_code(), "UNAUTHORIZED");
        assert_eq!(client.daily_quota_used().await, 0);
    }

    #[tokio::test]
    async fn mock_upstream_fetches_all_core_magma_endpoints_and_tracks_quota() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let client = MagmaClient::new(cfg, pg, cache).expect("mock MagmaClient");

        assert_eq!(client.token_status().await, TokenStatus::Uninitialized);
        assert_eq!(client.daily_quota_used().await, 0);

        let volcanoes = client
            .fetch_volcano_list()
            .await
            .expect("mock volcano list");
        assert!(!volcanoes.is_empty());
        assert!(volcanoes.iter().any(|v| v.ga_code == "MER"));
        assert!(volcanoes.iter().any(|v| v.ga_code == "SMR"));
        assert!(matches!(
            client.token_status().await,
            TokenStatus::Valid { .. }
        ));

        let vonas = client.fetch_vona_list().await.expect("mock vona list");
        assert!(!vonas.is_empty());

        let vars = client.fetch_var_list().await.expect("mock var list");
        assert!(!vars.is_empty());

        let vens = client.fetch_ven_list().await.expect("mock ven list");
        assert!(!vens.is_empty());

        let gm = client
            .fetch_ground_movements()
            .await
            .expect("mock ground movements");
        assert!(!gm.is_empty());

        let press = client
            .fetch_press_releases()
            .await
            .expect("mock press releases");
        assert!(!press.is_empty());

        let provinces = client.fetch_provinces().await.expect("mock provinces");
        assert!(!provinces.is_empty());

        let cities = client.fetch_cities("34").await.expect("mock cities");
        assert!(!cities.is_empty());

        // 8 authenticated /api/v2 endpoints were fetched once each.
        assert_eq!(client.daily_quota_used().await, 8);

        // Public CAP endpoints must not consume /api/v2 daily quota.
        let cap_feed = client.fetch_cap_feed().await.expect("mock cap feed");
        assert!(!cap_feed.is_empty());

        assert!(
            client
                .fetch_cap_vona("2026SMR2280")
                .await
                .expect("mock cap vona")
                .is_some()
        );
        assert!(
            client
                .fetch_cap_ven("1ab9e0cb-575f-490c-b082-2aa1954d4554")
                .await
                .expect("mock cap ven")
                .is_some()
        );
        assert_eq!(client.daily_quota_used().await, 8);
    }

    #[tokio::test]
    async fn cap_feed_retries_truncated_response_before_using_stale_cache() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let feed = "<feed><entry><id>magma:current</id><title>CAP alert</title>\
                        <updated>2026-12-12T06:00:00Z</updated></entry></feed>";
            for (body, length) in [("<feed>", 100), (feed, feed.len())] {
                let (socket, _) = listener.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                let mut line = String::new();
                socket.read_line(&mut line).await.unwrap();
                assert!(line.starts_with("GET /api/public/cap/feed "));
                loop {
                    line.clear();
                    let read = socket.read_line(&mut line).await.unwrap();
                    assert_ne!(read, 0, "request closed before end of headers");
                    if line == "\r\n" {
                        break;
                    }
                }
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                );
                socket
                    .get_mut()
                    .write_all(response.as_bytes())
                    .await
                    .unwrap();
                socket.get_mut().shutdown().await.unwrap();
            }
        });

        let cache = Arc::new(RedisCache::new_in_memory());
        cache
            .set_json_ex(
                "stale:magma:public:cap:feed",
                &Vec::<CapFeedEntry>::new(),
                600,
            )
            .await
            .unwrap();
        let pg = Arc::new(PgStore::new_in_memory());
        let client = MagmaClient::new(live_config(&base_url), pg, cache).unwrap();

        let entries = client.fetch_cap_feed().await.expect("retry should recover");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "magma:current");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn cf10_my_location_rejects_outside_indonesia_and_accepts_merapi() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let client = MagmaClient::new(cfg, pg, cache).expect("mock MagmaClient");

        let err = client
            .fetch_my_location(37.77, -122.41)
            .await
            .expect_err("San Francisco coordinates must be rejected by CF-10 bbox");
        assert_eq!(err.error_code(), "BAD_REQUEST");

        let merapi = client
            .fetch_my_location(-7.542, 110.446)
            .await
            .expect("Merapi coordinates must be accepted");
        assert_eq!(merapi.provinsi.as_deref(), Some("JAWA TENGAH"));
        assert_eq!(merapi.volcano.as_ref().and_then(|v| v.indga), Some(3));
    }

    #[tokio::test]
    async fn visual_cameras_filter_and_wms_png_tile_cache_work_over_http() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let client = MagmaClient::new(cfg, pg, cache.clone()).expect("mock MagmaClient");

        let all = client
            .fetch_visual_cameras(None)
            .await
            .expect("all mock visual cameras");
        assert!(!all.is_empty());

        let target_code = all[0].volcano_code.to_ascii_lowercase();
        let filtered = client
            .fetch_visual_cameras(Some(&target_code))
            .await
            .expect("filtered visual cameras");
        assert!(!filtered.is_empty());
        assert!(
            filtered
                .iter()
                .all(|cam| cam.volcano_code.eq_ignore_ascii_case(&target_code))
        );

        let none_matching = client
            .fetch_visual_cameras(Some("ZZZ_NONE"))
            .await
            .expect("non-matching volcano code returns empty list");
        assert!(none_matching.is_empty());

        let params = vec![
            ("service".to_owned(), "WMS".to_owned()),
            ("request".to_owned(), "GetMap".to_owned()),
            ("styles".to_owned(), String::new()),
        ];
        let tile = client.fetch_wms_tile(&params).await.expect("mock WMS tile");
        assert!(tile.starts_with(PNG_SIGNATURE));
        assert_eq!(
            cache
                .get_bytes(&build_wms_cache_key(&params))
                .await
                .expect("read cached mock wms tile"),
            Some(tile)
        );
    }

    #[derive(Clone)]
    struct MockUpstreamState {
        login_hits: Arc<AtomicUsize>,
        volcano_hits: Arc<AtomicUsize>,
        cap_hits: Arc<AtomicUsize>,
        saw_public_auth_header: Arc<AtomicBool>,
        force_rate_limit: Arc<AtomicBool>,
    }

    async fn spawn_mock_magma(state: MockUpstreamState) -> String {
        let app = Router::new()
            .route(
                "/api/login/stakeholder",
                post(|State(st): State<MockUpstreamState>| async move {
                    let count = st.login_hits.fetch_add(1, Ordering::SeqCst) + 1;
                    (
                        AxumStatusCode::OK,
                        Json(json!({
                            "token": format!("fresh-token-{count}"),
                            "type": "Bearer",
                            "days_remaining": 300,
                            "expired_at": "2028-04-09 00:00:00"
                        })),
                    )
                }),
            )
            .route(
                "/api/v2/volcano/list",
                get(
                    |State(st): State<MockUpstreamState>, headers: AxumHeaderMap| async move {
                        st.volcano_hits.fetch_add(1, Ordering::SeqCst);
                        if st.force_rate_limit.load(Ordering::SeqCst) {
                            let mut resp = (
                                AxumStatusCode::TOO_MANY_REQUESTS,
                                Json(json!({ "message": "rate limited" })),
                            )
                                .into_response();
                            resp.headers_mut()
                                .insert(HTTP_RETRY_AFTER, HeaderValue::from_static("45"));
                            return resp;
                        }

                        let auth = headers
                            .get(AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default();
                        if auth == "Bearer expired-token" {
                            return (
                                AxumStatusCode::UNAUTHORIZED,
                                Json(json!({ "message": "Unauthenticated." })),
                            )
                                .into_response();
                        }

                        (
                            AxumStatusCode::OK,
                            Json(json!([
                                {
                                    "ga_code": "MER",
                                    "smithsonian_id": 263250,
                                    "ga_nama_gapi": "Merapi",
                                    "ga_status": 3,
                                    "has_vona": false
                                }
                            ])),
                        )
                            .into_response()
                    },
                ),
            )
            .route(
                "/api/public/cap/feed",
                get(
                    |State(st): State<MockUpstreamState>, headers: AxumHeaderMap| async move {
                        st.cap_hits.fetch_add(1, Ordering::SeqCst);
                        if headers.contains_key(AUTHORIZATION) {
                            st.saw_public_auth_header.store(true, Ordering::SeqCst);
                        }
                        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <entry>
    <id>urn:magma:vona:2026SMR2280</id>
    <title>Semeru - Volcanic Ash - ORANGE</title>
    <updated>2026-12-05T08:59:00+07:00</updated>
  </entry>
</feed>"#;
                        (AxumStatusCode::OK, xml)
                    },
                ),
            )
            .with_state(state);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock magma server");
        let addr = listener.local_addr().expect("mock magma addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn live_mode_retries_once_on_401_caches_v2_and_skips_auth_for_public_cap() {
        let state = MockUpstreamState {
            login_hits: Arc::new(AtomicUsize::new(0)),
            volcano_hits: Arc::new(AtomicUsize::new(0)),
            cap_hits: Arc::new(AtomicUsize::new(0)),
            saw_public_auth_header: Arc::new(AtomicBool::new(false)),
            force_rate_limit: Arc::new(AtomicBool::new(false)),
        };
        let base_url = spawn_mock_magma(state.clone()).await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());

        // Pre-seed a token that upstream rejects with 401 to verify single force_refresh retry.
        cache
            .set_token_ex(
                &StoredToken {
                    app_id: "sigap-test-app".to_owned(),
                    token: "expired-token".to_owned(),
                    token_type: "Bearer".to_owned(),
                    expired_at: Timestamp::now() + Duration::from_hours(2),
                    backoff_until: None,
                },
                7200,
            )
            .await
            .expect("seed initial token");

        let client =
            MagmaClient::new(live_config(&base_url), pg, cache.clone()).expect("live MagmaClient");

        let volcanoes = client
            .fetch_volcano_list()
            .await
            .expect("should refresh on 401 and succeed");
        assert_eq!(volcanoes.len(), 1);
        assert_eq!(volcanoes[0].ga_code, "MER");
        assert_eq!(state.login_hits.load(Ordering::SeqCst), 1);
        assert_eq!(state.volcano_hits.load(Ordering::SeqCst), 2);
        assert_eq!(client.daily_quota_used().await, 2);

        // Second call must hit cache without consuming quota or calling upstream.
        let cached = client
            .fetch_volcano_list()
            .await
            .expect("cached volcano list");
        assert_eq!(cached.len(), 1);
        assert_eq!(state.volcano_hits.load(Ordering::SeqCst), 2);
        assert_eq!(client.daily_quota_used().await, 2);

        // Public CAP feed must omit Authorization and must not increment /api/v2 daily quota.
        let cap_entries = client.fetch_cap_feed().await.expect("public CAP feed");
        assert_eq!(cap_entries.len(), 1);
        assert!(!state.saw_public_auth_header.load(Ordering::SeqCst));
        assert_eq!(state.cap_hits.load(Ordering::SeqCst), 1);
        assert_eq!(client.daily_quota_used().await, 2);
    }

    #[tokio::test]
    async fn live_mode_429_sets_v2_backoff_and_returns_stale_or_rate_limited() {
        let state = MockUpstreamState {
            login_hits: Arc::new(AtomicUsize::new(0)),
            volcano_hits: Arc::new(AtomicUsize::new(0)),
            cap_hits: Arc::new(AtomicUsize::new(0)),
            saw_public_auth_header: Arc::new(AtomicBool::new(false)),
            force_rate_limit: Arc::new(AtomicBool::new(true)),
        };
        let base_url = spawn_mock_magma(state.clone()).await;

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        cache
            .set_token_ex(
                &StoredToken {
                    app_id: "sigap-test-app".to_owned(),
                    token: "valid-token".to_owned(),
                    token_type: "Bearer".to_owned(),
                    expired_at: Timestamp::now() + Duration::from_hours(2),
                    backoff_until: None,
                },
                7200,
            )
            .await
            .expect("seed token");

        let client =
            MagmaClient::new(live_config(&base_url), pg, cache.clone()).expect("live MagmaClient");

        // Without stale data, 429 must return RateLimited and persist v2 backoff.
        let err = client
            .fetch_volcano_list()
            .await
            .expect_err("cold 429 should return RateLimited");
        assert_eq!(err.error_code(), "RATE_LIMITED");
        assert!(
            cache
                .get_backoff_until(V2_BACKOFF_KEY)
                .await
                .expect("read v2 backoff")
                .is_some()
        );
        assert_eq!(state.volcano_hits.load(Ordering::SeqCst), 1);

        // Seed stale payload; subsequent request during backoff must serve stale without hitting upstream.
        let stale_volcanoes = vec![VolcanoItem {
            ga_code: "SMR".to_owned(),
            ga_nama_gapi: "Semeru".to_owned(),
            ga_status: 3,
            ..VolcanoItem::default()
        }];
        cache
            .set_json_ex("stale:magma:v2:volcano:list", &stale_volcanoes, 3600)
            .await
            .expect("seed stale volcano list");

        let served_stale = client
            .fetch_volcano_list()
            .await
            .expect("backoff with stale cache must serve stale payload");
        assert_eq!(served_stale.len(), 1);
        assert_eq!(served_stale[0].ga_code, "SMR");
        let live_result = with_fresh_magma(client.fetch_volcano_list()).await;
        assert!(matches!(live_result, Err(AppError::RateLimited { .. })));
        assert_eq!(state.volcano_hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn failed_v2_response_body_serves_stale_catalog_without_refreshing_it() {
        for (body, length, expected_error) in [
            (
                "[",
                40,
                "failed to read MAGMA /api/v2/volcano/list response body",
            ),
            ("<html/>", 7, "invalid JSON from MAGMA /api/v2/volcano/list"),
            ("{}", 2, "unexpected magma array envelope"),
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                for _ in 0..2 {
                    let (socket, _) = listener.accept().await.unwrap();
                    let mut socket = BufReader::new(socket);
                    let mut line = String::new();
                    loop {
                        line.clear();
                        let read = socket.read_line(&mut line).await.unwrap();
                        assert_ne!(read, 0, "request closed before end of headers");
                        if line == "\r\n" {
                            break;
                        }
                    }
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                    );
                    socket
                        .get_mut()
                        .write_all(response.as_bytes())
                        .await
                        .unwrap();
                    socket.get_mut().shutdown().await.unwrap();
                }
            });

            let cache = Arc::new(RedisCache::new_in_memory());
            cache
                .set_token_ex(
                    &StoredToken {
                        app_id: "sigap-test-app".to_owned(),
                        token: "valid-token".to_owned(),
                        token_type: "Bearer".to_owned(),
                        expired_at: Timestamp::now() + Duration::from_hours(2),
                        backoff_until: None,
                    },
                    7200,
                )
                .await
                .unwrap();
            let fetched_at = Timestamp::now() - Duration::from_mins(45);
            cache
                .set_json_ex(
                    &stale_cache_key(VOLCANO_LIST_CACHE_KEY),
                    &CachedVolcanoList::Recorded {
                        fetched_at,
                        volcanoes: vec![VolcanoItem {
                            ga_code: "SMR".to_owned(),
                            ..VolcanoItem::default()
                        }],
                    },
                    3600,
                )
                .await
                .unwrap();
            let client = MagmaClient::new(
                live_config(&base_url),
                Arc::new(PgStore::new_in_memory()),
                cache.clone(),
            )
            .unwrap();
            let (served_at, volcanoes) = client.fetch_volcano_catalog().await.unwrap();
            assert_eq!(served_at, Some(fetched_at));
            assert_eq!(volcanoes[0].ga_code, "SMR");
            assert!(
                cache
                    .get_bytes(VOLCANO_LIST_CACHE_KEY)
                    .await
                    .unwrap()
                    .is_none()
            );

            let cold_client = MagmaClient::new(
                live_config(&base_url),
                Arc::new(PgStore::new_in_memory()),
                Arc::new(RedisCache::new_in_memory()),
            )
            .unwrap();
            let token = cache.get_token("sigap-test-app").await.unwrap().unwrap();
            cold_client.cache.set_token_ex(&token, 7200).await.unwrap();
            let err = cold_client.fetch_volcano_catalog().await.unwrap_err();
            assert!(err.to_string().contains(expected_error), "{err}");
            server.await.unwrap();
        }
    }

    #[test]
    fn is_loopback_url_matches_local_hosts_only() {
        assert!(is_loopback_url("http://127.0.0.1:8080"));
        assert!(is_loopback_url("https://127.0.0.1/data"));
        assert!(is_loopback_url("http://localhost:3000/api"));
        assert!(is_loopback_url("https://LOCALHOST/data"));
        assert!(is_loopback_url("http://[::1]:8080"));
        assert!(is_loopback_url("https://[::1]/data"));

        assert!(!is_loopback_url("https://vsi.esdm.go.id/data"));
        assert!(!is_loopback_url("http://localhost.example.com"));
        assert!(!is_loopback_url("http://127.0.0.1.nip.io"));
        assert!(!is_loopback_url(r"http://evil.example\@localhost"));
        assert!(!is_loopback_url("http://[::1]evil.example"));
        assert!(!is_loopback_url("http://localhost@evil.example"));
        assert!(!is_loopback_url("ftp://127.0.0.1/file"));
        assert!(!is_loopback_url("not-a-url"));
    }

    #[derive(Clone)]
    struct Staggered401State {
        login_hits: Arc<AtomicUsize>,
        var_started: Arc<Notify>,
        release_var_401: Arc<Notify>,
    }

    #[tokio::test]
    async fn live_mode_staggered_concurrent_401_triggers_only_one_login() {
        let state = Staggered401State {
            login_hits: Arc::new(AtomicUsize::new(0)),
            var_started: Arc::new(Notify::new()),
            release_var_401: Arc::new(Notify::new()),
        };

        let app = Router::new()
            .route(
                "/api/login/stakeholder",
                post(|State(st): State<Staggered401State>| async move {
                    let count = st.login_hits.fetch_add(1, Ordering::SeqCst) + 1;
                    (
                        AxumStatusCode::OK,
                        Json(json!({
                            "token": format!("fresh-token-{count}"),
                            "type": "Bearer",
                            "days_remaining": 300,
                            "expired_at": "2028-04-09 00:00:00"
                        })),
                    )
                }),
            )
            .route(
                "/api/v2/volcano/list",
                get(|headers: AxumHeaderMap| async move {
                    let auth = headers
                        .get(AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default();
                    if auth == "Bearer expired-token" {
                        return (
                            AxumStatusCode::UNAUTHORIZED,
                            Json(json!({ "message": "Unauthenticated." })),
                        )
                            .into_response();
                    }
                    (
                        AxumStatusCode::OK,
                        Json(json!([
                            { "ga_code": "MER", "ga_nama_gapi": "Merapi", "ga_status": 3 }
                        ])),
                    )
                        .into_response()
                }),
            )
            .route(
                "/api/v2/volcano/var",
                get(
                    |State(st): State<Staggered401State>, headers: AxumHeaderMap| async move {
                        let auth = headers
                            .get(AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default();
                        if auth == "Bearer expired-token" {
                            st.var_started.notify_one();
                            st.release_var_401.notified().await;
                            return (
                                AxumStatusCode::UNAUTHORIZED,
                                Json(json!({ "message": "Unauthenticated." })),
                            )
                                .into_response();
                        }
                        (
                            AxumStatusCode::OK,
                            Json(json!([
                                {
                                    "gunung_api": { "code": "MER", "nama": "Merapi", "status": 3 },
                                    "laporan_terakhir": null
                                }
                            ])),
                        )
                            .into_response()
                    },
                ),
            )
            .with_state(state.clone());

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind staggered 401 server");
        let addr = listener.local_addr().expect("staggered 401 addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        cache
            .set_token_ex(
                &StoredToken {
                    app_id: "sigap-test-app".to_owned(),
                    token: "expired-token".to_owned(),
                    token_type: "Bearer".to_owned(),
                    expired_at: Timestamp::now() + Duration::from_hours(2),
                    backoff_until: None,
                },
                7200,
            )
            .await
            .expect("seed expired token");

        let client = MagmaClient::new(live_config(&format!("http://{addr}")), pg, cache)
            .expect("live MagmaClient");

        // Task B enters /api/v2/volcano/var with `expired-token` and pauses before receiving 401.
        let client_b = client.clone();
        let var_task = tokio::spawn(async move { client_b.fetch_var_list().await });
        state.var_started.notified().await;

        // Task A triggers the sole stakeholder login and rotates the token to `fresh-token-1`.
        let volcanoes = client
            .fetch_volcano_list()
            .await
            .expect("volcano list should refresh once and succeed");
        assert_eq!(volcanoes.len(), 1);
        assert_eq!(state.login_hits.load(Ordering::SeqCst), 1);

        // Release Task B's staggered 401 after refresh completed; it must reuse `fresh-token-1`.
        state.release_var_401.notify_one();
        let vars = var_task
            .await
            .expect("var task join")
            .expect("var list should reuse rotated token without a second login");
        assert_eq!(vars.len(), 1);
        assert_eq!(state.login_hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn live_mode_wms_rejects_xml_service_exception_without_caching() {
        let app = Router::new().route(
            "/api/public/geohazard/map-layer/wms",
            get(|Query(params): Query<HashMap<String, String>>| async move {
                match params.get("mode").map(String::as_str) {
                    Some("xml") => {
                        let mut resp = (
                            AxumStatusCode::OK,
                            "<ServiceExceptionReport><ServiceException>Layer not found</ServiceException></ServiceExceptionReport>",
                        )
                            .into_response();
                        resp.headers_mut().insert(
                            HTTP_CONTENT_TYPE,
                            HeaderValue::from_static("application/vnd.ogc.se_xml; charset=utf-8"),
                        );
                        resp
                    }
                    Some("bad_png") => {
                        let mut resp = (AxumStatusCode::OK, "<html>not a png</html>").into_response();
                        resp.headers_mut().insert(
                            HTTP_CONTENT_TYPE,
                            HeaderValue::from_static("image/png"),
                        );
                        resp
                    }
                    _ => {
                        let mut resp = (AxumStatusCode::OK, TRANSPARENT_1X1_PNG).into_response();
                        resp.headers_mut().insert(
                            HTTP_CONTENT_TYPE,
                            HeaderValue::from_static("image/png"),
                        );
                        resp
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind wms mock server");
        let addr = listener.local_addr().expect("wms mock addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let client = MagmaClient::new(live_config(&format!("http://{addr}")), pg, cache.clone())
            .expect("live MagmaClient");

        let xml_params = vec![("mode".to_owned(), "xml".to_owned())];
        let xml_err = client
            .fetch_wms_tile(&xml_params)
            .await
            .expect_err("GeoServer XML ServiceExceptionReport must be rejected");
        assert_eq!(xml_err.error_code(), "UPSTREAM_ERROR");
        assert_eq!(
            cache
                .get_bytes(&build_wms_cache_key(&xml_params))
                .await
                .expect("read cache after xml error"),
            None
        );

        let bad_png_params = vec![("mode".to_owned(), "bad_png".to_owned())];
        let png_err = client
            .fetch_wms_tile(&bad_png_params)
            .await
            .expect_err("non-PNG payload with image/png header must be rejected");
        assert_eq!(png_err.error_code(), "UPSTREAM_ERROR");
        assert_eq!(
            cache
                .get_bytes(&build_wms_cache_key(&bad_png_params))
                .await
                .expect("read cache after non-png error"),
            None
        );

        let ok_params = vec![("mode".to_owned(), "ok".to_owned())];
        let tile = client
            .fetch_wms_tile(&ok_params)
            .await
            .expect("valid PNG tile should succeed");
        assert_eq!(tile, TRANSPARENT_1X1_PNG);
        assert_eq!(
            cache
                .get_bytes(&build_wms_cache_key(&ok_params))
                .await
                .expect("read cached png"),
            Some(TRANSPARENT_1X1_PNG.to_vec())
        );
    }

    #[tokio::test]
    async fn live_mode_token_upstream_error_serves_stale_while_unauthorized_fails_fast() {
        let return_unauthorized = Arc::new(AtomicBool::new(false));
        let flag = return_unauthorized.clone();
        let app = Router::new().route(
            "/api/login/stakeholder",
            post(move || {
                let flag = flag.clone();
                async move {
                    if flag.load(Ordering::SeqCst) {
                        (
                            AxumStatusCode::UNAUTHORIZED,
                            Json(json!({ "message": "invalid credentials" })),
                        )
                    } else {
                        (
                            AxumStatusCode::BAD_GATEWAY,
                            Json(json!({ "message": "upstream maintenance" })),
                        )
                    }
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind login error mock server");
        let addr = listener.local_addr().expect("login error mock addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        let stale_volcanoes = vec![VolcanoItem {
            ga_code: "MER".to_owned(),
            ga_nama_gapi: "Merapi".to_owned(),
            ga_status: 3,
            ..VolcanoItem::default()
        }];
        cache
            .set_json_ex("stale:magma:v2:volcano:list", &stale_volcanoes, 3600)
            .await
            .expect("seed stale volcano list");

        let client = MagmaClient::new(
            live_config(&format!("http://{addr}")),
            pg.clone(),
            cache.clone(),
        )
        .expect("live MagmaClient");

        let served_stale = client
            .fetch_volcano_list()
            .await
            .expect("token upstream 502 should fall back to stale cache");
        assert_eq!(served_stale.len(), 1);
        assert_eq!(served_stale[0].ga_code, "MER");

        return_unauthorized.store(true, Ordering::SeqCst);
        // The failed request already used the first fixture's hourly slot.
        assert!(client.fetch_volcano_list().await.is_ok());
        let mut config = live_config(&format!("http://{addr}"));
        config.magma_app_id = Some("independent-401-fixture".into());
        let client = MagmaClient::new(config, pg, cache).unwrap();
        let unauth_err = client
            .fetch_volcano_list()
            .await
            .expect_err("token 401 must fail fast rather than mask credential rejection");
        assert_eq!(unauth_err.error_code(), "UNAUTHORIZED");
    }

    #[test]
    fn add_root_certs_from_path_tolerates_missing_invalid_and_empty_pem_files() {
        let base_dir =
            std::env::temp_dir().join(format!("sigap-ssl-cert-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base_dir).expect("create temp cert test dir");

        let missing_path = base_dir.join("missing.pem");
        let missing_client =
            add_root_certs_from_path(reqwest::Client::builder(), &missing_path).build();
        assert!(
            missing_client.is_ok(),
            "missing SSL_CERT_FILE must fall back cleanly"
        );

        let invalid_path = base_dir.join("invalid.pem");
        std::fs::write(&invalid_path, b"not-a-valid-pem-certificate")
            .expect("write invalid pem fixture");
        let invalid_client =
            add_root_certs_from_path(reqwest::Client::builder(), &invalid_path).build();
        assert!(
            invalid_client.is_ok(),
            "invalid PEM bundle must fall back cleanly"
        );

        let empty_path = base_dir.join("empty.pem");
        std::fs::write(&empty_path, b"").expect("write empty pem fixture");
        let empty_client =
            add_root_certs_from_path(reqwest::Client::builder(), &empty_path).build();
        assert!(
            empty_client.is_ok(),
            "empty PEM file must fall back cleanly"
        );

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
