use axum::{
    Json,
    extract::{Query, State},
    response::IntoResponse,
};
use http::{
    StatusCode,
    header::{CACHE_CONTROL, HeaderValue},
};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::edge_blocking::{classify_edges, verified_report_features};
use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::hazard::krb::official_krb_zones;
use crate::hazard::snapshot::{road_graph_for_region_in_dir, simulation_scenarios};
use crate::models::region::{EdgeBlock, EdgeBlockResponse, EdgeBlockSummary, SimulationScenario};
use crate::models::report::VolunteerReport;
use crate::models::snapshot::{LocationCheckResponse, RoutingAction, UnifiedHazardSnapshot};

const DEFAULT_REGION: &str = "merapi";
const SNAPSHOT_CACHE_CONTROL: &str = "public, max-age=60";

/// Query parameters for region-scoped hazard snapshot and simulation endpoints.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RegionQuery {
    /// Pilot region ID ("merapi" or "semeru"); defaults to "merapi" when omitted.
    #[param(example = "merapi")]
    pub region: Option<String>,
}

/// Query parameters for point-in-polygon multi-hazard location checks within Indonesia.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LocationQuery {
    /// Latitude in decimal degrees within the Indonesia bounding box (`-11.5..=6.5`, CF-10).
    #[param(example = -7.542)]
    pub lat: f64,
    /// Longitude in decimal degrees within the Indonesia bounding box (`94.5..=141.5`, CF-10).
    #[param(example = 110.446)]
    pub lng: f64,
}

/// Fetch the unified geohazard snapshot for a pilot volcanic region.
///
/// Aggregates cached or freshly built MAGMA volcanic activity, corrected VONA ash plume
/// heights (CF-02), directional sector hazards (CF-03), separated landslide vs relocation
/// info zones (CF-06), and HTML-sanitized press releases (CF-08). Verified volunteer report
/// blocks are appended as `VOLUNTEER_VERIFIED_BLOCK` hazard features (id `vr-*`) and stop
/// blocking after 7 days (`VOLUNTEER_BLOCK_MAX_AGE_DAYS`) even though their status stays `verified`.
#[utoipa::path(
    get,
    path = "/bff/v1/hazards/snapshot",
    tag = "Geohazards & Location",
    params(RegionQuery),
    responses(
        (
            status = 200,
            description = "Unified geohazard snapshot (`Cache-Control: public, max-age=60`) with CF-02 corrected VONA heights, CF-03 sector hazards, CF-06 separated landslide vs relocation info zones, CF-08 sanitized press releases, and verified volunteer report blocks (`vr-*`, blocking only for reports younger than 7 days).",
            body = UnifiedHazardSnapshot,
            headers(
                ("Cache-Control" = String, description = "HTTP cache policy (`public, max-age=60`).")
            )
        ),
        (
            status = 400,
            description = "Invalid request because the `region` query parameter is empty.",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "Requested pilot region is not supported.",
            body = ErrorResponse
        ),
        (
            status = 429,
            description = "MAGMA upstream rate-limit backoff is active or the CF-01 daily `/api/v2` quota safety ceiling (`4,800` req/day) has been reached; retry after the `Retry-After` interval.",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying while MAGMA rate-limit backoff is active or after reaching the CF-01 daily `/api/v2` quota safety ceiling (`4,800` req/day).")
            )
        ),
        (
            status = 502,
            description = "Upstream MAGMA service error while building the hazard snapshot.",
            body = ErrorResponse
        ),
    )
)]
pub async fn get_snapshot(
    State(state): State<AppState>,
    Query(query): Query<RegionQuery>,
) -> AppResult<impl IntoResponse> {
    let region = resolve_region(query.region.as_deref())?;
    let mut snapshot = state.get_or_build_snapshot(&region).await?;

    // Verified report blocks must also show on the map (FR-06); the merge touches only the
    // returned copy, never the cached snapshot.
    let reports = verified_reports_or_empty(&state, &region).await;
    merge_verified_report_features(&mut snapshot.hazard_polygons, &reports);

    Ok((
        StatusCode::OK,
        [(
            CACHE_CONTROL,
            HeaderValue::from_static(SNAPSHOT_CACHE_CONTROL),
        )],
        Json(snapshot),
    ))
}

