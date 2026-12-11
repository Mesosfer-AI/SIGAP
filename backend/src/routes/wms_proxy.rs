use std::collections::HashMap;

use axum::{
    extract::{Query, State},
    response::IntoResponse,
};
use http::{
    StatusCode,
    header::{self, HeaderName, HeaderValue},
};

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;

const DEFAULT_TILE_DIMENSION: u32 = 256;
const MIN_TILE_DIMENSION: u32 = 64;
const MAX_TILE_DIMENSION: u32 = 1024;
const MAX_LAYERS_LEN: usize = 256;
const MAX_STYLES_LEN: usize = 256;
const MAX_SRS_LEN: usize = 64;
const DEFAULT_SRS: &str = "EPSG:3857";
const WMS_CACHE_CONTROL: &str = "public, max-age=3600";
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Query parameters for the PVMBG GeoServer WMS map tile proxy.
#[derive(Debug, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct WmsQueryParams {
    /// Comma-separated GeoServer layer names (max 256 bytes).
    #[param(example = "stakeholder_pvmbg:Jabar_Zonasi")]
    pub layers: String,
    /// Tile-grid-aligned bounding box `minx,miny,maxx,maxy` (`minx < maxx`, `miny < maxy`).
    #[param(example = "11892990,-724011,11893601,-723400")]
    pub bbox: String,
    /// Optional WMS styles parameter; always forwarded (empty `styles=` when omitted per CF-05).
    #[param(example = "")]
    pub styles: Option<String>,
    /// Tile width in pixels (`64..=1024`, default `256`).
    #[param(minimum = 64, maximum = 1024, example = 256)]
    pub width: Option<u32>,
    /// Tile height in pixels (`64..=1024`, default `256`).
    #[param(minimum = 64, maximum = 1024, example = 256)]
    pub height: Option<u32>,
    /// Spatial reference system in `AUTHORITY:CODE` format (default `EPSG:3857`).
    #[param(example = "EPSG:3857")]
    pub srs: Option<String>,
}

#[allow(dead_code)]
#[derive(utoipa::ToSchema)]
#[schema(value_type = String, format = Binary)]
struct PngTileBytes(Vec<u8>);

/// Proxy a GeoWebCache-aligned PVMBG WMS PNG map tile.
///
/// Validates query parameters and applies CF-05 GeoWebCache canonicalization before
/// forwarding to upstream PVMBG GeoServer: enforces `service=WMS`, `request=GetMap`,
/// `version=1.1.1`, `tiled=true`, `format=image/png`, `transparent=true`, and always
/// emits `styles=` (empty when omitted). Validates the 8-byte PNG magic header so
/// upstream HTTP 200 XML `<ServiceExceptionReport>` payloads return `502 Bad Gateway`.
#[utoipa::path(
    get,
    path = "/bff/v1/wms",
    tag = "WMS Map Tiles",
    params(WmsQueryParams),
    responses(
        (
            status = 200,
            description = "GeoWebCache-aligned PNG raster map tile",
            content_type = "image/png",
            body = inline(PngTileBytes),
            headers(
                ("Cache-Control" = String, description = "HTTP cache directive (`public, max-age=3600`)")
            )
        ),
        (
            status = 400,
            description = "Invalid or missing WMS parameters",
            body = ErrorResponse
        ),
        (
            status = 404,
            description = "Upstream PVMBG WMS tile or layer not found",
            body = ErrorResponse
        ),
        (
            status = 429,
            description = "Upstream PVMBG WMS rate limit exceeded",
            body = ErrorResponse,
            headers(
                ("Retry-After" = u64, description = "Seconds to wait before retrying")
            )
        ),
        (
            status = 502,
            description = "Upstream PVMBG WMS error or non-PNG payload",
            body = ErrorResponse
        )
    )
)]
pub async fn proxy_wms(
    State(state): State<AppState>,
    Query(params): Query<HashMap<String, String>>,
) -> AppResult<impl IntoResponse> {
    let canonical_params = build_canonical_wms_params(&params)?;
    let bytes = state.magma.fetch_wms_tile(&canonical_params).await?;

    png_tile_response(bytes)
}

