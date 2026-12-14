use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::Duration as StdDuration;

use jiff::{SignedDuration as Duration, Timestamp};
use sqlx::postgres::{PgPoolOptions, PgRow};
use sqlx::{PgPool, Row};
use tokio::sync::RwLock;
use uuid::Uuid;

use crate::core::error::{AppError, AppResult};
use crate::models::magma::{StoredToken, VolcanoItem};
use crate::models::report::{
    CreateReportRequest, ReportCategory, VOLUNTEER_SOURCE_BADGE, VolunteerReport,
    source_badge_for_status,
};
use crate::models::site::{EvacuationSite, SiteProposal};
use crate::models::snapshot::UnifiedHazardSnapshot;

const INIT_MIGRATION_SQL: &str = include_str!("../../migrations/001_init.sql");
const UNVERIFIED_VOLUNTEER_STATUS: &str = "unverified_volunteer";
const VERIFIED_VOLUNTEER_STATUS: &str = "verified";
const PG_MAX_CONNECTIONS: u32 = 10;
const PG_ACQUIRE_TIMEOUT_SECS: u64 = 5;

#[derive(Clone)]
pub struct PgStore {
    backend: StoreBackend,
}

#[derive(Clone)]
enum StoreBackend {
    Postgres(PgPool),
    Memory(Arc<RwLock<MemoryDb>>),
}

#[derive(Default)]
struct MemoryDb {
    catalog: Option<(Timestamp, Vec<VolcanoItem>)>,
    login_windows: HashMap<String, Timestamp>,
    tokens: HashMap<String, StoredToken>,
    snapshots: HashMap<String, UnifiedHazardSnapshot>,
    reports_by_local_id: HashMap<String, VolunteerReport>,
    sites: Vec<EvacuationSite>,
}

impl fmt::Debug for PgStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mode = match &self.backend {
            StoreBackend::Postgres(_) => "postgres",
            StoreBackend::Memory(_) => "memory",
        };
        f.debug_struct("PgStore").field("mode", &mode).finish()
    }
}

