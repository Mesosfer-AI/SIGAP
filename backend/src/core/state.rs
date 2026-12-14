use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Timestamp;
use tokio::sync::{Mutex, RwLock};

use crate::config::AppConfig;
use crate::core::error::{AppError, AppResult};
use crate::hazard::snapshot::{
    SnapshotInputs, build_snapshot_for_region, find_region_in_dir, supported_regions_in_dir,
};
use crate::magma::client::{MagmaClient, with_fresh_magma};
use crate::models::magma::{CapAlertDetail, CapFeedEntry, VolcanoItem};
use crate::models::region::RegionDefinition;
use crate::models::snapshot::UnifiedHazardSnapshot;
use crate::storage::postgres::PgStore;
use crate::storage::redis_cache::RedisCache;

const SNAPSHOT_CACHE_TTL_SECS: u64 = 600;
const MAX_CAP_DETAIL_FETCHES: usize = 2;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub magma: Arc<MagmaClient>,
    pub pg: Arc<PgStore>,
    pub cache: Arc<RedisCache>,
    pub snapshots: Arc<RwLock<HashMap<String, UnifiedHazardSnapshot>>>,
    pub last_sync_at: Arc<RwLock<Option<Timestamp>>>,
    pub last_cap_updated: Arc<RwLock<Option<String>>>,
    sync_lock: Arc<Mutex<()>>,
    catalog_saved_at: Arc<Mutex<Option<Timestamp>>>,
    snapshot_sources_current: Arc<AtomicBool>,
}

impl fmt::Debug for AppState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppState")
            .field("has_credentials", &self.config.has_magma_credentials())
            .field("pg", &self.pg)
            .field("cache", &self.cache)
            .finish()
    }
}

impl AppState {
    pub async fn init(config: AppConfig) -> AppResult<Self> {
        let pg = Arc::new(PgStore::connect(config.database_url.as_deref()).await?);
        let cache = Arc::new(RedisCache::connect(config.redis_url.as_deref()).await?);
        Self::from_stores(config, pg, cache)
    }

    pub fn for_tests(config: AppConfig) -> AppResult<Self> {
        let pg = Arc::new(PgStore::new_in_memory());
        let cache = Arc::new(RedisCache::new_in_memory());
        Self::from_stores(config, pg, cache)
    }

    fn from_stores(config: AppConfig, pg: Arc<PgStore>, cache: Arc<RedisCache>) -> AppResult<Self> {
        let magma = Arc::new(MagmaClient::new(config.clone(), pg.clone(), cache.clone())?);
        Ok(Self {
            config,
            magma,
            pg,
            cache,
            snapshots: Arc::new(RwLock::new(HashMap::new())),
            last_sync_at: Arc::new(RwLock::new(None)),
            last_cap_updated: Arc::new(RwLock::new(None)),
            sync_lock: Arc::new(Mutex::new(())),
            catalog_saved_at: Arc::new(Mutex::new(None)),
            snapshot_sources_current: Arc::new(AtomicBool::new(false)),
        })
    }

    pub async fn sync_all_regions(&self) -> AppResult<usize> {
        let _guard = self.sync_lock.lock().await;
        self.sync_all_regions_locked().await
    }

    async fn sync_all_regions_locked(&self) -> AppResult<usize> {
        let result = with_fresh_magma(self.sync_from_magma()).await;
        self.snapshot_sources_current
            .store(result.is_ok(), Ordering::Relaxed);
        result
    }

    pub(crate) fn snapshot_is_current(&self, snapshot: &UnifiedHazardSnapshot) -> bool {
        self.snapshot_sources_current.load(Ordering::Relaxed)
            && Timestamp::now()
                .duration_since(snapshot.generated_at)
                .as_secs()
                < SNAPSHOT_CACHE_TTL_SECS as i64
    }