// CF-05: enforce GeoWebCache-compliant WMS 1.1.1 parameters, always emitting `styles=`.
pub fn build_canonical_wms_params(
    params: &HashMap<String, String>,
) -> AppResult<Vec<(String, String)>> {
    let layers = validate_layers(get_param(params, "layers")?)?;
    let bbox = validate_bbox(get_param(params, "bbox")?)?;
    let styles = parse_styles(get_param(params, "styles")?)?;
    let width = parse_dimension(get_param(params, "width")?, "width")?;
    let height = parse_dimension(get_param(params, "height")?, "height")?;
    let srs = parse_srs(get_param(params, "srs")?)?;

    let mut canonical = vec![
        ("bbox".to_owned(), bbox),
        ("format".to_owned(), "image/png".to_owned()),
        ("height".to_owned(), height),
        ("layers".to_owned(), layers),
        ("request".to_owned(), "GetMap".to_owned()),
        ("service".to_owned(), "WMS".to_owned()),
        ("srs".to_owned(), srs),
        ("styles".to_owned(), styles),
        ("tiled".to_owned(), "true".to_owned()),
        ("transparent".to_owned(), "true".to_owned()),
        ("version".to_owned(), "1.1.1".to_owned()),
        ("width".to_owned(), width),
    ];
    canonical.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(canonical)
}

type PngTileResponse = (StatusCode, [(HeaderName, HeaderValue); 2], Vec<u8>);

fn png_tile_response(bytes: Vec<u8>) -> AppResult<PngTileResponse> {
    // GeoServer WMS 1.1.1 returns HTTP 200 XML <ServiceExceptionReport> on tile errors.
    if !bytes.starts_with(PNG_MAGIC) {
        return Err(AppError::Upstream(
            "MAGMA WMS returned a non-PNG response payload".to_owned(),
        ));
    }

    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, HeaderValue::from_static("image/png")),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static(WMS_CACHE_CONTROL),
            ),
        ],
        bytes,
    ))
}

fn get_param<'a>(params: &'a HashMap<String, String>, key: &str) -> AppResult<Option<&'a str>> {
    let mut matched: Option<&'a str> = None;

    for (k, v) in params {
        if !k.eq_ignore_ascii_case(key) {
            continue;
        }
        match matched {
            None => matched = Some(v.as_str()),
            Some(prev) if prev == v.as_str() => {}
            Some(_) => {
                return Err(AppError::BadRequest(format!(
                    "conflicting duplicate query parameter: {key}"
                )));
            }
        }
    }

    Ok(matched)
}

fn validate_layers(raw: Option<&str>) -> AppResult<String> {
    let Some(raw) = raw else {
        return Err(AppError::BadRequest(
            "missing required query parameter: layers".to_owned(),
        ));
    };
    if raw.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "query parameter 'layers' contains invalid characters".to_owned(),
        ));
    }

    let layers = raw.trim();
    if layers.is_empty() {
        return Err(AppError::BadRequest(
            "missing required query parameter: layers".to_owned(),
        ));
    }
    if layers.len() > MAX_LAYERS_LEN {
        return Err(AppError::BadRequest(format!(
            "query parameter 'layers' exceeds maximum length of {MAX_LAYERS_LEN} bytes"
        )));
    }

    for segment in layers.split(',') {
        if segment.is_empty()
            || !segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
        {
            return Err(AppError::BadRequest(
                "query parameter 'layers' contains invalid layer name characters".to_owned(),
            ));
        }
    }

    Ok(layers.to_owned())
}

fn validate_bbox(raw: Option<&str>) -> AppResult<String> {
    let Some(raw) = raw else {
        return Err(AppError::BadRequest(
            "missing required query parameter: bbox".to_owned(),
        ));
    };
    if raw.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "query parameter 'bbox' contains invalid characters".to_owned(),
        ));
    }

    let bbox = raw.trim();
    if bbox.is_empty() {
        return Err(AppError::BadRequest(
            "missing required query parameter: bbox".to_owned(),
        ));
    }

    let raw_parts: Vec<&str> = bbox.split(',').collect();
    if raw_parts.len() != 4 {
        return Err(AppError::BadRequest(
            "query parameter 'bbox' must contain 4 comma-separated finite numbers".to_owned(),
        ));
    }

    let mut parts = Vec::with_capacity(4);
    let mut coords = [0.0_f64; 4];
    for (idx, segment) in raw_parts.into_iter().enumerate() {
        let trimmed = segment.trim();
        let value = trimmed.parse::<f64>().map_err(|_| {
            AppError::BadRequest(
                "query parameter 'bbox' must contain 4 comma-separated finite numbers".to_owned(),
            )
        })?;
        if !value.is_finite() {
            return Err(AppError::BadRequest(
                "query parameter 'bbox' must contain 4 comma-separated finite numbers".to_owned(),
            ));
        }
        coords[idx] = value;
        parts.push(trimmed);
    }

    let [minx, miny, maxx, maxy] = coords;
    if !(minx < maxx && miny < maxy) {
        return Err(AppError::BadRequest(
            "query parameter 'bbox' must satisfy minx < maxx and miny < maxy".to_owned(),
        ));
    }

    Ok(parts.join(","))
}