// SQLx 0.8 has no native Jiff codec. Bind UTC strings with explicit
// timestamptz casts and read ISO timestamps via PostgreSQL JSON. Keep
// comparisons, indexes, and sorting on the original timestamptz columns.
impl PgStore {
    pub async fn save_catalog(&self, at: Timestamp, items: &[VolcanoItem]) -> AppResult<()> {
        if items.is_empty()
            || items
                .iter()
                .any(|v| v.ga_code.trim().is_empty() || v.ga_nama_gapi.trim().is_empty())
        {
            return Err(AppError::Upstream("Invalid MAGMA catalog".into()));
        }
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                sqlx::query("INSERT INTO magma_catalog (singleton, fetched_at, volcanoes)
                    VALUES (true, $1::text::timestamptz, $2)
                    ON CONFLICT (singleton) DO UPDATE SET fetched_at = EXCLUDED.fetched_at,
                    volcanoes = EXCLUDED.volcanoes WHERE magma_catalog.fetched_at < EXCLUDED.fetched_at")
                    .bind(at.to_string()).bind(sqlx::types::Json(items)).execute(pool).await
                    .map_err(|e| storage_err("save MAGMA catalog", e))?;
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                if db.catalog.as_ref().is_none_or(|(old, _)| *old < at) {
                    db.catalog = Some((at, items.to_vec()));
                }
            }
        }
        Ok(())
    }

    pub async fn load_catalog(&self) -> AppResult<Option<(Timestamp, Vec<VolcanoItem>)>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let row = sqlx::query_as::<
                    _,
                    (
                        sqlx::types::Json<Timestamp>,
                        sqlx::types::Json<Vec<VolcanoItem>>,
                    ),
                >(
                    "SELECT to_jsonb(fetched_at), volcanoes FROM magma_catalog WHERE singleton",
                )
                .fetch_optional(pool)
                .await
                .map_err(|e| storage_err("load MAGMA catalog", e))?;
                Ok(row.map(|(at, items)| (at.0, items.0)))
            }
            StoreBackend::Memory(mem) => Ok(mem.read().await.catalog.clone()),
        }
    }

    pub async fn login_wait_secs(&self, app_id: &str) -> AppResult<u64> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let seconds = sqlx::query_scalar::<_, i64>(
                    "SELECT ceil(extract(epoch FROM (next_login - now())))::bigint
                     FROM magma_login_window WHERE app_id = $1 AND next_login > now()",
                )
                .bind(app_id)
                .fetch_optional(pool)
                .await
                .map_err(|e| storage_err("read MAGMA login window", e))?;
                Ok(seconds.unwrap_or_default().max(0) as u64)
            }
            StoreBackend::Memory(mem) => {
                let db = mem.read().await;
                let now = Timestamp::now();
                Ok(db
                    .login_windows
                    .get(app_id)
                    .filter(|t| **t > now)
                    .map_or(0, |t| {
                        (t.duration_since(now).as_nanos() as u64).div_ceil(1_000_000_000)
                    }))
            }
        }
    }

    // Reserve before sending, including requests that time out. Do not tie
    // this window to the token, which can be invalidated independently.
    pub async fn reserve_login(&self, app_id: &str) -> AppResult<bool> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let result = sqlx::query(
                    "INSERT INTO magma_login_window (app_id, next_login)
                     VALUES ($1, now() + interval '1 hour')
                     ON CONFLICT (app_id) DO UPDATE SET next_login = EXCLUDED.next_login
                     WHERE magma_login_window.next_login <= now()",
                )
                .bind(app_id)
                .execute(pool)
                .await
                .map_err(|e| storage_err("reserve MAGMA login", e))?;
                Ok(result.rows_affected() == 1)
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                let now = Timestamp::now();
                if db
                    .login_windows
                    .get(app_id)
                    .is_some_and(|until| *until > now)
                {
                    return Ok(false);
                }
                db.login_windows
                    .insert(app_id.to_owned(), now + Duration::from_hours(1));
                Ok(true)
            }
        }
    }

    pub async fn propose_site(&self, proposal: SiteProposal) -> AppResult<()> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                sqlx::query("INSERT INTO evacuation_sites (id, region_id, proposal) VALUES ($1, $2, $3) ON CONFLICT (id) DO NOTHING")
                    .bind(proposal.id)
                    .bind(&proposal.region_id)
                    .bind(sqlx::types::Json(&proposal))
                    .execute(pool)
                    .await
                    .map_err(|err| storage_err("insert evacuation site", err))?;
            }
            StoreBackend::Memory(db) => {
                let mut db = db.write().await;
                if !db.sites.iter().any(|site| site.proposal.id == proposal.id) {
                    db.sites.push(EvacuationSite {
                        proposal,
                        status: "pending".to_owned(),
                        valid_until: None,
                    });
                }
            }
        }
        Ok(())
    }

    pub async fn list_sites(&self, region: &str, review: bool) -> AppResult<Vec<EvacuationSite>> {
        let now = Timestamp::now();
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let rows = sqlx::query_as::<
                    _,
                    (
                        sqlx::types::Json<SiteProposal>,
                        String,
                        Option<sqlx::types::Json<Timestamp>>,
                    ),
                >(
                    "SELECT proposal, status, to_jsonb(valid_until) FROM evacuation_sites
                     WHERE region_id = $1 AND CASE WHEN $2 THEN status <> 'revoked'
                         ELSE status = 'verified' AND valid_until > $3::text::timestamptz END
                     ORDER BY created_at DESC, id LIMIT 100",
                )
                .bind(region)
                .bind(review)
                .bind(now.to_string())
                .fetch_all(pool)
                .await
                .map_err(|err| storage_err("list evacuation sites", err))?;
                Ok(rows
                    .into_iter()
                    .map(|(proposal, status, valid_until)| EvacuationSite {
                        proposal: proposal.0,
                        status,
                        valid_until: valid_until.map(|t| t.0),
                    })
                    .collect())
            }
            StoreBackend::Memory(db) => Ok(db
                .read()
                .await
                .sites
                .iter()
                .rev()
                .filter(|site| {
                    site.proposal.region_id == region
                        && if review {
                            site.status != "revoked"
                        } else {
                            site.status == "verified"
                                && site.valid_until.is_some_and(|until| until > now)
                        }
                })
                .take(100)
                .cloned()
                .collect()),
        }
    }

    pub async fn review_site(&self, id: Uuid, verify: bool) -> AppResult<bool> {
        let status = if verify { "verified" } else { "revoked" };
        let valid_until = verify.then(|| Timestamp::now() + Duration::from_hours(24));
        match &self.backend {
            StoreBackend::Postgres(pool) => sqlx::query(
                "UPDATE evacuation_sites SET status = $2, valid_until = $3::text::timestamptz WHERE id = $1 AND status <> 'revoked'",
            ).bind(id).bind(status).bind(valid_until.map(|t| t.to_string()))
                .execute(pool).await
                .map(|result| result.rows_affected() > 0)
                .map_err(|err| storage_err("review evacuation site", err)),
            StoreBackend::Memory(db) => {
                let mut db = db.write().await;
                let Some(site) = db.sites.iter_mut().find(|site| site.proposal.id == id && site.status != "revoked") else {
                    return Ok(false);
                };
                site.status = status.to_owned();
                site.valid_until = valid_until;
                Ok(true)
            }
        }
    }

    pub async fn connect(database_url: Option<&str>) -> AppResult<Self> {
        let Some(url) = database_url.map(str::trim).filter(|s| !s.is_empty()) else {
            tracing::info!("DATABASE_URL not configured; using in-memory store fallback");
            return Ok(Self::new_in_memory());
        };

        let pool = PgPoolOptions::new()
            .max_connections(PG_MAX_CONNECTIONS)
            .acquire_timeout(StdDuration::from_secs(PG_ACQUIRE_TIMEOUT_SECS))
            .connect(url)
            .await
            .map_err(|err| storage_err("connect to postgres", err))?;

        run_migrations(&pool).await?;
        tracing::info!("connected to postgres and applied schema migrations");

        Ok(Self {
            backend: StoreBackend::Postgres(pool),
        })
    }

    pub fn new_in_memory() -> Self {
        Self {
            backend: StoreBackend::Memory(Arc::new(RwLock::new(MemoryDb::default()))),
        }
    }

    pub fn is_postgres_connected(&self) -> bool {
        matches!(self.backend, StoreBackend::Postgres(_))
    }

    pub async fn upsert_token(&self, token: &StoredToken) -> AppResult<()> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO magma_tokens (app_id, token, token_type, expired_at, backoff_until, updated_at) \
                     VALUES ($1, $2, $3, $4::text::timestamptz, $5::text::timestamptz, NOW()) \
                     ON CONFLICT (app_id) DO UPDATE SET \
                         token = EXCLUDED.token, \
                         token_type = EXCLUDED.token_type, \
                         expired_at = EXCLUDED.expired_at, \
                         backoff_until = EXCLUDED.backoff_until, \
                         updated_at = NOW()",
                )
                .bind(&token.app_id)
                .bind(&token.token)
                .bind(&token.token_type)
                .bind(token.expired_at.to_string())
                .bind(token.backoff_until.map(|t| t.to_string()))
                .execute(pool)
                .await
                .map_err(|err| storage_err("upsert magma token", err))?;
                Ok(())
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                db.tokens.insert(token.app_id.clone(), token.clone());
                Ok(())
            }
        }
    }

    pub async fn load_token(&self, app_id: &str) -> AppResult<Option<StoredToken>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT app_id, token, token_type, to_jsonb(expired_at) AS expired_at, to_jsonb(backoff_until) AS backoff_until \
                     FROM magma_tokens \
                     WHERE app_id = $1",
                )
                .bind(app_id)
                .fetch_optional(pool)
                .await
                .map_err(|err| storage_err("load magma token", err))?;

                row.as_ref().map(row_to_token).transpose()
            }
            StoreBackend::Memory(mem) => {
                let db = mem.read().await;
                Ok(db.tokens.get(app_id).cloned())
            }
        }
    }

    pub async fn save_snapshot(&self, snapshot: &UnifiedHazardSnapshot) -> AppResult<()> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let payload = serde_json::to_value(snapshot)
                    .map_err(|err| storage_err("serialize hazard snapshot", err))?;

                sqlx::query(
                    "INSERT INTO hazard_snapshots (region_id, snapshot_id, generated_at, payload, updated_at) \
                     VALUES ($1, $2, $3::text::timestamptz, $4, NOW()) \
                     ON CONFLICT (region_id) DO UPDATE SET \
                         snapshot_id = EXCLUDED.snapshot_id, \
                         generated_at = EXCLUDED.generated_at, \
                         payload = EXCLUDED.payload, \
                         updated_at = NOW()",
                )
                .bind(&snapshot.region_id)
                .bind(&snapshot.snapshot_id)
                .bind(snapshot.generated_at.to_string())
                .bind(payload)
                .execute(pool)
                .await
                .map_err(|err| storage_err("save hazard snapshot", err))?;
                Ok(())
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                db.snapshots
                    .insert(snapshot.region_id.clone(), snapshot.clone());
                Ok(())
            }
        }
    }

    pub async fn load_snapshot(&self, region_id: &str) -> AppResult<Option<UnifiedHazardSnapshot>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let row = sqlx::query("SELECT payload FROM hazard_snapshots WHERE region_id = $1")
                    .bind(region_id)
                    .fetch_optional(pool)
                    .await
                    .map_err(|err| storage_err("load hazard snapshot", err))?;

                let Some(row) = row else {
                    return Ok(None);
                };

                let payload: serde_json::Value = row
                    .try_get("payload")
                    .map_err(|err| storage_err("decode snapshot payload", err))?;
                let snapshot = serde_json::from_value(payload)
                    .map_err(|err| storage_err("deserialize hazard snapshot", err))?;
                Ok(Some(snapshot))
            }
            StoreBackend::Memory(mem) => {
                let db = mem.read().await;
                Ok(db.snapshots.get(region_id).cloned())
            }
        }
    }

    pub async fn insert_report(&self, req: &CreateReportRequest) -> AppResult<VolunteerReport> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                // No-op update on conflict returns the existing row atomically without duplicating.
                let row = sqlx::query(
                    "INSERT INTO volunteer_reports ( \
                         id, local_id, region_id, lat, lng, category, note, status, reported_at \
                     ) \
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9::text::timestamptz) \
                     ON CONFLICT (local_id) DO UPDATE \
                         SET local_id = EXCLUDED.local_id \
                     RETURNING id, local_id, region_id, lat, lng, category, note, status, to_jsonb(reported_at) AS reported_at",
                )
                .bind(Uuid::new_v4())
                .bind(&req.local_id)
                .bind(&req.region_id)
                .bind(req.lat)
                .bind(req.lng)
                .bind(req.category.as_str())
                .bind(&req.note)
                .bind(UNVERIFIED_VOLUNTEER_STATUS)
                .bind(req.reported_at.to_string())
                .fetch_one(pool)
                .await
                .map_err(|err| storage_err("insert volunteer report", err))?;

                row_to_report(&row)
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                if let Some(existing) = db.reports_by_local_id.get(&req.local_id) {
                    return Ok(existing.clone());
                }

                let report = VolunteerReport {
                    report_id: Uuid::new_v4(),
                    local_id: req.local_id.clone(),
                    region_id: req.region_id.clone(),
                    lat: req.lat,
                    lng: req.lng,
                    category: req.category.clone(),
                    note: req.note.clone(),
                    status: UNVERIFIED_VOLUNTEER_STATUS.to_owned(),
                    source_badge: VOLUNTEER_SOURCE_BADGE.to_owned(),
                    reported_at: req.reported_at,
                };
                db.reports_by_local_id
                    .insert(req.local_id.clone(), report.clone());
                Ok(report)
            }
        }
    }

    pub async fn list_reports(&self, region_id: &str) -> AppResult<Vec<VolunteerReport>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, local_id, region_id, lat, lng, category, note, status, to_jsonb(reported_at) AS reported_at \
                     FROM volunteer_reports \
                     WHERE region_id = $1 \
                     ORDER BY reported_at DESC, local_id",
                )
                .bind(region_id)
                .fetch_all(pool)
                .await
                .map_err(|err| storage_err("list volunteer reports", err))?;

                rows.iter().map(row_to_report).collect()
            }
            StoreBackend::Memory(mem) => {
                let db = mem.read().await;
                let mut reports: Vec<VolunteerReport> = db
                    .reports_by_local_id
                    .values()
                    .filter(|report| report.region_id == region_id)
                    .cloned()
                    .collect();
                reports.sort_by(|a, b| {
                    b.reported_at
                        .cmp(&a.reported_at)
                        .then_with(|| a.local_id.cmp(&b.local_id))
                });
                Ok(reports)
            }
        }
    }

    /// Marks a volunteer report as operator-verified; `None` when the id is unknown.
    pub async fn verify_report(&self, report_id: Uuid) -> AppResult<Option<VolunteerReport>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE volunteer_reports SET status = 'verified' WHERE id = $1 \
                     RETURNING id, local_id, region_id, lat, lng, category, note, status, to_jsonb(reported_at) AS reported_at",
                )
                .bind(report_id)
                .fetch_optional(pool)
                .await
                .map_err(|err| storage_err("verify volunteer report", err))?;

                row.as_ref().map(row_to_report).transpose()
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                let Some(report) = db
                    .reports_by_local_id
                    .values_mut()
                    .find(|report| report.report_id == report_id)
                else {
                    return Ok(None);
                };
                report.status = VERIFIED_VOLUNTEER_STATUS.to_owned();
                report.source_badge = source_badge_for_status(&report.status).to_owned();
                Ok(Some(report.clone()))
            }
        }
    }

    /// Reverts an operator-verified report back to unverified, dropping its blocking effect.
    /// `None` when the id is unknown.
    pub async fn revoke_report(&self, report_id: Uuid) -> AppResult<Option<VolunteerReport>> {
        match &self.backend {
            StoreBackend::Postgres(pool) => {
                let row = sqlx::query(
                    "UPDATE volunteer_reports SET status = $2 WHERE id = $1 \
                     RETURNING id, local_id, region_id, lat, lng, category, note, status, to_jsonb(reported_at) AS reported_at",
                )
                .bind(report_id)
                .bind(UNVERIFIED_VOLUNTEER_STATUS)
                .fetch_optional(pool)
                .await
                .map_err(|err| storage_err("revoke volunteer report", err))?;

                row.as_ref().map(row_to_report).transpose()
            }
            StoreBackend::Memory(mem) => {
                let mut db = mem.write().await;
                let Some(report) = db
                    .reports_by_local_id
                    .values_mut()
                    .find(|report| report.report_id == report_id)
                else {
                    return Ok(None);
                };
                report.status = UNVERIFIED_VOLUNTEER_STATUS.to_owned();
                report.source_badge = source_badge_for_status(&report.status).to_owned();
                Ok(Some(report.clone()))
            }
        }
    }
}