    pub(crate) async fn current_catalog(&self) -> AppResult<(Option<Timestamp>, Vec<VolcanoItem>)> {
        let (at, items) = with_fresh_magma(self.magma.fetch_volcano_catalog()).await?;
        if !items
            .iter()
            .any(|v| !v.ga_code.trim().is_empty() && !v.ga_nama_gapi.trim().is_empty())
        {
            return Err(AppError::Upstream("MAGMA catalog empty".into()));
        }
        if let Some(at) = at {
            let mut saved = self.catalog_saved_at.lock().await;
            if saved.is_none_or(|prev| prev < at) {
                match self.pg.save_catalog(at, &items).await {
                    Ok(()) => *saved = Some(at),
                    Err(error) => tracing::warn!(%error, "failed to persist MAGMA catalog"),
                }
            }
        }
        Ok((at, items))
    }

    async fn sync_from_magma(&self) -> AppResult<usize> {
        let (
            volcanoes_res,
            vars_res,
            vens_res,
            vonas_res,
            ground_movements_res,
            visual_cameras_res,
            press_releases_res,
            cap_feed_res,
        ) = tokio::join!(
            self.current_catalog(),
            self.magma.fetch_var_list(),
            self.magma.fetch_ven_list(),
            self.magma.fetch_vona_list(),
            self.magma.fetch_ground_movements(),
            self.magma.fetch_visual_cameras(None),
            self.magma.fetch_press_releases(),
            self.magma.fetch_cap_feed(),
        );

        let (_, volcanoes) = volcanoes_res?;
        let vars = vars_res?;

        let vens = vens_res?;
        let vonas = vonas_res?;
        let ground_movements = ground_movements_res?;
        let visual_cameras = unwrap_or_empty("visual_cameras", visual_cameras_res);
        let press_releases = unwrap_or_empty("press_releases", press_releases_res);
        let cap_feed = cap_feed_res?;

        let regions = supported_regions_in_dir(&self.config.pack_dir);
        let latest_cap = newest_cap_updated(&cap_feed);
        let cap_alerts = self.fetch_region_cap_alerts(&cap_feed, &regions).await;

        let inputs = SnapshotInputs {
            volcanoes,
            vars,
            vens,
            vonas,
            cap_alerts,
            ground_movements,
            visual_cameras,
            press_releases,
        };

        let mut built = Vec::with_capacity(regions.len());
        for region in regions {
            let snapshot = build_snapshot_for_region(region, &inputs)?;
            built.push((snapshot.region_id.clone(), snapshot));
        }

        {
            let mut guard = self.snapshots.write().await;
            for (region_id, snapshot) in &built {
                guard.insert(region_id.clone(), snapshot.clone());
            }
        }

        for (region_id, snapshot) in &built {
            let cache_key = snapshot_cache_key(region_id);
            if let Err(err) = self
                .cache
                .set_json_ex(&cache_key, snapshot, SNAPSHOT_CACHE_TTL_SECS)
                .await
            {
                tracing::warn!(
                    region_id = %region_id,
                    cache_key = %cache_key,
                    error = %err,
                    "failed to cache hazard snapshot in Redis"
                );
            }

            if let Err(err) = self.pg.save_snapshot(snapshot).await {
                tracing::warn!(
                    region_id = %region_id,
                    error = %err,
                    "failed to persist hazard snapshot in Postgres"
                );
            }
        }

        if let Some(latest_cap) = latest_cap {
            self.advance_last_cap_updated(latest_cap).await;
        }
        *self.last_sync_at.write().await = Some(Timestamp::now());
        Ok(built.len())
    }

