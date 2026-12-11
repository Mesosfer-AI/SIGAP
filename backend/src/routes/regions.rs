use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use http::header::{CACHE_CONTROL, HeaderValue};

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::snapshot::{build_region_pack_manifest, supported_regions};
use crate::models::magma::AreaItem;
use crate::models::region::{RegionDefinition, RegionPackManifest};

const DEFAULT_REGION_PACK_DIR: &str = "./data/packs";
const PACK_CACHE_CONTROL: &str = "public, max-age=300";

/// List supported offline pilot regions.
///
/// Returns metadata and offline pack sizing for the supported volcanic evacuation
/// pilot regions (`merapi` and `semeru`).
#[utoipa::path(
    get,
    path = "/bff/v1/regions",
    tag = "Offline Region Packs",
    responses(
        (status = 200, description = "Supported pilot evacuation regions (Merapi and Semeru)", body = Vec<RegionDefinition>)
    )
)]
pub async fn list_regions() -> Json<Vec<RegionDefinition>> {
    Json(supported_regions())
}

/// Fetch offline region pack manifest.
///
/// Returns curated evacuation shelters, sample OSM road graph data, and local PMTiles
/// availability for a pilot region. Responses include `Cache-Control: public, max-age=300`.
#[utoipa::path(
    get,
    path = "/bff/v1/regions/{id}/pack",
    tag = "Offline Region Packs",
    params(
        ("id" = String, Path, description = "Pilot region identifier (`merapi` or `semeru`)", example = "merapi")
    ),
    responses(
        (
            status = 200,
            description = "Offline region pack manifest with shelters, sample OSM road graph, and PMTiles availability",
            body = RegionPackManifest,
            headers(
                ("Cache-Control" = String, description = "HTTP cache directive (`public, max-age=300`)")
            )
        ),
        (status = 404, description = "Unsupported region ID", body = ErrorResponse)
    )
)]
pub async fn get_region_pack(Path(id): Path<String>) -> AppResult<impl IntoResponse> {
    build_pack_response(&id, std::path::Path::new(DEFAULT_REGION_PACK_DIR))
}

/// List Indonesian provinces.
///
/// Returns administrative province entries sourced from MAGMA Indonesia Open API v2.
#[utoipa::path(
    get,
    path = "/bff/v1/areas/provinces",
    tag = "Administrative Areas",
    responses(
        (status = 200, description = "List of Indonesian provinces", body = Vec<AreaItem>),
        (
            status = 429,
            description = "Upstream MAGMA rate limit exceeded or backoff active",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying")
            )
        ),
        (status = 502, description = "Upstream MAGMA service error", body = ErrorResponse)
    )
)]
pub async fn list_provinces(State(state): State<AppState>) -> AppResult<Json<Vec<AreaItem>>> {
    let provinces = state.magma.fetch_provinces().await?;
    Ok(Json(provinces))
}

/// List regencies and cities within a province.
///
/// Validates `province_id` as a non-empty ASCII alphanumeric code before querying MAGMA.
#[utoipa::path(
    get,
    path = "/bff/v1/areas/provinces/{province_id}/cities",
    tag = "Administrative Areas",
    params(
        ("province_id" = String, Path, description = "ASCII alphanumeric Indonesian province code (e.g. 11, 33, 34, 35)", example = "11")
    ),
    responses(
        (status = 200, description = "List of regencies and cities in the requested province", body = Vec<AreaItem>),
        (status = 400, description = "Invalid non-alphanumeric province_id", body = ErrorResponse),
        (
            status = 429,
            description = "Upstream MAGMA rate limit exceeded or backoff active",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying")
            )
        ),
        (status = 502, description = "Upstream MAGMA service error", body = ErrorResponse)
    )
)]
pub async fn list_cities(
    State(state): State<AppState>,
    Path(province_id): Path<String>,
) -> AppResult<Json<Vec<AreaItem>>> {
    let province_id = validate_province_id(&province_id)?;
    let cities = state.magma.fetch_cities(province_id).await?;
    Ok(Json(cities))
}

