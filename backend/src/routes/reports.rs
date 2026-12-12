use axum::Json;
use axum::extract::{Path, Query, State};
use http::StatusCode;
use http::header::HeaderMap;
use serde::Deserialize;
use uuid::Uuid;

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::hazard::snapshot::find_region_in_dir;
use crate::models::report::{CreateReportRequest, CreateReportResponse, VolunteerReport};
use crate::storage::postgres::PgStore;

const DEFAULT_REGION_ID: &str = "merapi";
const MAX_LOCAL_ID_CHARS: usize = 128;
const MAX_NOTE_CHARS: usize = 500;
const ADMIN_TOKEN_HEADER: &str = "X-Admin-Token";

/// Query parameters for listing volunteer field reports.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ReportsQuery {
    /// Volcanic region identifier to filter reports by (defaults to `"merapi"` when omitted).
    #[param(example = "merapi")]
    pub region: Option<String>,
}

/// Submit an unverified volunteer field report.
///
/// Validates input fields and coordinates against the Indonesia bounding box (CF-10),
/// deduplicates retries idempotently by `local_id`, and stores new reports with
/// `status = "unverified_volunteer"`, separate from official PVMBG hazard data.
/// An idempotent retry returns the existing report unchanged, including its status.
#[utoipa::path(
    post,
    path = "/bff/v1/reports",
    tag = "Volunteer Field Reports",
    request_body = CreateReportRequest,
    responses(
        (
            status = 201,
            description = "Report accepted, or the existing report returned unchanged when local_id already exists (status = \"unverified_volunteer\" for new reports)",
            body = CreateReportResponse
        ),
        (
            status = 400,
            description = "Invalid local_id, unsupported region_id, coordinates outside Indonesia bounding box (CF-10), NUL or control characters, or note exceeding 500 characters",
            body = ErrorResponse
        ),
        (
            status = 500,
            description = "Storage failure while persisting volunteer report",
            body = ErrorResponse
        )
    )
)]
pub async fn create_report(
    State(state): State<AppState>,
    Json(mut req): Json<CreateReportRequest>,
) -> AppResult<(StatusCode, Json<CreateReportResponse>)> {
    let response = create_report_in_store(&state.pg, &mut req, &state.config.pack_dir).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

/// List volunteer roadblock reports for a volcanic region.
///
/// Returns both unverified and operator-verified volunteer reports (distinguished by
/// `source_badge`), ordered newest first and kept strictly separate from official PVMBG
/// hazard feeds. Defaults to region `"merapi"` when `region` is omitted.
#[utoipa::path(
    get,
    path = "/bff/v1/reports",
    tag = "Volunteer Field Reports",
    params(ReportsQuery),
    responses(
        (
            status = 200,
            description = "Volunteer roadblock reports (unverified and operator-verified, distinguished by source_badge) ordered newest first, separated from official PVMBG data",
            body = Vec<VolunteerReport>
        ),
        (
            status = 404,
            description = "Unsupported region",
            body = ErrorResponse
        ),
        (
            status = 500,
            description = "Storage failure while listing volunteer reports",
            body = ErrorResponse
        )
    )
)]
pub async fn list_reports(
    State(state): State<AppState>,
    Query(query): Query<ReportsQuery>,
) -> AppResult<Json<Vec<VolunteerReport>>> {
    let reports = list_reports_from_store(&state.pg, &query, &state.config.pack_dir).await?;
    Ok(Json(reports))
}