async fn run_migrations(pool: &PgPool) -> AppResult<()> {
    for raw_stmt in INIT_MIGRATION_SQL.split(';') {
        let stmt = raw_stmt.trim();
        if stmt.is_empty() {
            continue;
        }
        sqlx::query(stmt)
            .execute(pool)
            .await
            .map_err(|err| storage_err("run init migration statement", err))?;
    }
    Ok(())
}

fn row_to_token(row: &PgRow) -> AppResult<StoredToken> {
    Ok(StoredToken {
        app_id: row
            .try_get("app_id")
            .map_err(|err| storage_err("decode token app_id", err))?,
        token: row
            .try_get("token")
            .map_err(|err| storage_err("decode token value", err))?,
        token_type: row
            .try_get("token_type")
            .map_err(|err| storage_err("decode token_type", err))?,
        expired_at: row
            .try_get::<sqlx::types::Json<Timestamp>, _>("expired_at")
            .map(|v| v.0)
            .map_err(|err| storage_err("decode token expired_at", err))?,
        backoff_until: row
            .try_get::<Option<sqlx::types::Json<Timestamp>>, _>("backoff_until")
            .map(|v| v.map(|t| t.0))
            .map_err(|err| storage_err("decode token backoff_until", err))?,
    })
}

fn row_to_report(row: &PgRow) -> AppResult<VolunteerReport> {
    let category_raw: String = row
        .try_get("category")
        .map_err(|err| storage_err("decode report category", err))?;
    let status: String = row
        .try_get("status")
        .map_err(|err| storage_err("decode report status", err))?;

    Ok(VolunteerReport {
        report_id: row
            .try_get("id")
            .map_err(|err| storage_err("decode report id", err))?,
        local_id: row
            .try_get("local_id")
            .map_err(|err| storage_err("decode report local_id", err))?,
        region_id: row
            .try_get("region_id")
            .map_err(|err| storage_err("decode report region_id", err))?,
        lat: row
            .try_get("lat")
            .map_err(|err| storage_err("decode report lat", err))?,
        lng: row
            .try_get("lng")
            .map_err(|err| storage_err("decode report lng", err))?,
        category: ReportCategory::from_db_str(&category_raw),
        note: row
            .try_get("note")
            .map_err(|err| storage_err("decode report note", err))?,
        source_badge: source_badge_for_status(&status).to_owned(),
        status,
        reported_at: row
            .try_get::<sqlx::types::Json<Timestamp>, _>("reported_at")
            .map(|v| v.0)
            .map_err(|err| storage_err("decode report reported_at", err))?,
    })
}