fn build_pack_response(id: &str, pack_dir: &std::path::Path) -> AppResult<Response> {
    let manifest = build_region_pack_manifest(id, pack_dir)
        .ok_or_else(|| AppError::NotFound(format!("unsupported region_id: {id}")))?;

    let mut response = Json(manifest).into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(PACK_CACHE_CONTROL));

    Ok(response)
}

fn validate_province_id(province_id: &str) -> AppResult<&str> {
    if province_id.is_empty() || !province_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(AppError::BadRequest(
            "province_id must be a non-empty ASCII alphanumeric value".to_owned(),
        ));
    }
    Ok(province_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use http::{StatusCode, header::CONTENT_TYPE};
    use uuid::Uuid;

    use crate::models::region::RegionPackManifest;

    #[tokio::test]
    async fn list_regions_returns_supported_regions() {
        let Json(regions) = list_regions().await;
        let ids: Vec<&str> = regions.iter().map(|r| r.region_id.as_str()).collect();

        assert_eq!(ids, vec!["merapi", "semeru"]);
    }

    #[tokio::test]
    async fn build_pack_response_sets_cache_control_and_serializes_manifest() {
        let missing_dir = std::env::temp_dir().join(format!("sigap-missing-{}", Uuid::new_v4()));
        let response = build_pack_response("Merapi", &missing_dir)
            .expect("merapi pack should resolve case-insensitively");

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=300")
        );
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );

        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body should be readable");
        let manifest: RegionPackManifest =
            serde_json::from_slice(&bytes).expect("body should be valid RegionPackManifest");

        assert_eq!(manifest.region_id, "merapi");
        assert_eq!(manifest.pmtiles_url, "/packs/merapi.pmtiles");
        assert!(!manifest.pmtiles_available_locally);
        assert!(!manifest.shelters.is_empty());
    }

    #[tokio::test]
    async fn build_pack_response_detects_local_pmtiles_file() {
        let temp_dir = std::env::temp_dir().join(format!("sigap-packs-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).expect("temp pack dir should be created");
        std::fs::write(temp_dir.join("semeru.pmtiles"), b"pmtiles-stub")
            .expect("pmtiles stub should be written");

        let result = build_pack_response("semeru", &temp_dir);
        let _ = std::fs::remove_dir_all(&temp_dir);

        let response = result.expect("semeru pack should build");
        assert_eq!(
            response
                .headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=300")
        );

        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("response body should be readable");
        let manifest: RegionPackManifest =
            serde_json::from_slice(&bytes).expect("body should be valid RegionPackManifest");

        assert_eq!(manifest.region_id, "semeru");
        assert!(manifest.pmtiles_available_locally);
    }

    #[test]
    fn build_pack_response_returns_not_found_for_unknown_region() {
        let err = build_pack_response("bromo", std::path::Path::new("./nonexistent"))
            .expect_err("unknown region should fail");

        assert!(matches!(err, AppError::NotFound(_)));
        assert_eq!(err.status_code(), StatusCode::NOT_FOUND);
        assert_eq!(err.error_code(), "NOT_FOUND");
    }

    #[test]
    fn validate_province_id_accepts_alphanumeric_and_rejects_invalid_values() {
        for valid in ["32", "34", "35", "DIY", "ID33"] {
            assert_eq!(validate_province_id(valid).expect("valid id"), valid);
        }

        for invalid in [
            "",
            "   ",
            " 32",
            "32 ",
            "32-1",
            "32_1",
            "../32",
            "32/cities",
            "32é",
        ] {
            let err = validate_province_id(invalid).expect_err("invalid id should be rejected");
            assert!(matches!(err, AppError::BadRequest(_)));
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(err.error_code(), "BAD_REQUEST");
        }
    }
}
