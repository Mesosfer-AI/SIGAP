use axum::{Json, extract::State};
use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

use crate::core::state::AppState;
use crate::magma::auth::TokenStatus;

const DAILY_QUOTA_LIMIT: u64 = 5_000;

/// Connectivity status of optional PostgreSQL and Redis backing services.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct StorageStatus {
    /// Whether the PostgreSQL connection pool is connected and available.
    #[schema(example = true)]
    pub postgres_connected: bool,
    /// Whether the Redis cache connection manager is connected and available.
    #[schema(example = true)]
    pub redis_connected: bool,
}

/// BFF liveness, MAGMA authentication state, daily upstream quota usage, and storage health payload.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct HealthResponse {
    /// Liveness indicator (`"ok"` when the BFF HTTP service is healthy).
    #[schema(value_type = String, example = "ok")]
    pub status: &'static str,
    /// UTC timestamp of the most recent completed background hazard sync, or `null` if none has finished yet.
    #[schema(example = "2026-12-10T08:30:00Z")]
    pub last_sync_at: Option<DateTime<Utc>>,
    /// Current state of the MAGMA stakeholder authentication token.
    pub token_status: TokenStatus,
    /// Estimated number of upstream MAGMA `/api/v2` requests consumed during the current UTC day.
    #[schema(example = 12)]
    pub estimated_daily_quota_used: u64,
    /// Daily upstream MAGMA `/api/v2` request limit enforced by the BFF (5,000 requests/day).
    #[schema(example = 5000)]
    pub daily_quota_limit: u64,
    /// Sorted list of region identifiers currently present in the in-memory hazard snapshot cache.
    pub cached_regions: Vec<String>,
    /// Connectivity flags for PostgreSQL and Redis storage backends.
    pub storage: StorageStatus,
}

#[utoipa::path(
    get,
    path = "/bff/v1/health",
    tag = "System & Health",
    summary = "Check BFF liveness, MAGMA token state, quota usage, and storage health",
    description = "Returns BFF liveness, timestamp of the latest completed hazard sync, MAGMA stakeholder token status, estimated daily `/api/v2` quota usage against the 5,000-request daily limit, currently cached region IDs, and PostgreSQL/Redis connectivity.",
    responses(
        (
            status = 200,
            description = "BFF health, MAGMA token state, quota usage, and storage connectivity",
            body = HealthResponse
        )
    )
)]
pub async fn health_handler(State(state): State<AppState>) -> Json<HealthResponse> {
    let last_sync_at = *state.last_sync_at.read().await;
    let token_status = state.magma.token_status().await;
    let estimated_daily_quota_used = state.magma.daily_quota_used().await;
    let mut cached_regions: Vec<String> = state.snapshots.read().await.keys().cloned().collect();
    cached_regions.sort();

    Json(HealthResponse {
        status: "ok",
        last_sync_at,
        token_status,
        estimated_daily_quota_used,
        daily_quota_limit: DAILY_QUOTA_LIMIT,
        cached_regions,
        storage: StorageStatus {
            postgres_connected: state.pg.is_postgres_connected(),
            redis_connected: state.cache.is_redis_connected(),
        },
    })
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    #[test]
    fn health_response_serializes_expected_contract() {
        let sync_at = Utc
            .with_ymd_and_hms(2026, 12, 10, 8, 30, 0)
            .single()
            .expect("valid utc timestamp");

        let payload = HealthResponse {
            status: "ok",
            last_sync_at: Some(sync_at),
            token_status: TokenStatus::MissingCredentials,
            estimated_daily_quota_used: 12,
            daily_quota_limit: DAILY_QUOTA_LIMIT,
            cached_regions: vec!["merapi".to_owned(), "semeru".to_owned()],
            storage: StorageStatus {
                postgres_connected: false,
                redis_connected: true,
            },
        };

        let value = serde_json::to_value(&payload).expect("serialize health response");
        assert_eq!(
            value,
            json!({
                "status": "ok",
                "last_sync_at": "2026-12-10T08:30:00Z",
                "token_status": { "state": "missing_credentials" },
                "estimated_daily_quota_used": 12,
                "daily_quota_limit": 5000,
                "cached_regions": ["merapi", "semeru"],
                "storage": {
                    "postgres_connected": false,
                    "redis_connected": true,
                }
            })
        );
    }

    #[test]
    fn health_response_serializes_null_last_sync_and_backoff_token_status() {
        let payload = HealthResponse {
            status: "ok",
            last_sync_at: None,
            token_status: TokenStatus::Backoff {
                retry_after_secs: 120,
            },
            estimated_daily_quota_used: 0,
            daily_quota_limit: DAILY_QUOTA_LIMIT,
            cached_regions: Vec::new(),
            storage: StorageStatus {
                postgres_connected: true,
                redis_connected: true,
            },
        };

        let value = serde_json::to_value(&payload).expect("serialize health response");
        assert_eq!(value["last_sync_at"], json!(null));
        assert_eq!(
            value["token_status"],
            json!({ "state": "backoff", "retry_after_secs": 120 })
        );
        assert_eq!(value["daily_quota_limit"], json!(5000));
    }
}