/// Verify a volunteer road-block report as an operator.
///
/// Requires the `X-Admin-Token` header matching the configured `REPORT_ADMIN_TOKEN`;
/// verification promotes the report to `status = "verified"` so it becomes a
/// `HARD_BLOCK` hazard in `/bff/v1/hazards/edge-blocks` and `/bff/v1/hazards/snapshot`
/// (FR-03). Fails closed with `401` when no admin token is configured.
#[utoipa::path(
    post,
    path = "/bff/v1/reports/{report_id}/verify",
    tag = "Volunteer Field Reports",
    params(
        ("report_id" = Uuid, Path, description = "Volunteer report identifier to verify"),
        (
            "X-Admin-Token" = String,
            Header,
            description = "Operator token matching the server's REPORT_ADMIN_TOKEN"
        )
    ),
    responses(
        (
            status = 200,
            description = "Report verified; status = \"verified\" and the verified operator source badge",
            body = VolunteerReport
        ),
        (
            status = 400,
            description = "report_id is not a valid UUID",
            body = ErrorResponse
        ),
        (
            status = 401,
            description = "Missing or mismatched X-Admin-Token, or no admin token configured",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "No volunteer report exists with the given report_id",
            body = ErrorResponse
        ),
        (
            status = 500,
            description = "Storage failure while verifying the volunteer report",
            body = ErrorResponse
        )
    )
)]
pub async fn verify_report(
    State(state): State<AppState>,
    Path(report_id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<VolunteerReport>> {
    authorize_admin(&state, &headers)?;
    let report_id = Uuid::parse_str(report_id.trim())
        .map_err(|_| AppError::BadRequest("report_id must be a valid UUID".to_owned()))?;
    let report =
        state.pg.verify_report(report_id).await?.ok_or_else(|| {
            AppError::NotFound(format!("volunteer report not found: {report_id}"))
        })?;
    Ok(Json(report))
}

/// Revoke a previously verified volunteer road-block report as an operator.
///
/// Requires the `X-Admin-Token` header matching the configured `REPORT_ADMIN_TOKEN`.
/// Revocation sets `status = "unverified_volunteer"`, so the report stops contributing a
/// `HARD_BLOCK` hazard to `/bff/v1/hazards/edge-blocks` and `/bff/v1/hazards/snapshot`
/// once the road reopens. Fails closed with `401` when no admin token is configured.
#[utoipa::path(
    post,
    path = "/bff/v1/reports/{report_id}/revoke",
    tag = "Volunteer Field Reports",
    params(
        ("report_id" = Uuid, Path, description = "Volunteer report identifier to revoke"),
        (
            "X-Admin-Token" = String,
            Header,
            description = "Operator token matching the server's REPORT_ADMIN_TOKEN"
        )
    ),
    responses(
        (
            status = 200,
            description = "Report revoked; status = \"unverified_volunteer\" and the unverified volunteer source badge",
            body = VolunteerReport
        ),
        (
            status = 400,
            description = "report_id is not a valid UUID",
            body = ErrorResponse
        ),
        (
            status = 401,
            description = "Missing or mismatched X-Admin-Token, or no admin token configured",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "No volunteer report exists with the given report_id",
            body = ErrorResponse
        ),
        (
            status = 500,
            description = "Storage failure while revoking the volunteer report",
            body = ErrorResponse
        )
    )
)]
pub async fn revoke_report(
    State(state): State<AppState>,
    Path(report_id): Path<String>,
    headers: HeaderMap,
) -> AppResult<Json<VolunteerReport>> {
    authorize_admin(&state, &headers)?;
    let report_id = Uuid::parse_str(report_id.trim())
        .map_err(|_| AppError::BadRequest("report_id must be a valid UUID".to_owned()))?;
    let report =
        state.pg.revoke_report(report_id).await?.ok_or_else(|| {
            AppError::NotFound(format!("volunteer report not found: {report_id}"))
        })?;
    Ok(Json(report))
}

// Fails closed: no configured token, blank token, missing header, or mismatch all yield 401.
pub(super) fn authorize_admin(state: &AppState, headers: &HeaderMap) -> AppResult<()> {
    let Some(expected) = state
        .config
        .report_admin_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(AppError::Unauthorized(
            "report verification is not configured".to_owned(),
        ));
    };
    let provided = headers
        .get(ADMIN_TOKEN_HEADER)
        .and_then(|value| value.to_str().ok());
    match provided {
        Some(provided) if constant_time_eq(provided.as_bytes(), expected.as_bytes()) => Ok(()),
        _ => Err(AppError::Unauthorized(
            "missing or invalid admin token".to_owned(),
        )),
    }
}