fn storage_err(context: &str, err: impl fmt::Display) -> AppError {
    AppError::Storage(format!("{context}: {err}"))
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;

    use super::*;
    use crate::models::snapshot::{AdvisoriesAndPress, VolcanoSummary};

    fn utc(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> Timestamp {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            year, month, day, hour, min, sec
        )
        .parse::<Timestamp>()
        .unwrap()
    }

    fn sample_snapshot(region_id: &str, snapshot_id: &str) -> UnifiedHazardSnapshot {
        UnifiedHazardSnapshot {
            snapshot_id: snapshot_id.to_owned(),
            region_id: region_id.to_owned(),
            generated_at: utc(2026, 12, 5, 10, 0, 0),
            source: "PVMBG MAGMA".to_owned(),
            uses_reported_inputs: true,
            volcano_summary: VolcanoSummary {
                ga_code: "MER".to_owned(),
                smithsonian_id: Some(263250),
                name: "Merapi".to_owned(),
                status_level: 3,
                status_label: "Siaga".to_owned(),
                vona_color: Some("ORANGE".to_owned()),
                vona_notice_id: None,
                last_var_noticenumber: Some("202612050001".to_owned()),
                official_recommendations: vec!["Stay outside 5 km sector.".to_owned()],
            },
            hazard_polygons: serde_json::json!({
                "type": "FeatureCollection",
                "features": [],
            }),
            advisories_and_press: AdvisoriesAndPress::default(),
        }
    }

    fn sample_report_req(
        local_id: &str,
        region_id: &str,
        category: ReportCategory,
        note: &str,
        reported_at: Timestamp,
    ) -> CreateReportRequest {
        CreateReportRequest {
            local_id: local_id.to_owned(),
            region_id: region_id.to_owned(),
            lat: -7.542,
            lng: 110.446,
            category,
            note: note.to_owned(),
            reported_at,
        }
    }

    #[tokio::test]
    async fn login_reservation_is_atomic_per_credential() {
        let db = PgStore::new_in_memory();
        let (a, b) = tokio::join!(db.reserve_login("one"), db.reserve_login("one"));
        assert_ne!(a.unwrap(), b.unwrap());
        assert!(!db.reserve_login("one").await.unwrap());
        assert!(db.reserve_login("two").await.unwrap());
    }

    #[tokio::test]
    async fn connect_none_or_blank_uses_in_memory_fallback() {
        let store = PgStore::connect(None)
            .await
            .expect("connect(None) should fall back to memory");
        assert!(!store.is_postgres_connected());

        let blank_store = PgStore::connect(Some("   "))
            .await
            .expect("connect(Some(blank)) should fall back to memory");
        assert!(!blank_store.is_postgres_connected());
    }

    #[tokio::test]
    async fn upsert_and_load_token_roundtrip_and_overwrite() {
        let store = PgStore::new_in_memory();
        let cloned = store.clone();

        assert!(
            store
                .load_token("sigap-rute")
                .await
                .expect("load missing token")
                .is_none()
        );

        let initial = StoredToken {
            app_id: "sigap-rute".to_owned(),
            token: "token-v1".to_owned(),
            token_type: "Bearer".to_owned(),
            expired_at: utc(2028, 4, 9, 0, 0, 0),
            backoff_until: None,
        };
        store
            .upsert_token(&initial)
            .await
            .expect("upsert initial token");

        let loaded = cloned
            .load_token("sigap-rute")
            .await
            .expect("load initial token")
            .expect("token should exist");
        assert_eq!(loaded.app_id, "sigap-rute");
        assert_eq!(loaded.token, "token-v1");
        assert_eq!(loaded.token_type, "Bearer");
        assert_eq!(loaded.expired_at, utc(2028, 4, 9, 0, 0, 0));
        assert_eq!(loaded.backoff_until, None);

        let updated = StoredToken {
            token: "token-v2".to_owned(),
            backoff_until: Some(utc(2026, 12, 5, 11, 30, 0)),
            ..initial
        };
        store
            .upsert_token(&updated)
            .await
            .expect("upsert updated token");

        let reloaded = store
            .load_token("sigap-rute")
            .await
            .expect("load updated token")
            .expect("updated token should exist");
        assert_eq!(reloaded.token, "token-v2");
        assert_eq!(reloaded.backoff_until, Some(utc(2026, 12, 5, 11, 30, 0)));
    }

    #[tokio::test]
    async fn save_and_load_snapshot_roundtrip_and_replace() {
        let store = PgStore::new_in_memory();

        assert!(
            store
                .load_snapshot("merapi")
                .await
                .expect("load missing snapshot")
                .is_none()
        );

        let v1 = sample_snapshot("merapi", "snap-001");
        store.save_snapshot(&v1).await.expect("save v1 snapshot");

        let loaded = store
            .load_snapshot("merapi")
            .await
            .expect("load v1 snapshot")
            .expect("snapshot should exist");
        assert_eq!(loaded.snapshot_id, "snap-001");
        assert_eq!(loaded.region_id, "merapi");
        assert_eq!(loaded.volcano_summary.ga_code, "MER");

        let v2 = sample_snapshot("merapi", "snap-002");
        store.save_snapshot(&v2).await.expect("save v2 snapshot");

        let replaced = store
            .load_snapshot("merapi")
            .await
            .expect("load v2 snapshot")
            .expect("replaced snapshot should exist");
        assert_eq!(replaced.snapshot_id, "snap-002");
    }

    #[tokio::test]
    async fn insert_report_is_idempotent_on_local_id_and_forces_unverified_metadata() {
        let store = PgStore::new_in_memory();

        let first_req = sample_report_req(
            "device-a-001",
            "merapi",
            ReportCategory::AliranLahar,
            "Lahar flow blocking river crossing",
            utc(2026, 12, 5, 9, 15, 0),
        );
        let first = store
            .insert_report(&first_req)
            .await
            .expect("insert initial report");

        assert_eq!(first.local_id, "device-a-001");
        assert_eq!(first.region_id, "merapi");
        assert_eq!(first.category, ReportCategory::AliranLahar);
        assert_eq!(first.note, "Lahar flow blocking river crossing");
        assert_eq!(first.status, "unverified_volunteer");
        assert_eq!(first.source_badge, VOLUNTEER_SOURCE_BADGE);

        let duplicate_req = sample_report_req(
            "device-a-001",
            "merapi",
            ReportCategory::JembatanPutus,
            "Duplicate retry with altered payload",
            utc(2026, 12, 5, 9, 20, 0),
        );
        let duplicate = store
            .insert_report(&duplicate_req)
            .await
            .expect("idempotent duplicate insert");

        assert_eq!(duplicate.report_id, first.report_id);
        assert_eq!(duplicate.category, ReportCategory::AliranLahar);
        assert_eq!(duplicate.note, "Lahar flow blocking river crossing");
        assert_eq!(duplicate.status, "unverified_volunteer");
        assert_eq!(duplicate.source_badge, VOLUNTEER_SOURCE_BADGE);

        let listed = store
            .list_reports("merapi")
            .await
            .expect("list merapi reports");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].report_id, first.report_id);
    }

    #[tokio::test]
    async fn list_reports_filters_region_and_orders_by_reported_at_desc() {
        let store = PgStore::new_in_memory();

        let t1 = utc(2026, 12, 5, 8, 0, 0);
        let t2 = utc(2026, 12, 5, 9, 0, 0);
        let t3 = utc(2026, 12, 5, 10, 0, 0);

        store
            .insert_report(&sample_report_req(
                "local-mid",
                "merapi",
                ReportCategory::Longsor,
                "Middle report",
                t2,
            ))
            .await
            .expect("insert middle report");
        store
            .insert_report(&sample_report_req(
                "local-old",
                "merapi",
                ReportCategory::PohonTumbangAbuTebal,
                "Oldest report",
                t1,
            ))
            .await
            .expect("insert oldest report");
        store
            .insert_report(&sample_report_req(
                "local-new",
                "merapi",
                ReportCategory::JembatanPutus,
                "Newest report",
                t3,
            ))
            .await
            .expect("insert newest report");
        store
            .insert_report(&sample_report_req(
                "local-other-region",
                "semeru",
                ReportCategory::AliranLahar,
                "Other region report",
                t3,
            ))
            .await
            .expect("insert semeru report");

        let merapi_reports = store
            .list_reports("merapi")
            .await
            .expect("list merapi reports");
        let ids: Vec<&str> = merapi_reports.iter().map(|r| r.local_id.as_str()).collect();
        assert_eq!(ids, vec!["local-new", "local-mid", "local-old"]);

        let semeru_reports = store
            .list_reports("semeru")
            .await
            .expect("list semeru reports");
        assert_eq!(semeru_reports.len(), 1);
        assert_eq!(semeru_reports[0].local_id, "local-other-region");

        let empty_reports = store
            .list_reports("agung")
            .await
            .expect("list empty region reports");
        assert!(empty_reports.is_empty());
    }

    #[tokio::test]
    async fn revoke_report_reverts_verified_status_and_unknown_id_is_none() {
        let store = PgStore::new_in_memory();
        let inserted = store
            .insert_report(&sample_report_req(
                "device-revoke-001",
                "merapi",
                ReportCategory::Longsor,
                "Road blocked",
                utc(2026, 12, 5, 9, 15, 0),
            ))
            .await
            .expect("insert report");

        let verified = store
            .verify_report(inserted.report_id)
            .await
            .expect("verify report")
            .expect("known report must verify");
        assert_eq!(verified.status, VERIFIED_VOLUNTEER_STATUS);

        let revoked = store
            .revoke_report(inserted.report_id)
            .await
            .expect("revoke report")
            .expect("known report must revoke");
        assert_eq!(revoked.status, UNVERIFIED_VOLUNTEER_STATUS);
        assert_eq!(revoked.source_badge, VOLUNTEER_SOURCE_BADGE);

        let listed = store
            .list_reports("merapi")
            .await
            .expect("list merapi reports");
        assert_eq!(listed[0].status, UNVERIFIED_VOLUNTEER_STATUS);

        assert!(
            store
                .revoke_report(Uuid::new_v4())
                .await
                .expect("unknown id revoke should not error")
                .is_none()
        );
    }
}