    pub async fn get_or_build_snapshot(&self, region_id: &str) -> AppResult<UnifiedHazardSnapshot> {
        let normalized = region_id.trim().to_ascii_lowercase();
        if find_region_in_dir(&normalized, &self.config.pack_dir).is_none() {
            return Err(AppError::NotFound(format!(
                "unsupported region_id: {}",
                region_id.trim()
            )));
        }

        if let Some(snapshot) = self.read_memory_snapshot(&normalized).await {
            return Ok(snapshot);
        }

        let cache_key = snapshot_cache_key(&normalized);
        match self
            .cache
            .get_json::<UnifiedHazardSnapshot>(&cache_key)
            .await
        {
            Ok(Some(snapshot)) if snapshot.uses_reported_inputs => {
                self.snapshots
                    .write()
                    .await
                    .insert(normalized, snapshot.clone());
                return Ok(snapshot);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(
                    region_id = %normalized,
                    cache_key = %cache_key,
                    error = %err,
                    "failed to read hazard snapshot from Redis; falling back to Postgres"
                );
            }
        }

        match self.pg.load_snapshot(&normalized).await {
            Ok(Some(snapshot)) if snapshot.uses_reported_inputs => {
                self.snapshots
                    .write()
                    .await
                    .insert(normalized.clone(), snapshot.clone());
                if let Err(err) = self
                    .cache
                    .set_json_ex(&cache_key, &snapshot, SNAPSHOT_CACHE_TTL_SECS)
                    .await
                {
                    tracing::warn!(
                        region_id = %normalized,
                        cache_key = %cache_key,
                        error = %err,
                        "failed to repopulate Redis snapshot cache"
                    );
                }
                return Ok(snapshot);
            }
            Ok(_) => {}
            Err(err) => {
                tracing::warn!(
                    region_id = %normalized,
                    error = %err,
                    "failed to load hazard snapshot from Postgres; triggering sync"
                );
            }
        }

        // CF-01: serialize cold-cache misses so concurrent requests run one upstream sync.
        let _sync_guard = self.sync_lock.lock().await;
        if let Some(snapshot) = self.read_memory_snapshot(&normalized).await {
            return Ok(snapshot);
        }

        self.sync_all_regions_locked().await?;

        self.read_memory_snapshot(&normalized).await.ok_or_else(|| {
            AppError::Internal(format!(
                "snapshot missing for region '{normalized}' after sync"
            ))
        })
    }

    pub(crate) async fn advance_last_cap_updated(&self, candidate: String) {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut guard = self.last_cap_updated.write().await;
        if is_newer_cap_timestamp(trimmed, guard.as_deref()) {
            *guard = Some(trimmed.to_owned());
        }
    }

    async fn read_memory_snapshot(&self, region_id: &str) -> Option<UnifiedHazardSnapshot> {
        let guard = self.snapshots.read().await;
        guard
            .get(region_id)
            .filter(|snapshot| snapshot.uses_reported_inputs)
            .cloned()
    }