fn parse_styles(raw: Option<&str>) -> AppResult<String> {
    let Some(raw) = raw else {
        return Ok(String::new());
    };
    if raw.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "query parameter 'styles' contains invalid characters".to_owned(),
        ));
    }

    let styles = raw.trim();
    if styles.is_empty() {
        return Ok(String::new());
    }
    if styles.len() > MAX_STYLES_LEN {
        return Err(AppError::BadRequest(format!(
            "query parameter 'styles' exceeds maximum length of {MAX_STYLES_LEN} bytes"
        )));
    }
    if !styles
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.' | ','))
    {
        return Err(AppError::BadRequest(
            "query parameter 'styles' contains invalid characters".to_owned(),
        ));
    }

    Ok(styles.to_owned())
}

fn parse_dimension(raw: Option<&str>, name: &str) -> AppResult<String> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_TILE_DIMENSION.to_string());
    };
    if raw.chars().any(char::is_control) {
        return Err(AppError::BadRequest(format!(
            "query parameter '{name}' contains invalid characters"
        )));
    }

    let value = raw.trim().parse::<u32>().map_err(|_| {
        AppError::BadRequest(format!(
            "query parameter '{name}' must be an integer between {MIN_TILE_DIMENSION} and {MAX_TILE_DIMENSION}"
        ))
    })?;

    if !(MIN_TILE_DIMENSION..=MAX_TILE_DIMENSION).contains(&value) {
        return Err(AppError::BadRequest(format!(
            "query parameter '{name}' must be between {MIN_TILE_DIMENSION} and {MAX_TILE_DIMENSION}"
        )));
    }

    Ok(value.to_string())
}

