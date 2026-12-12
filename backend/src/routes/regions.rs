use std::io::{ErrorKind, SeekFrom};

use axum::{
    Json,
    body::Body,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use http::{
    HeaderMap, StatusCode,
    header::{
        ACCEPT_RANGES, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, HeaderValue,
        RANGE,
    },
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::snapshot::{
    build_region_pack_manifest, find_region_in_dir, supported_regions_in_dir,
};
use crate::models::magma::AreaItem;
use crate::models::region::{RegionDefinition, RegionPackManifest};

const PACK_CACHE_CONTROL: &str = "public, max-age=300";
const PACK_ASSET_CACHE_CONTROL: &str = "public, max-age=86400";
const PMTILES_CONTENT_TYPE: &str = "application/vnd.pmtiles";
const MAX_FULL_PACK_BYTES: u64 = 256 * 1024 * 1024;

#[allow(dead_code)]
#[derive(utoipa::ToSchema)]
#[schema(value_type = String, format = Binary)]
struct PackArchiveBytes(Vec<u8>);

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
pub async fn list_regions(State(state): State<AppState>) -> Json<Vec<RegionDefinition>> {
    let mut regions = supported_regions_in_dir(&state.config.pack_dir);
    for region in &mut regions {
        region.shelters_count = 0;
    }
    Json(regions)
}

/// Fetch offline region pack manifest.
///
/// Returns OSM road graph data, official hazard zones, and local PMTiles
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
        (status = 404, description = "Unsupported region ID", body = ErrorResponse),
        (status = 503, description = "Production road graph is unavailable", body = ErrorResponse)
    )
)]
pub async fn get_region_pack(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> AppResult<impl IntoResponse> {
    build_pack_response(&id, &state.config.pack_dir)
}

/// Download a local region PMTiles archive with RFC 9110 byte-range support.
///
/// Serves only allowlisted lowercase pilot region archives (`merapi.pmtiles`, `semeru.pmtiles`)
/// from the configured region pack directory. Supports full `200 OK` downloads, `HEAD` metadata
/// checks, and single RFC 9110 byte-range `206 Partial Content` requests for PMTiles tile lookups.
#[utoipa::path(
    get,
    path = "/packs/{file}",
    tag = "Offline Region Packs",
    params(
        ("file" = String, Path, description = "Allowlisted lowercase pilot region archive filename (`merapi.pmtiles` or `semeru.pmtiles`)", example = "merapi.pmtiles")
    ),
    responses(
        (
            status = 200,
            description = "Full PMTiles binary archive",
            content_type = "application/vnd.pmtiles",
            body = inline(PackArchiveBytes),
            headers(
                ("Accept-Ranges" = String, description = "Supported byte range unit (`bytes`)"),
                ("Cache-Control" = String, description = "HTTP cache directive (`public, max-age=86400`)"),
                ("Content-Length" = u64, description = "Total archive size in bytes")
            )
        ),
        (
            status = 206,
            description = "Partial PMTiles byte range satisfying an RFC 9110 `Range: bytes=...` request",
            content_type = "application/vnd.pmtiles",
            body = inline(PackArchiveBytes),
            headers(
                ("Accept-Ranges" = String, description = "Supported byte range unit (`bytes`)"),
                ("Cache-Control" = String, description = "HTTP cache directive (`public, max-age=86400`)"),
                ("Content-Range" = String, description = "Inclusive byte range returned (`bytes start-end/total`)"),
                ("Content-Length" = u64, description = "Returned byte range length")
            )
        ),
        (
            status = 404,
            description = "Unknown, disallowed, or unprovisioned region PMTiles archive",
            body = ErrorResponse
        ),
        (
            status = 416,
            description = "Requested byte range cannot be satisfied",
            headers(
                ("Content-Range" = String, description = "Unsatisfiable range marker (`bytes */total`)")
            )
        )
    )
)]
pub async fn serve_pack_asset(
    State(state): State<AppState>,
    Path(file): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let region_id = resolve_pack_region_id(&file, &state.config.pack_dir)?;
    let asset_path = state.config.pack_dir.join(format!("{region_id}.pmtiles"));

    let mut file = match tokio::fs::File::open(&asset_path).await {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err(AppError::NotFound(format!(
                "pack asset not provisioned: {region_id}.pmtiles"
            )));
        }
        Err(err) => {
            return Err(AppError::Internal(format!(
                "failed to open pack asset {region_id}.pmtiles: {err}"
            )));
        }
    };

    let meta = file.metadata().await.map_err(|err| {
        AppError::Internal(format!(
            "failed to stat pack asset {region_id}.pmtiles: {err}"
        ))
    })?;
    if !meta.is_file() {
        return Err(AppError::NotFound(format!(
            "pack asset not provisioned: {region_id}.pmtiles"
        )));
    }
    let total = meta.len();

    let mut range_headers = headers.get_all(RANGE).iter();
    if let Some(first_range) = range_headers.next() {
        if range_headers.next().is_some() {
            return range_not_satisfiable_response(total);
        }
        let Some((start, end)) = first_range
            .to_str()
            .ok()
            .and_then(|raw| parse_byte_range(raw, total))
        else {
            return range_not_satisfiable_response(total);
        };

        let len = end - start + 1;
        if len > MAX_FULL_PACK_BYTES {
            return Err(AppError::Internal(
                "requested pack byte range exceeds maximum response size".to_owned(),
            ));
        }

        file.seek(SeekFrom::Start(start))
            .await
            .map_err(|err| AppError::Internal(format!("failed to seek pack asset: {err}")))?;
        let mut buf = vec![0u8; len as usize];
        file.read_exact(&mut buf)
            .await
            .map_err(|err| AppError::Internal(format!("failed to read pack range: {err}")))?;

        let content_range = HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
            .map_err(|err| AppError::Internal(format!("invalid Content-Range header: {err}")))?;
        let content_length = HeaderValue::from_str(&len.to_string())
            .map_err(|err| AppError::Internal(format!("invalid Content-Length header: {err}")))?;

        return Ok((
            StatusCode::PARTIAL_CONTENT,
            [
                (CONTENT_TYPE, HeaderValue::from_static(PMTILES_CONTENT_TYPE)),
                (ACCEPT_RANGES, HeaderValue::from_static("bytes")),
                (
                    CACHE_CONTROL,
                    HeaderValue::from_static(PACK_ASSET_CACHE_CONTROL),
                ),
                (CONTENT_RANGE, content_range),
                (CONTENT_LENGTH, content_length),
            ],
            Body::from(buf),
        )
            .into_response());
    }

    if total > MAX_FULL_PACK_BYTES {
        return Err(AppError::Internal(
            "pack asset exceeds maximum full-download size; use Range requests".to_owned(),
        ));
    }

    let mut buf = Vec::with_capacity(total as usize);
    file.read_to_end(&mut buf)
        .await
        .map_err(|err| AppError::Internal(format!("failed to read pack asset: {err}")))?;
    let content_length = HeaderValue::from_str(&buf.len().to_string())
        .map_err(|err| AppError::Internal(format!("invalid Content-Length header: {err}")))?;

    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, HeaderValue::from_static(PMTILES_CONTENT_TYPE)),
            (ACCEPT_RANGES, HeaderValue::from_static("bytes")),
            (
                CACHE_CONTROL,
                HeaderValue::from_static(PACK_ASSET_CACHE_CONTROL),
            ),
            (CONTENT_LENGTH, content_length),
        ],
        Body::from(buf),
    )
        .into_response())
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
    let provinces = crate::magma::client::with_fresh_magma(state.magma.fetch_provinces()).await?;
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
    let cities =
        crate::magma::client::with_fresh_magma(state.magma.fetch_cities(province_id)).await?;
    Ok(Json(cities))
}