/// List deterministic disaster simulation presets for a pilot volcanic region.
///
/// Returns jury-demo simulation scenarios stamped with `is_simulated: true` (FR-08) so
/// clients can distinguish synthetic drill polygons from live MAGMA observations.
#[utoipa::path(
    get,
    path = "/bff/v1/hazards/simulations",
    tag = "Geohazards & Location",
    params(RegionQuery),
    responses(
        (
            status = 200,
            description = "Deterministic jury-demo simulation presets stamped `is_simulated: true` (FR-08).",
            body = Vec<SimulationScenario>
        ),
        (
            status = 400,
            description = "Invalid request because the `region` query parameter is empty.",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "Requested pilot region is not supported.",
            body = ErrorResponse
        ),
    )
)]
pub async fn get_simulations(
    Query(query): Query<RegionQuery>,
) -> AppResult<Json<Vec<SimulationScenario>>> {
    let region = resolve_region(query.region.as_deref())?;
    let scenarios = simulation_scenarios(&region)
        .ok_or_else(|| AppError::NotFound(format!("unsupported region: {region}")))?;

    Ok(Json(scenarios))
}

/// Map active hazard polygons onto the region's road graph edges (FR-03).
///
/// Each edge is classified as `HARD_BLOCK` (any intersecting hard hazard wins),
/// `SOFT_PENALTY` (worst intersecting penalty multiplier), or `INFO_ONLY` when clear,
/// with the blocking hazard ids listed for map attribution.
#[utoipa::path(
    get,
    path = "/bff/v1/hazards/edge-blocks",
    tag = "Geohazards & Location",
    params(RegionQuery),
    responses(
        (
            status = 200,
            description = "Per-edge hazard classification (`HARD_BLOCK`/`SOFT_PENALTY`/`INFO_ONLY`) with blocking hazard attribution and summary counts (`Cache-Control: public, max-age=60`).",
            body = EdgeBlockResponse,
            headers(
                ("Cache-Control" = String, description = "HTTP cache policy (`public, max-age=60`).")
            )
        ),
        (
            status = 400,
            description = "Invalid request because the `region` query parameter is empty.",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "Requested pilot region is not supported.",
            body = ErrorResponse
        ),
        (
            status = 429,
            description = "MAGMA upstream rate-limit backoff is active or the daily `/api/v2` quota safety ceiling has been reached.",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying while MAGMA rate-limit backoff is active.")
            )
        ),
        (
            status = 502,
            description = "Upstream MAGMA service error while building the hazard snapshot.",
            body = ErrorResponse
        ),
    )
)]
pub async fn get_edge_blocks(
    State(state): State<AppState>,
    Query(query): Query<RegionQuery>,
) -> AppResult<impl IntoResponse> {
    let region = resolve_region(query.region.as_deref())?;
    let mut snapshot = state.get_or_build_snapshot(&region).await?;

    // Verified volunteer road-block reports become HARD_BLOCK hazards (FR-03); unverified ones
    // stay non-blocking.
    let reports = verified_reports_or_empty(&state, &region).await;
    merge_verified_report_features(&mut snapshot.hazard_polygons, &reports);

    if let Some(zones) = official_krb_zones(&region, &state.config.pack_dir) {
        if let (Some(features), Some(krb_features)) = (
            snapshot
                .hazard_polygons
                .get_mut("features")
                .and_then(serde_json::Value::as_array_mut),
            zones.get("features").and_then(serde_json::Value::as_array),
        ) {
            features.extend(krb_features.iter().cloned());
        }
    }
    let graph = road_graph_for_region_in_dir(&region, &state.config.pack_dir);
    let edges = classify_edges(&graph, &snapshot.hazard_polygons);

    Ok((
        StatusCode::OK,
        [(
            CACHE_CONTROL,
            HeaderValue::from_static(SNAPSHOT_CACHE_CONTROL),
        )],
        Json(EdgeBlockResponse {
            region_id: snapshot.region_id,
            snapshot_id: snapshot.snapshot_id,
            generated_at: snapshot.generated_at,
            summary: summarize(&edges),
            edges,
        }),
    ))
}