fn parse_srs(raw: Option<&str>) -> AppResult<String> {
    let Some(raw) = raw else {
        return Ok(DEFAULT_SRS.to_owned());
    };
    if raw.chars().any(char::is_control) {
        return Err(AppError::BadRequest(
            "query parameter 'srs' contains invalid characters".to_owned(),
        ));
    }

    let srs = raw.trim();
    if srs.is_empty() {
        return Ok(DEFAULT_SRS.to_owned());
    }
    if srs.len() > MAX_SRS_LEN {
        return Err(AppError::BadRequest(format!(
            "query parameter 'srs' exceeds maximum length of {MAX_SRS_LEN} bytes"
        )));
    }

    let Some((authority, code)) = srs.split_once(':') else {
        return Err(AppError::BadRequest(
            "query parameter 'srs' must use AUTHORITY:CODE format".to_owned(),
        ));
    };
    let is_valid_part = |part: &str| {
        !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    if !is_valid_part(authority) || !is_valid_part(code) {
        return Err(AppError::BadRequest(
            "query parameter 'srs' must use AUTHORITY:CODE format".to_owned(),
        ));
    }

    Ok(srs.to_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::to_bytes;

    use super::*;
    use crate::magma::client::MagmaClient;
    use crate::storage::{postgres::PgStore, redis_cache::RedisCache};

    fn query_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn build_canonical_wms_params_applies_geowebcache_defaults_and_sorts_keys() {
        let params = query_map(&[
            ("layers", "stakeholder_pvmbg:Jabar_Zonasi"),
            ("bbox", "12245143.987,-841418.77,12284279.746,-802283.01"),
            ("format", "image/jpeg"),
            ("version", "1.3.0"),
            ("tiled", "false"),
            ("service", "WFS"),
            ("request", "GetCapabilities"),
            ("transparent", "false"),
        ]);

        let canonical = build_canonical_wms_params(&params).expect("valid wms params");

        assert_eq!(
            canonical,
            vec![
                (
                    "bbox".to_owned(),
                    "12245143.987,-841418.77,12284279.746,-802283.01".to_owned()
                ),
                ("format".to_owned(), "image/png".to_owned()),
                ("height".to_owned(), "256".to_owned()),
                (
                    "layers".to_owned(),
                    "stakeholder_pvmbg:Jabar_Zonasi".to_owned()
                ),
                ("request".to_owned(), "GetMap".to_owned()),
                ("service".to_owned(), "WMS".to_owned()),
                ("srs".to_owned(), "EPSG:3857".to_owned()),
                ("styles".to_owned(), String::new()),
                ("tiled".to_owned(), "true".to_owned()),
                ("transparent".to_owned(), "true".to_owned()),
                ("version".to_owned(), "1.1.1".to_owned()),
                ("width".to_owned(), "256".to_owned()),
            ]
        );
    }

    #[test]
    fn build_canonical_wms_params_accepts_custom_options_and_uppercase_keys() {
        let params = query_map(&[
            ("LAYERS", "  pmbgi:krb_merapi,stakeholder_pvmbg:Jabar.v1  "),
            ("BBOX", " 110.2 , -7.7 , 110.6 , -7.4 "),
            ("STYLES", "default_krb,style-2:v1.0"),
            ("WIDTH", "64"),
            ("HEIGHT", "1024"),
            ("SRS", "EPSG:4326"),
            ("srs", "EPSG:4326"),
        ]);

        let canonical = build_canonical_wms_params(&params).expect("custom wms params");
        let map: HashMap<String, String> = canonical.into_iter().collect();

        assert_eq!(map["layers"], "pmbgi:krb_merapi,stakeholder_pvmbg:Jabar.v1");
        assert_eq!(map["bbox"], "110.2,-7.7,110.6,-7.4");
        assert_eq!(map["styles"], "default_krb,style-2:v1.0");
        assert_eq!(map["width"], "64");
        assert_eq!(map["height"], "1024");
        assert_eq!(map["srs"], "EPSG:4326");
    }

    #[test]
    fn build_canonical_wms_params_rejects_missing_or_malformed_inputs() {
        let cases = [
            query_map(&[("bbox", "1,2,3,4")]),
            query_map(&[("layers", "   "), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,4,5")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,abc,3,4")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,NaN,3,4")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,inf,3,4")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "-inf,2,3,4")]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,4"), ("width", "63")]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("width", "1025"),
            ]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,4"), ("width", "0")]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("width", "-256"),
            ]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,4"), ("width", "")]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("height", "63"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("height", "1025"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("height", "abc"),
            ]),
        ];

        for params in cases {
            let err = build_canonical_wms_params(&params)
                .expect_err("malformed wms query must return BadRequest");
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(err.error_code(), "BAD_REQUEST");
        }
    }

    #[test]
    fn build_canonical_wms_params_rejects_injection_control_chars_and_oversized_values() {
        let max_layers = "a".repeat(MAX_LAYERS_LEN);
        let max_styles = "s".repeat(MAX_STYLES_LEN);
        let max_srs = format!("EPSG:{}", "1".repeat(MAX_SRS_LEN - 5));
        let boundary = query_map(&[
            ("layers", &max_layers),
            ("bbox", "1,2,3,4"),
            ("styles", &max_styles),
            ("srs", &max_srs),
        ]);
        assert!(build_canonical_wms_params(&boundary).is_ok());

        let too_long_layers = "a".repeat(MAX_LAYERS_LEN + 1);
        let too_long_styles = "s".repeat(MAX_STYLES_LEN + 1);
        let too_long_srs = format!("EPSG:{}", "1".repeat(MAX_SRS_LEN - 4));

        let invalid_cases = [
            query_map(&[("layers", "ws:layer&format=xml"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer=evil"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer/path"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer space"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:a,,ws:b"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:a,"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", ",ws:a"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer\r\n"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:layer\0"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", &too_long_layers), ("bbox", "1,2,3,4")]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("styles", "style&tiled=false"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("styles", "style space"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("styles", "\r\n"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("styles", &too_long_styles),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG3857"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857:extra"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", ":3857"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857&x=1"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857-bad"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857 bad"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857\n"),
            ]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("srs", &too_long_srs),
            ]),
            query_map(&[("layers", "ws:layer"), ("bbox", "1,2,3,4\r\n")]),
            query_map(&[
                ("layers", "ws:layer"),
                ("bbox", "1,2,3,4"),
                ("width", "256\n"),
            ]),
        ];

        for params in invalid_cases {
            let err = build_canonical_wms_params(&params)
                .expect_err("injection/control/oversized param must be rejected");
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(err.error_code(), "BAD_REQUEST");
        }
    }

    #[test]
    fn build_canonical_wms_params_rejects_inverted_and_degenerate_bboxes() {
        let invalid_bboxes = [
            "10,2,5,4",
            "1,10,3,4",
            "10,10,5,4",
            "1,2,1,4",
            "1,2,3,2",
            "0,0,0,0",
            "-7.5,-8.0,-7.5,-7.0",
        ];

        for bbox in invalid_bboxes {
            let params = query_map(&[("layers", "ws:layer"), ("bbox", bbox)]);
            let err = build_canonical_wms_params(&params)
                .expect_err("inverted or degenerate bbox must return BadRequest");
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(err.error_code(), "BAD_REQUEST");
        }
    }

    #[test]
    fn build_canonical_wms_params_rejects_conflicting_case_duplicates() {
        let conflicting_cases = [
            query_map(&[("layers", "ws:a"), ("LAYERS", "ws:b"), ("bbox", "1,2,3,4")]),
            query_map(&[("layers", "ws:a"), ("bbox", "1,2,3,4"), ("BBOX", "5,6,7,8")]),
            query_map(&[
                ("layers", "ws:a"),
                ("bbox", "1,2,3,4"),
                ("styles", "a"),
                ("STYLES", "b"),
            ]),
            query_map(&[
                ("layers", "ws:a"),
                ("bbox", "1,2,3,4"),
                ("width", "256"),
                ("WIDTH", "512"),
            ]),
            query_map(&[
                ("layers", "ws:a"),
                ("bbox", "1,2,3,4"),
                ("height", "256"),
                ("HEIGHT", "512"),
            ]),
            query_map(&[
                ("layers", "ws:a"),
                ("bbox", "1,2,3,4"),
                ("srs", "EPSG:3857"),
                ("SRS", "EPSG:4326"),
            ]),
        ];

        for params in conflicting_cases {
            let err = build_canonical_wms_params(&params)
                .expect_err("conflicting case duplicates must return BadRequest");
            assert_eq!(err.status_code(), StatusCode::BAD_REQUEST);
            assert_eq!(err.error_code(), "BAD_REQUEST");
        }
    }

    #[tokio::test]
    async fn png_tile_response_sets_headers_and_serves_png() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let client = MagmaClient::new(
            cfg,
            Arc::new(PgStore::new_in_memory()),
            Arc::new(RedisCache::new_in_memory()),
        )
        .expect("magma client");

        let params = query_map(&[
            ("layers", "stakeholder_pvmbg:Jabar_Zonasi"),
            ("bbox", "12245143.987,-841418.77,12284279.746,-802283.01"),
        ]);
        let canonical = build_canonical_wms_params(&params).expect("canonical params");
        let bytes = client.fetch_wms_tile(&canonical).await.expect("wms tile");

        let response = png_tile_response(bytes)
            .expect("valid png tile response")
            .into_response();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get_all(header::CONTENT_TYPE)
                .iter()
                .count(),
            1
        );
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("public, max-age=3600")
        );

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("tile body");
        assert!(body.starts_with(PNG_MAGIC));
    }

    #[test]
    fn png_tile_response_rejects_non_png_payloads_with_upstream_error() {
        let payloads = [
            b"<?xml version=\"1.0\"?><ServiceExceptionReport version=\"1.1.1\"><ServiceException>Layer not defined</ServiceException></ServiceExceptionReport>".to_vec(),
            Vec::new(),
            b"\x89PNG\r\n".to_vec(),
            b"<html><body>Bad Gateway</body></html>".to_vec(),
        ];

        for payload in payloads {
            let err = png_tile_response(payload)
                .expect_err("non-PNG payload must be rejected as Upstream error");
            assert!(matches!(err, AppError::Upstream(_)));
            assert_eq!(err.status_code(), StatusCode::BAD_GATEWAY);
            assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        }
    }
}