// Compares without early exit so timing does not reveal how many leading bytes matched.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn create_report_in_store(
    pg: &PgStore,
    req: &mut CreateReportRequest,
    pack_dir: &std::path::Path,
) -> AppResult<CreateReportResponse> {
    validate_and_normalize_report(req, pack_dir)?;
    let saved = pg.insert_report(req).await?;
    Ok(CreateReportResponse {
        accepted: true,
        report_id: saved.report_id,
        status: saved.status,
    })
}

async fn list_reports_from_store(
    pg: &PgStore,
    query: &ReportsQuery,
    pack_dir: &std::path::Path,
) -> AppResult<Vec<VolunteerReport>> {
    let region = resolve_list_region(query.region.as_deref(), pack_dir)?;
    pg.list_reports(&region).await
}

fn validate_and_normalize_report(
    req: &mut CreateReportRequest,
    pack_dir: &std::path::Path,
) -> AppResult<()> {
    req.local_id = req.local_id.trim().to_owned();
    req.region_id = req.region_id.trim().to_ascii_lowercase();
    req.note = req.note.trim().to_owned();

    if req.local_id.is_empty() {
        return Err(AppError::BadRequest(
            "local_id must not be empty".to_owned(),
        ));
    }
    if req.local_id.chars().count() > MAX_LOCAL_ID_CHARS {
        return Err(AppError::BadRequest(format!(
            "local_id must be at most {MAX_LOCAL_ID_CHARS} characters"
        )));
    }
    if req.local_id.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "local_id must not contain control characters".to_owned(),
        ));
    }
    if find_region_in_dir(&req.region_id, pack_dir).is_none() {
        return Err(AppError::BadRequest(format!(
            "unsupported region_id: {}",
            req.region_id
        )));
    }
    // Enforce Indonesia bounding box (CF-10) before persisting volunteer coordinates.
    if !is_in_indonesia_bbox(req.lat, req.lng) {
        return Err(AppError::BadRequest(
            "coordinates must be within Indonesia bounding box".to_owned(),
        ));
    }
    if req.note.contains('\0') {
        return Err(AppError::BadRequest(
            "note must not contain NUL bytes".to_owned(),
        ));
    }
    if req.note.chars().count() > MAX_NOTE_CHARS {
        return Err(AppError::BadRequest(format!(
            "note must be at most {MAX_NOTE_CHARS} characters"
        )));
    }

    Ok(())
}