// Storage failures degrade to no volunteer hazards, never a 5xx.
async fn verified_reports_or_empty(state: &AppState, region: &str) -> Vec<VolunteerReport> {
    match state.pg.list_reports(region).await {
        Ok(reports) => reports,
        Err(err) => {
            tracing::warn!(
                region_id = %region,
                error = %err,
                "failed to load volunteer reports; continuing without them"
            );
            Vec::new()
        }
    }
}

// Appends verified-report features to the snapshot FeatureCollection in place.
fn merge_verified_report_features(
    hazard_polygons: &mut serde_json::Value,
    reports: &[VolunteerReport],
) {
    // get_mut avoids serde_json IndexMut, which panics on non-object values (corrupt payloads).
    let Some(features) = hazard_polygons
        .get_mut("features")
        .and_then(serde_json::Value::as_array_mut)
    else {
        tracing::warn!(
            "snapshot hazard_polygons has no features array; skipping verified report merge"
        );
        return;
    };
    if let Some(extra) = verified_report_features(reports)["features"].as_array() {
        features.extend(extra.iter().cloned());
    }
}

fn summarize(edges: &[EdgeBlock]) -> EdgeBlockSummary {
    let hard_blocked = edges
        .iter()
        .filter(|e| e.routing_action == RoutingAction::HardBlock)
        .count();
    let soft_penalized = edges
        .iter()
        .filter(|e| e.routing_action == RoutingAction::SoftPenalty)
        .count();
    EdgeBlockSummary {
        hard_blocked,
        soft_penalized,
        clear: edges.len() - hard_blocked - soft_penalized,
    }
}

/// Run a point-in-polygon multi-hazard lookup for a coordinate in Indonesia.
///
/// Validates that the coordinate lies within the Indonesia bounding box (CF-10) before
/// querying MAGMA and preserves strict CF-04 separation between official PVMBG KRB zones
/// (`official_krb`) and provisional modeling advisories (`provisional_advisory`).
#[utoipa::path(
    get,
    path = "/bff/v1/location/check",
    tag = "Geohazards & Location",
    params(LocationQuery),
    responses(
        (
            status = 200,
            description = "Multi-hazard lookup result preserving strict CF-04 separation between official KRB (`official_krb`) and provisional `volcano_advisory` (`provisional_advisory`).",
            body = LocationCheckResponse
        ),
        (
            status = 400,
            description = "Coordinates are outside the Indonesia bounding box (`lat -11.5..=6.5`, `lng 94.5..=141.5`, CF-10).",
            body = ErrorResponse
        ),
        (
            status = 429,
            description = "MAGMA public location endpoint rate limit reached.",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying after MAGMA public location endpoint rate limiting.")
            )
        ),
        (
            status = 502,
            description = "Upstream MAGMA service error during location lookup.",
            body = ErrorResponse
        ),
    )
)]
pub async fn check_location(
    State(state): State<AppState>,
    Query(query): Query<LocationQuery>,
) -> AppResult<Json<LocationCheckResponse>> {
    validate_indonesia_coords(query.lat, query.lng)?;

    let data = state.magma.fetch_my_location(query.lat, query.lng).await?;
    let response = LocationCheckResponse::from_magma(query.lat, query.lng, data);

    Ok(Json(response))
}

fn resolve_region(raw: Option<&str>) -> AppResult<String> {
    match raw {
        None => Ok(DEFAULT_REGION.to_owned()),
        Some(value) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err(AppError::BadRequest(
                    "region query parameter must not be empty".to_owned(),
                ));
            }
            Ok(trimmed.to_ascii_lowercase())
        }
    }
}