    async fn fetch_region_cap_alerts(
        &self,
        cap_feed: &[CapFeedEntry],
        regions: &[RegionDefinition],
    ) -> Vec<CapAlertDetail> {
        let targets = select_region_cap_targets(cap_feed, regions);
        let mut alerts = Vec::with_capacity(targets.len());

        for target in targets {
            let (kind, id, result) = match &target {
                CapTarget::Vona(notice) => (
                    "vona",
                    notice.as_str(),
                    self.magma.fetch_cap_vona(notice).await,
                ),
                CapTarget::Ven(uuid) => {
                    ("ven", uuid.as_str(), self.magma.fetch_cap_ven(uuid).await)
                }
            };

            match result {
                Ok(Some(detail)) => {
                    let duplicate = !detail.identifier.is_empty()
                        && alerts.iter().any(|existing: &CapAlertDetail| {
                            existing.identifier == detail.identifier
                        });
                    if !duplicate {
                        alerts.push(detail);
                    }
                }
                Ok(None) => {
                    tracing::debug!(kind, id, "CAP alert detail not found upstream");
                }
                Err(err) => {
                    tracing::warn!(
                        kind,
                        id,
                        error = %err,
                        "failed to fetch CAP alert detail; continuing without it"
                    );
                }
            }
        }

        alerts
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CapTarget {
    Vona(String),
    Ven(String),
}

pub(crate) fn is_newer_cap_timestamp(candidate: &str, current: Option<&str>) -> bool {
    let candidate_trimmed = candidate.trim();
    if candidate_trimmed.is_empty() {
        return false;
    }

    let Some(current_trimmed) = current.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };

    match (
        parse_rfc3339_utc(candidate_trimmed),
        parse_rfc3339_utc(current_trimmed),
    ) {
        (Some(cand_ts), Some(curr_ts)) => cand_ts > curr_ts,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (None, None) => candidate_trimmed > current_trimmed,
    }
}

pub(crate) fn newest_cap_updated(entries: &[CapFeedEntry]) -> Option<String> {
    let mut best: Option<&str> = None;

    for entry in entries {
        let raw = entry.updated.trim();
        if is_newer_cap_timestamp(raw, best) {
            best = Some(raw);
        }
    }

    best.map(str::to_owned)
}

fn snapshot_cache_key(region_id: &str) -> String {
    format!("magma:snapshot:{region_id}")
}

fn unwrap_or_empty<T>(feed: &str, result: AppResult<Vec<T>>) -> Vec<T> {
    match result {
        Ok(items) => items,
        Err(err) => {
            tracing::warn!(
                feed,
                error = %err,
                "MAGMA secondary feed failed; continuing with empty list"
            );
            Vec::new()
        }
    }
}

fn parse_rfc3339_utc(raw: &str) -> Option<Timestamp> {
    raw.parse::<Timestamp>().ok()
}

fn select_region_cap_targets(
    entries: &[CapFeedEntry],
    regions: &[RegionDefinition],
) -> Vec<CapTarget> {
    let mut matched: Vec<(usize, Option<Timestamp>, &str, CapTarget)> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| is_region_cap_entry(entry, regions))
        .filter_map(|(idx, entry)| {
            let target = extract_cap_target(entry)?;
            let raw_updated = entry.updated.trim();
            let parsed_updated = parse_rfc3339_utc(raw_updated);
            Some((idx, parsed_updated, raw_updated, target))
        })
        .collect();

    matched.sort_by(|a, b| match (b.1, a.1) {
        (Some(tb), Some(ta)) => tb.cmp(&ta).then_with(|| a.0.cmp(&b.0)),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => b.2.cmp(a.2).then_with(|| a.0.cmp(&b.0)),
    });

    let mut targets = Vec::with_capacity(MAX_CAP_DETAIL_FETCHES);
    for (_, _, _, target) in matched {
        if !targets.contains(&target) {
            targets.push(target);
            if targets.len() >= MAX_CAP_DETAIL_FETCHES {
                break;
            }
        }
    }
    targets
}

fn is_region_cap_entry(entry: &CapFeedEntry, regions: &[RegionDefinition]) -> bool {
    let title_lower = entry.title.to_ascii_lowercase();
    regions.iter().any(|region| {
        let name = region
            .name
            .strip_prefix("Kawasan G. ")
            .unwrap_or(&region.name);
        let name = name.split(" (").next().unwrap_or(name).to_ascii_lowercase();
        let code = region.volcano_code.as_str();
        title_lower.contains(&name)
            || contains_ascii_word(&entry.title, code)
            || entry.id.contains(code)
            || entry
                .link
                .as_deref()
                .is_some_and(|link| link.contains(code))
    })
}

fn contains_ascii_word(haystack: &str, needle: &str) -> bool {
    haystack
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| token.eq_ignore_ascii_case(needle))
}

fn extract_cap_target(entry: &CapFeedEntry) -> Option<CapTarget> {
    if let Some(link) = entry.link.as_deref()
        && let Some(target) = parse_cap_target_from_link(link)
    {
        return Some(target);
    }
    parse_cap_target_from_id(&entry.id)
}

fn parse_cap_target_from_link(link: &str) -> Option<CapTarget> {
    let without_query = link.split(['?', '#']).next()?.trim().trim_end_matches('/');
    let lower = without_query.to_ascii_lowercase();

    for (marker, is_vona) in [("/cap/vona/", true), ("/cap/ven/", false)] {
        if let Some(idx) = lower.rfind(marker) {
            let tail = without_query.get(idx + marker.len()..)?;
            let segment = tail.split('/').next().map(str::trim).unwrap_or_default();
            if !segment.is_empty() && !segment.eq_ignore_ascii_case("latest") {
                return Some(if is_vona {
                    CapTarget::Vona(segment.to_owned())
                } else {
                    CapTarget::Ven(segment.to_owned())
                });
            }
        }
    }
    None
}