fn resolve_list_region(region: Option<&str>, pack_dir: &std::path::Path) -> AppResult<String> {
    let normalized = region
        .unwrap_or(DEFAULT_REGION_ID)
        .trim()
        .to_ascii_lowercase();
    let Some(definition) = find_region_in_dir(&normalized, pack_dir) else {
        return Err(AppError::NotFound(format!(
            "unsupported region: {normalized}"
        )));
    };
    Ok(definition.region_id)
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::*;
    use crate::models::report::{ReportCategory, VOLUNTEER_SOURCE_BADGE};

    fn sample_request() -> CreateReportRequest {
        CreateReportRequest {
            local_id: "  dev-001  ".to_owned(),
            region_id: "  MERAPI ".to_owned(),
            lat: -7.542,
            lng: 110.446,
            category: ReportCategory::AliranLahar,
            note: "  Bridge flooded by cold lahar  ".to_owned(),
            reported_at: Utc
                .with_ymd_and_hms(2026, 12, 10, 8, 30, 0)
                .single()
                .expect("valid utc timestamp"),
        }
    }

    #[test]
    fn constant_time_eq_handles_same_and_different_lengths() {
        assert!(constant_time_eq(b"secret", b"secret"));
        // Same length, differing content: exercises the XOR fold, not the early return.
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"secrets"));
        assert!(!constant_time_eq(b"", b"x"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn authorize_admin_fails_closed_on_missing_or_blank_token() {
        for (configured, sent) in [(None, "test-admin"), (Some(""), ""), (Some("   "), "   ")] {
            let mut config = crate::config::AppConfig::default_for_tests();
            config.report_admin_token = configured.map(str::to_owned);
            let state = AppState::for_tests(config).expect("AppState::for_tests should succeed");
            let mut headers = HeaderMap::new();
            headers.insert(ADMIN_TOKEN_HEADER, sent.parse().expect("valid header"));
            let err = authorize_admin(&state, &headers).unwrap_err();
            assert_eq!(err.status_code(), StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    async fn create_report_normalizes_persists_and_is_idempotent() {
        let store = PgStore::new_in_memory();

        let mut first_req = sample_request();
        let first = create_report_in_store(&store, &mut first_req, std::path::Path::new("."))
            .await
            .expect("valid report should be accepted");

        assert!(first.accepted);
        assert_eq!(first.status, "unverified_volunteer");
        assert_eq!(first_req.local_id, "dev-001");
        assert_eq!(first_req.region_id, "merapi");
        assert_eq!(first_req.note, "Bridge flooded by cold lahar");

        let mut retry_req = sample_request();
        retry_req.local_id = "dev-001".to_owned();
        retry_req.note = "Different retry payload".to_owned();
        let retry = create_report_in_store(&store, &mut retry_req, std::path::Path::new("."))
            .await
            .expect("idempotent retry should succeed");

        assert!(retry.accepted);
        assert_eq!(retry.report_id, first.report_id);
        assert_eq!(retry.status, "unverified_volunteer");

        let listed = list_reports_from_store(
            &store,
            &ReportsQuery { region: None },
            std::path::Path::new("."),
        )
        .await
        .expect("default merapi listing should succeed");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].report_id, first.report_id);
        assert_eq!(listed[0].local_id, "dev-001");
        assert_eq!(listed[0].region_id, "merapi");
        assert_eq!(listed[0].note, "Bridge flooded by cold lahar");
        assert_eq!(listed[0].status, "unverified_volunteer");
        assert_eq!(listed[0].source_badge, VOLUNTEER_SOURCE_BADGE);
    }

    #[tokio::test]
    async fn create_report_rejects_invalid_inputs_with_bad_request() {
        let store = PgStore::new_in_memory();

        let mut empty_local_id = sample_request();
        empty_local_id.local_id = "   ".to_owned();
        let err = create_report_in_store(&store, &mut empty_local_id, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut long_local_id = sample_request();
        long_local_id.local_id = "a".repeat(MAX_LOCAL_ID_CHARS + 1);
        let err = create_report_in_store(&store, &mut long_local_id, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut control_local_id = sample_request();
        control_local_id.local_id = "dev\n001".to_owned();
        let err = create_report_in_store(&store, &mut control_local_id, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut nul_local_id = sample_request();
        nul_local_id.local_id = "dev-\0-id".to_owned();
        let err = create_report_in_store(&store, &mut nul_local_id, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut unknown_region = sample_request();
        unknown_region.region_id = "agung".to_owned();
        let err = create_report_in_store(&store, &mut unknown_region, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut outside_bbox = sample_request();
        outside_bbox.lat = 37.77;
        outside_bbox.lng = -122.41;
        let err = create_report_in_store(&store, &mut outside_bbox, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut nan_coords = sample_request();
        nan_coords.lat = f64::NAN;
        let err = create_report_in_store(&store, &mut nan_coords, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut pos_inf_coords = sample_request();
        pos_inf_coords.lat = f64::INFINITY;
        let err = create_report_in_store(&store, &mut pos_inf_coords, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut neg_inf_coords = sample_request();
        neg_inf_coords.lng = f64::NEG_INFINITY;
        let err = create_report_in_store(&store, &mut neg_inf_coords, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut nul_note = sample_request();
        nul_note.note = "Bridge blocked\0here".to_owned();
        let err = create_report_in_store(&store, &mut nul_note, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);

        let mut long_note = sample_request();
        long_note.note = "é".repeat(MAX_NOTE_CHARS + 1);
        let err = create_report_in_store(&store, &mut long_note, std::path::Path::new("."))
            .await
            .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn create_report_accepts_exact_length_boundaries() {
        let store = PgStore::new_in_memory();
        let mut req = sample_request();
        req.local_id = format!("  {}  ", "x".repeat(MAX_LOCAL_ID_CHARS));
        req.note = format!("  {}  ", "é".repeat(MAX_NOTE_CHARS));

        let saved = create_report_in_store(&store, &mut req, std::path::Path::new("."))
            .await
            .expect("boundary lengths after trimming should be accepted");
        assert!(saved.accepted);
        assert_eq!(req.local_id.chars().count(), MAX_LOCAL_ID_CHARS);
        assert_eq!(req.note.chars().count(), MAX_NOTE_CHARS);
    }

    #[tokio::test]
    async fn revoke_route_requires_admin_and_reverts_status() {
        use axum::Router;
        use axum::body::Body;
        use axum::routing::post;
        use http::Request;
        use tower::ServiceExt;

        let mut config = crate::config::AppConfig::default_for_tests();
        config.report_admin_token = Some("test-admin".to_owned());
        let state = AppState::for_tests(config).expect("AppState::for_tests should succeed");

        let mut req = sample_request();
        let report = create_report_in_store(&state.pg, &mut req, std::path::Path::new("."))
            .await
            .expect("insert report");
        state
            .pg
            .verify_report(report.report_id)
            .await
            .expect("verify report")
            .expect("known report must verify");

        let app = Router::new()
            .route("/bff/v1/reports/{report_id}/revoke", post(revoke_report))
            .with_state(state);
        let uri = format!("/bff/v1/reports/{}/revoke", report.report_id);
        let revoke = |token: Option<&str>| {
            let mut builder = Request::builder().method("POST").uri(&uri);
            if let Some(token) = token {
                builder = builder.header(ADMIN_TOKEN_HEADER, token);
            }
            app.clone().oneshot(builder.body(Body::empty()).unwrap())
        };

        assert_eq!(
            revoke(None).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            revoke(Some("wrong-token")).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let resp = revoke(Some("test-admin")).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: VolunteerReport = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body.status, "unverified_volunteer");
        assert_eq!(body.source_badge, VOLUNTEER_SOURCE_BADGE);

        let bad_uuid = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/bff/v1/reports/not-a-uuid/revoke")
                    .header(ADMIN_TOKEN_HEADER, "test-admin")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_uuid.status(), StatusCode::BAD_REQUEST);

        let unknown = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/bff/v1/reports/{}/revoke", Uuid::new_v4()))
                    .header(ADMIN_TOKEN_HEADER, "test-admin")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn list_reports_defaults_to_merapi_normalizes_region_and_rejects_unknown() {
        let store = PgStore::new_in_memory();

        let mut merapi_req = sample_request();
        merapi_req.local_id = "merapi-1".to_owned();
        merapi_req.region_id = "merapi".to_owned();
        create_report_in_store(&store, &mut merapi_req, std::path::Path::new("."))
            .await
            .expect("insert merapi report");

        let mut semeru_req = sample_request();
        semeru_req.local_id = "semeru-1".to_owned();
        semeru_req.region_id = "SEMERU".to_owned();
        semeru_req.lat = -8.108;
        semeru_req.lng = 112.92;
        create_report_in_store(&store, &mut semeru_req, std::path::Path::new("."))
            .await
            .expect("insert semeru report");

        let default_list = list_reports_from_store(
            &store,
            &ReportsQuery { region: None },
            std::path::Path::new("."),
        )
        .await
        .expect("omitted region defaults to merapi");
        assert_eq!(default_list.len(), 1);
        assert_eq!(default_list[0].local_id, "merapi-1");

        let semeru_list = list_reports_from_store(
            &store,
            &ReportsQuery {
                region: Some("  Semeru ".to_owned()),
            },
            std::path::Path::new("."),
        )
        .await
        .expect("mixed-case semeru query should resolve");
        assert_eq!(semeru_list.len(), 1);
        assert_eq!(semeru_list[0].local_id, "semeru-1");

        let err = list_reports_from_store(
            &store,
            &ReportsQuery {
                region: Some("agung".to_owned()),
            },
            std::path::Path::new("."),
        )
        .await
        .unwrap_err();
        assert_eq!(err.status_code(), StatusCode::NOT_FOUND);

        let blank_err = list_reports_from_store(
            &store,
            &ReportsQuery {
                region: Some("   ".to_owned()),
            },
            std::path::Path::new("."),
        )
        .await
        .unwrap_err();
        assert_eq!(blank_err.status_code(), StatusCode::NOT_FOUND);
    }
}