fn build_pack_response(id: &str, pack_dir: &std::path::Path) -> AppResult<Response> {
    let manifest = build_region_pack_manifest(id, pack_dir)
        .ok_or_else(|| AppError::NotFound(format!("unsupported region_id: {id}")))?;

    if !manifest.graph_available_locally {
        return Err(AppError::ServiceUnavailable(format!(
            "road graph unavailable for {}",
            manifest.region_id
        )));
    }

    let mut response = Json(manifest).into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(PACK_CACHE_CONTROL));

    Ok(response)
}

fn resolve_pack_region_id(file: &str, pack_dir: &std::path::Path) -> AppResult<String> {
    let Some(stem) = file.strip_suffix(".pmtiles") else {
        return Err(AppError::NotFound(format!("pack asset not found: {file}")));
    };
    if stem.is_empty()
        || !stem
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        return Err(AppError::NotFound(format!("pack asset not found: {file}")));
    }
    let Some(region) = find_region_in_dir(stem, pack_dir) else {
        return Err(AppError::NotFound(format!("pack asset not found: {file}")));
    };
    if region.region_id != stem {
        return Err(AppError::NotFound(format!("pack asset not found: {file}")));
    }
    Ok(region.region_id)
}

fn parse_digits(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u64>().ok()
}

fn parse_byte_range(raw: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = raw.trim().strip_prefix("bytes=")?.trim();
    if spec.is_empty() || spec.contains(',') {
        return None;
    }
    let (start_str, end_str) = spec.split_once('-')?;

    match (start_str.is_empty(), end_str.is_empty()) {
        (true, false) => {
            let suffix = parse_digits(end_str)?;
            if suffix == 0 {
                return None;
            }
            let len = suffix.min(total);
            Some((total - len, total - 1))
        }
        (false, true) => {
            let start = parse_digits(start_str)?;
            if start >= total {
                return None;
            }
            Some((start, total - 1))
        }
        (false, false) => {
            let start = parse_digits(start_str)?;
            let end = parse_digits(end_str)?;
            if start > end || start >= total {
                return None;
            }
            Some((start, end.min(total - 1)))
        }
        (true, true) => None,
    }
}