fn parse_cap_target_from_id(id: &str) -> Option<CapTarget> {
    let trimmed = id.trim();
    if let Some(notice) = strip_ascii_prefix(trimmed, "urn:magma:vona:") {
        let notice = notice.trim();
        if !notice.is_empty() {
            return Some(CapTarget::Vona(notice.to_owned()));
        }
    }
    if let Some(uuid) = strip_ascii_prefix(trimmed, "urn:magma:ven:") {
        let uuid = uuid.trim();
        if !uuid.is_empty() {
            return Some(CapTarget::Ven(uuid.to_owned()));
        }
    }
    None
}

fn strip_ascii_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hazard::snapshot::supported_regions;

    #[tokio::test]
    async fn for_tests_initializes_empty_in_memory_state() {
        let state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");

        assert!(!state.pg.is_postgres_connected());
        assert!(!state.cache.is_redis_connected());
        assert!(state.snapshots.read().await.is_empty());
        assert!(state.last_sync_at.read().await.is_none());
        assert!(state.last_cap_updated.read().await.is_none());
    }

    #[tokio::test]
    async fn sync_all_regions_populates_memory_cache_and_postgres() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let state = AppState::for_tests(cfg).expect("AppState::for_tests should succeed");

        let synced_count = state
            .sync_all_regions()
            .await
            .expect("sync_all_regions should succeed with mock MAGMA");

        assert_eq!(synced_count, supported_regions().len());
        assert!(state.last_sync_at.read().await.is_some());
        assert!(state.last_cap_updated.read().await.is_some());

        for region in supported_regions() {
            let in_mem = state
                .snapshots
                .read()
                .await
                .get(&region.region_id)
                .cloned()
                .expect("snapshot should be stored in memory");
            assert_eq!(in_mem.region_id, region.region_id);
            assert_eq!(in_mem.volcano_summary.ga_code, region.volcano_code);

            let cached = state
                .cache
                .get_json::<UnifiedHazardSnapshot>(&snapshot_cache_key(&region.region_id))
                .await
                .expect("cache lookup should succeed")
                .expect("snapshot should be cached in Redis");
            assert_eq!(cached.snapshot_id, in_mem.snapshot_id);

            let persisted = state
                .pg
                .load_snapshot(&region.region_id)
                .await
                .expect("postgres lookup should succeed")
                .expect("snapshot should be persisted in Postgres");
            assert_eq!(persisted.snapshot_id, in_mem.snapshot_id);
        }
    }

    #[tokio::test]
    async fn get_or_build_snapshot_returns_merapi_semeru_and_uses_fallbacks() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let state = AppState::for_tests(cfg).expect("AppState::for_tests should succeed");

        let merapi = state
            .get_or_build_snapshot("merapi")
            .await
            .expect("merapi snapshot should build on demand");
        assert_eq!(merapi.region_id, "merapi");
        assert_eq!(merapi.volcano_summary.ga_code, "MER");
        assert!(
            merapi.hazard_polygons["features"]
                .as_array()
                .is_some_and(|features| !features.is_empty())
        );

        let semeru = state
            .get_or_build_snapshot("  SEMERU ")
            .await
            .expect("semeru snapshot should normalize and resolve");
        assert_eq!(semeru.region_id, "semeru");
        assert_eq!(semeru.volcano_summary.ga_code, "SMR");
        assert!(
            semeru.hazard_polygons["features"]
                .as_array()
                .is_some_and(|features| !features.is_empty())
        );

        // Clearing in-memory snapshots should hydrate from Redis cache.
        state.snapshots.write().await.clear();
        let from_redis = state
            .get_or_build_snapshot("merapi")
            .await
            .expect("merapi snapshot should hydrate from cache");
        assert_eq!(from_redis.snapshot_id, merapi.snapshot_id);
        assert!(state.snapshots.read().await.contains_key("merapi"));

        // Hydrating directly from Postgres when memory and Redis are empty.
        let pg_only_state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");
        pg_only_state
            .pg
            .save_snapshot(&semeru)
            .await
            .expect("save snapshot to pg");
        let from_pg = pg_only_state
            .get_or_build_snapshot("semeru")
            .await
            .expect("semeru snapshot should hydrate from pg");
        assert_eq!(from_pg.snapshot_id, semeru.snapshot_id);
        assert!(pg_only_state.last_sync_at.read().await.is_none());
    }

    #[tokio::test]
    async fn get_or_build_snapshot_rejects_unknown_region_with_not_found() {
        let state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");

        let err = state
            .get_or_build_snapshot("unknown")
            .await
            .expect_err("unknown region must return NotFound");
        assert!(matches!(err, AppError::NotFound(_)));
        assert_eq!(err.error_code(), "NOT_FOUND");

        let blank_err = state
            .get_or_build_snapshot("   ")
            .await
            .expect_err("blank region must return NotFound");
        assert!(matches!(blank_err, AppError::NotFound(_)));
    }

    #[tokio::test]
    async fn cap_watermark_is_monotonic_across_offsets_and_never_regresses() {
        let wib = "2026-07-15T12:25:00+07:00";
        let wita = "2026-07-15T13:25:00+08:00";
        let utc = "2026-07-15T05:25:00Z";
        let older_wit = "2026-07-15T13:32:00+09:00";
        let newer_wib = "2026-07-15T12:26:00+07:00";

        assert!(is_newer_cap_timestamp(wib, None));
        assert!(!is_newer_cap_timestamp(wita, Some(wib)));
        assert!(!is_newer_cap_timestamp(utc, Some(wib)));
        assert!(!is_newer_cap_timestamp(wib, Some(utc)));
        assert!(!is_newer_cap_timestamp(older_wit, Some(wita)));
        assert!(is_newer_cap_timestamp(newer_wib, Some(wita)));

        let state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");

        state.advance_last_cap_updated(wib.to_owned()).await;
        assert_eq!(state.last_cap_updated.read().await.as_deref(), Some(wib));

        // Equivalent UTC instants in other offsets and older timestamps must not overwrite watermark.
        state.advance_last_cap_updated(wita.to_owned()).await;
        state.advance_last_cap_updated(utc.to_owned()).await;
        state.advance_last_cap_updated(older_wit.to_owned()).await;
        assert_eq!(state.last_cap_updated.read().await.as_deref(), Some(wib));

        state.advance_last_cap_updated(newer_wib.to_owned()).await;
        assert_eq!(
            state.last_cap_updated.read().await.as_deref(),
            Some(newer_wib)
        );
    }

    #[tokio::test]
    async fn concurrent_cold_get_or_build_snapshot_serializes_via_single_flight_lock() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let state = AppState::for_tests(cfg).expect("AppState::for_tests should succeed");

        let mut tasks = Vec::new();
        for idx in 0..8 {
            let state = state.clone();
            let region = if idx % 2 == 0 { "merapi" } else { "semeru" };
            tasks.push(tokio::spawn(async move {
                state.get_or_build_snapshot(region).await
            }));
        }

        let mut merapi_snaps = Vec::new();
        let mut semeru_snaps = Vec::new();
        for task in tasks {
            let snap = task
                .await
                .expect("concurrent task should not panic")
                .expect("snapshot build should succeed");
            match snap.region_id.as_str() {
                "merapi" => merapi_snaps.push(snap),
                "semeru" => semeru_snaps.push(snap),
                other => panic!("unexpected region_id: {other}"),
            }
        }

        assert_eq!(merapi_snaps.len(), 4);
        assert_eq!(semeru_snaps.len(), 4);
        assert!(
            merapi_snaps
                .iter()
                .all(|s| s.generated_at == merapi_snaps[0].generated_at)
        );
        assert!(
            semeru_snaps
                .iter()
                .all(|s| s.generated_at == semeru_snaps[0].generated_at)
        );

        // Deterministically verify a waiting cold caller re-checks memory after acquiring sync_lock.
        let waited_state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");
        let guard = waited_state.sync_lock.lock().await;
        let waiter = tokio::spawn({
            let waited_state = waited_state.clone();
            async move { waited_state.get_or_build_snapshot("merapi").await }
        });

        for _ in 0..4 {
            tokio::task::yield_now().await;
        }
        waited_state
            .snapshots
            .write()
            .await
            .insert("merapi".to_owned(), merapi_snaps[0].clone());
        drop(guard);

        let hydrated = waiter
            .await
            .expect("waiter should not panic")
            .expect("waiter should read populated snapshot");
        assert_eq!(hydrated.snapshot_id, merapi_snaps[0].snapshot_id);
        assert!(waited_state.last_sync_at.read().await.is_none());
    }

    #[test]
    fn newest_cap_updated_and_pilot_selection_handle_mixed_timezones() {
        let entries = vec![
            CapFeedEntry {
                id: "urn:magma:ven:674a33b1-f192-46cf-b477-3c91eeed1d74".to_owned(),
                title: "Ibu — Volcanic Eruption — Level II (Waspada)".to_owned(),
                updated: "2026-07-15T13:32:00+09:00".to_owned(),
                link: Some(
                    "https://vsi.esdm.go.id/data/api/public/cap/ven/674a33b1-f192-46cf-b477-3c91eeed1d74"
                        .to_owned(),
                ),
                summary: None,
            },
            CapFeedEntry {
                id: "urn:magma:ven:81aaea0a-6787-4131-b9e0-d2de8e9ef080".to_owned(),
                title: "Lewotobi Laki-laki — Volcanic Eruption".to_owned(),
                updated: "2026-07-15T13:25:00+08:00".to_owned(),
                link: Some(
                    "https://vsi.esdm.go.id/data/api/public/cap/ven/81aaea0a-6787-4131-b9e0-d2de8e9ef080"
                        .to_owned(),
                ),
                summary: None,
            },
            CapFeedEntry {
                id: "urn:magma:vona:2026SMR1417".to_owned(),
                title: "Semeru — Volcanic Ash — ORANGE".to_owned(),
                updated: "2026-07-15T08:40:03+07:00".to_owned(),
                link: Some(
                    "https://vsi.esdm.go.id/data/api/public/cap/vona/2026SMR1417?fmt=cap"
                        .to_owned(),
                ),
                summary: None,
            },
            CapFeedEntry {
                id: "urn:magma:ven:136c3ec0-42a1-4fa9-a9f9-95e8b8f16479".to_owned(),
                title: "Semeru — Volcanic Eruption — Level III (Siaga)".to_owned(),
                updated: "2026-07-15T11:20:00+07:00".to_owned(),
                link: Some(
                    "https://vsi.esdm.go.id/data/api/public/cap/ven/136c3ec0-42a1-4fa9-a9f9-95e8b8f16479"
                        .to_owned(),
                ),
                summary: None,
            },
            CapFeedEntry {
                id: "urn:magma:vona:2026MER0001".to_owned(),
                title: "Merapi — Volcanic Ash — ORANGE".to_owned(),
                updated: "2026-07-14T20:00:00+07:00".to_owned(),
                link: None,
                summary: None,
            },
        ];

        assert_eq!(
            newest_cap_updated(&entries).as_deref(),
            Some("2026-07-15T13:25:00+08:00")
        );

        let targets = select_region_cap_targets(&entries, &supported_regions());
        assert_eq!(
            targets,
            vec![
                CapTarget::Ven("136c3ec0-42a1-4fa9-a9f9-95e8b8f16479".to_owned()),
                CapTarget::Vona("2026SMR1417".to_owned()),
            ]
        );
    }
}