fn validate_indonesia_coords(lat: f64, lng: f64) -> AppResult<()> {
    // CF-10: reject coordinates outside Indonesia before invoking upstream public lookup.
    if !is_in_indonesia_bbox(lat, lng) {
        return Err(AppError::BadRequest(format!(
            "coordinates (lat={lat}, lng={lng}) are outside Indonesia bounding box (lat -11.5..=6.5, lng 94.5..=141.5)"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::{
        Router,
        body::{Body, to_bytes},
        routing::get,
    };
    use http::Request;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    #[test]
    fn merge_verified_report_features_survives_non_object_payloads() {
        // Corrupt payloads must warn and return, not panic through serde_json IndexMut.
        for corrupt in [
            serde_json::json!([]),
            serde_json::json!("oops"),
            serde_json::json!(7),
        ] {
            let mut payload = corrupt;
            merge_verified_report_features(&mut payload, &[]);
        }

        let mut missing = serde_json::json!({});
        merge_verified_report_features(&mut missing, &[]);

        let mut valid = serde_json::json!({ "type": "FeatureCollection", "features": [] });
        merge_verified_report_features(&mut valid, &[]);
        assert_eq!(valid["features"].as_array().map(Vec::len), Some(0));
    }

    #[test]
    fn resolve_region_defaults_normalizes_and_rejects_blank() {
        assert_eq!(resolve_region(None).unwrap(), "merapi");
        assert_eq!(resolve_region(Some("semeru")).unwrap(), "semeru");
        assert_eq!(resolve_region(Some("  Merapi  ")).unwrap(), "merapi");

        assert_eq!(
            resolve_region(Some("")).unwrap_err().error_code(),
            "BAD_REQUEST"
        );
        assert_eq!(
            resolve_region(Some("   \t ")).unwrap_err().error_code(),
            "BAD_REQUEST"
        );
    }

    #[test]
    fn validate_indonesia_coords_enforces_cf10_bbox() {
        assert!(validate_indonesia_coords(-7.542, 110.446).is_ok());
        assert!(validate_indonesia_coords(-8.108, 112.92).is_ok());
        assert!(validate_indonesia_coords(-11.5, 94.5).is_ok());
        assert!(validate_indonesia_coords(6.5, 141.5).is_ok());

        for (lat, lng) in [
            (37.77, -122.41),
            (-11.51, 110.446),
            (6.51, 110.446),
            (-7.542, 94.49),
            (-7.542, 141.51),
            (f64::NAN, 110.446),
            (-7.542, f64::INFINITY),
        ] {
            let err = validate_indonesia_coords(lat, lng)
                .expect_err("coordinates outside Indonesia bbox must fail");
            assert_eq!(err.error_code(), "BAD_REQUEST");
            let msg = err.to_string();
            assert!(msg.contains("-11.5..=6.5"));
            assert!(msg.contains("94.5..=141.5"));
        }
    }

    #[tokio::test]
    async fn get_simulations_route_handles_default_region_semeru_and_errors() {
        let app = Router::new().route("/bff/v1/hazards/simulations", get(get_simulations));

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/bff/v1/hazards/simulations")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let scenarios: Vec<SimulationScenario> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(scenarios.len(), 3);
        assert!(
            scenarios
                .iter()
                .all(|s| s.region_id == "merapi" && s.is_simulated)
        );

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/bff/v1/hazards/simulations?region=SEMERU")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let scenarios: Vec<SimulationScenario> = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(scenarios.len(), 3);
        assert!(
            scenarios
                .iter()
                .all(|s| s.region_id == "semeru" && s.is_simulated)
        );

        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/bff/v1/hazards/simulations?region=")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "BAD_REQUEST");

        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/bff/v1/hazards/simulations?region=unknown")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let body: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "NOT_FOUND");
    }
}