fn range_not_satisfiable_response(total: u64) -> AppResult<Response> {
    let content_range = HeaderValue::from_str(&format!("bytes */{total}"))
        .map_err(|err| AppError::Internal(format!("invalid Content-Range header: {err}")))?;
    Ok((
        StatusCode::RANGE_NOT_SATISFIABLE,
        [
            (ACCEPT_RANGES, HeaderValue::from_static("bytes")),
            (CONTENT_RANGE, content_range),
        ],
        Body::empty(),
    )
        .into_response())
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
    use uuid::Uuid;

    use crate::config::AppConfig;
    use crate::models::region::RegionPackManifest;

    fn test_state_with_pack_dir(pack_dir: std::path::PathBuf) -> AppState {
        let mut cfg = AppConfig::default_for_tests();
        cfg.pack_dir = pack_dir;
        AppState::for_tests(cfg).expect("test AppState")
    }

    #[tokio::test]
    async fn list_regions_returns_supported_regions() {
        let state = AppState::for_tests(AppConfig::default_for_tests()).expect("test AppState");
        let Json(regions) = list_regions(State(state)).await;
        let ids: Vec<&str> = regions.iter().map(|r| r.region_id.as_str()).collect();

        assert_eq!(ids, vec!["merapi", "semeru"]);
        assert!(regions.iter().all(|r| r.shelters_count == 0));
    }

    #[test]
    #[ignore = "requires SIGAP_BUNDLED_GRAPH_DIR with unpacked Docker assets"]
    fn bundled_graphs_support_empty_mount_and_respect_overrides() {
        let dir = std::env::temp_dir().join(format!("sigap-empty-{}", Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        for id in ["merapi", "semeru"] {
            let region = supported_regions_in_dir(&dir)
                .into_iter()
                .find(|r| r.region_id == id)
                .unwrap();
            assert!(region.graph_bytes > 0);
            assert_eq!(region.pmtiles_bytes, 0);
            assert_eq!(
                build_pack_response(id, &dir).unwrap().status(),
                StatusCode::OK
            );
            let path = dir.join(format!("{id}.graph.json"));
            std::fs::write(&path, b"{}").unwrap();
            assert_eq!(
                build_pack_response(id, &dir).unwrap_err().status_code(),
                StatusCode::SERVICE_UNAVAILABLE
            );
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn missing_graph_returns_service_unavailable() {
        let missing_dir = std::env::temp_dir().join(format!("sigap-missing-{}", Uuid::new_v4()));
        let error = build_pack_response("Merapi", &missing_dir).expect_err("missing graph");
        assert_eq!(error.status_code(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn build_pack_response_detects_local_pmtiles_file() {
        let temp_dir = std::env::temp_dir().join(format!("sigap-packs-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).expect("temp pack dir should be created");
        std::fs::write(temp_dir.join("semeru.pmtiles"), b"pmtiles-stub")
            .expect("pmtiles stub should be written");

        std::fs::write(
            temp_dir.join("semeru.graph.json"),
            r#"{"region_id":"semeru","nodes":[{"id":1},{"id":2}],"edges":[{"id":"a","from":1,"to":2}]}"#,
        ).expect("write graph fixture");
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

    #[tokio::test]
    async fn production_pack_requires_disk_graph() {
        let pack_dir = std::env::temp_dir().join(format!("sigap-packs-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&pack_dir).expect("create production pack fixture");

        let missing = build_pack_response("merapi", &pack_dir)
            .expect_err("missing graph should block production packs");
        assert_eq!(missing.status_code(), StatusCode::SERVICE_UNAVAILABLE);

        let graph_path = pack_dir.join("merapi.graph.json");
        std::fs::write(
            &graph_path,
            r#"{"region_id":"merapi","nodes":[],"edges":[]}"#,
        )
        .expect("write empty graph");
        let empty = build_pack_response("merapi", &pack_dir)
            .expect_err("empty graph should block production packs");
        assert_eq!(empty.status_code(), StatusCode::SERVICE_UNAVAILABLE);

        std::fs::write(
            &graph_path,
            r#"{"region_id":"semeru","nodes":[{"id":1},{"id":2}],"edges":[{"id":"a","from":1,"to":2}]}"#,
        )
        .expect("write wrong-region graph");
        let wrong_region = build_pack_response("merapi", &pack_dir)
            .expect_err("wrong-region graph should block production packs");
        assert_eq!(wrong_region.status_code(), StatusCode::SERVICE_UNAVAILABLE);

        std::fs::write(
            &graph_path,
            r#"{"region_id":"merapi","nodes":[{"id":1},{"id":2}],"edges":[{"id":"a","from":1,"to":2}]}"#,
        )
        .expect("write production graph fixture");
        let result = build_pack_response("merapi", &pack_dir);
        let _ = std::fs::remove_dir_all(&pack_dir);
        let response = result.expect("production pack should accept disk graph");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read production pack");
        let manifest: RegionPackManifest =
            serde_json::from_slice(&bytes).expect("deserialize production pack");
        assert!(manifest.graph_available_locally);
        assert!(manifest.shelters.is_empty());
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

    #[test]
    fn parse_byte_range_implements_rfc9110_single_range_rules() {
        assert_eq!(parse_byte_range("bytes=0-6", 16), Some((0, 6)));
        assert_eq!(parse_byte_range("bytes=0-0", 16), Some((0, 0)));
        assert_eq!(parse_byte_range("bytes=10-999", 16), Some((10, 15)));
        assert_eq!(parse_byte_range("bytes=12-", 16), Some((12, 15)));
        assert_eq!(parse_byte_range("bytes=-4", 16), Some((12, 15)));
        assert_eq!(parse_byte_range("bytes=-40", 16), Some((0, 15)));

        for invalid in ["bytes=0-0", "bytes=-1", "bytes=0-"] {
            assert_eq!(
                parse_byte_range(invalid, 0),
                None,
                "empty file must reject range {invalid}"
            );
        }

        for invalid in [
            "bytes=0-1,2-3",
            "items=0-6",
            "BYTES=0-6",
            "bytes=8-4",
            "bytes=16-20",
            "bytes=16-",
            "bytes=-0",
            "bytes=-",
            "bytes=0-1-2",
            "bytes=+0-4",
            "bytes=abc-def",
        ] {
            assert_eq!(
                parse_byte_range(invalid, 16),
                None,
                "range {invalid} must be rejected"
            );
        }
    }

    #[tokio::test]
    async fn serve_pack_asset_handles_full_range_unsatisfiable_and_allowlist() {
        let temp_dir = std::env::temp_dir().join(format!("sigap-pack-asset-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).expect("create temp pack dir");
        let payload = b"PMTiles\x030123456789abcdef";
        std::fs::write(temp_dir.join("merapi.pmtiles"), payload).expect("write synthetic pmtiles");

        let state = test_state_with_pack_dir(temp_dir.clone());

        let full = serve_pack_asset(
            State(state.clone()),
            Path("merapi.pmtiles".to_owned()),
            HeaderMap::new(),
        )
        .await
        .expect("full download");
        assert_eq!(full.status(), StatusCode::OK);
        assert_eq!(
            full.headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(PMTILES_CONTENT_TYPE)
        );
        assert_eq!(
            full.headers()
                .get(ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok()),
            Some("bytes")
        );
        assert_eq!(
            full.headers()
                .get(CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some(PACK_ASSET_CACHE_CONTROL)
        );
        assert_eq!(
            full.headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()),
            Some(payload.len().to_string().as_str())
        );
        let full_body = to_bytes(full.into_body(), usize::MAX)
            .await
            .expect("full body");
        assert_eq!(full_body.as_ref(), payload);

        let mut range_headers = HeaderMap::new();
        range_headers.insert(RANGE, HeaderValue::from_static("bytes=0-6"));
        let partial = serve_pack_asset(
            State(state.clone()),
            Path("merapi.pmtiles".to_owned()),
            range_headers,
        )
        .await
        .expect("partial download");
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            partial
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok()),
            Some(format!("bytes 0-6/{}", payload.len()).as_str())
        );
        assert_eq!(
            partial
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok()),
            Some("7")
        );
        let partial_body = to_bytes(partial.into_body(), usize::MAX)
            .await
            .expect("partial body");
        assert_eq!(partial_body.as_ref(), b"PMTiles");

        let mut suffix_headers = HeaderMap::new();
        suffix_headers.insert(RANGE, HeaderValue::from_static("bytes=-4"));
        let suffix = serve_pack_asset(
            State(state.clone()),
            Path("merapi.pmtiles".to_owned()),
            suffix_headers,
        )
        .await
        .expect("suffix download");
        assert_eq!(suffix.status(), StatusCode::PARTIAL_CONTENT);
        let suffix_body = to_bytes(suffix.into_body(), usize::MAX)
            .await
            .expect("suffix body");
        assert_eq!(suffix_body.as_ref(), b"cdef");

        let mut bad_range_headers = HeaderMap::new();
        bad_range_headers.insert(RANGE, HeaderValue::from_static("bytes=999-1000"));
        let unsatisfiable = serve_pack_asset(
            State(state.clone()),
            Path("merapi.pmtiles".to_owned()),
            bad_range_headers,
        )
        .await
        .expect("416 response");
        assert_eq!(unsatisfiable.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            unsatisfiable
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok()),
            Some(format!("bytes */{}", payload.len()).as_str())
        );
        let empty_body = to_bytes(unsatisfiable.into_body(), usize::MAX)
            .await
            .expect("empty body");
        assert!(empty_body.is_empty());

        for disallowed in [
            "unknown.pmtiles",
            "MERAPI.pmtiles",
            "merapi.json",
            "../Cargo.toml",
            "..\\Cargo.toml",
            "semeru.pmtiles",
        ] {
            let err = serve_pack_asset(
                State(state.clone()),
                Path(disallowed.to_owned()),
                HeaderMap::new(),
            )
            .await
            .expect_err("disallowed or missing pack asset must return 404");
            assert_eq!(
                err.status_code(),
                StatusCode::NOT_FOUND,
                "expected 404 for {disallowed}"
            );
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
