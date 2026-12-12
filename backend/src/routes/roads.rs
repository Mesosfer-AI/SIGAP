use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use axum::{
    extract::{Path, State},
    response::IntoResponse,
};
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use utoipa::ToSchema;

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::geometry::{haversine_distance_km, is_in_bbox, is_in_indonesia_bbox};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const ROAD_TTL: u64 = 86_400;
const OVERPASS_MIRRORS: [&str; 2] = [
    "https://maps.mail.ru/osm/tools/overpass/api/interpreter",
    "https://overpass-api.de/api/interpreter",
];
// Keep large graphs off shared Redis connections with small request limits.
// A single entry bounds retained memory and is protected by the import lock.
struct RecentGraph {
    key: String,
    bytes: Vec<u8>,
    saved: Instant,
}
static OVERPASS_LOCK: Mutex<Option<RecentGraph>> = Mutex::const_new(None);

#[derive(Serialize, Deserialize, ToSchema)]
pub struct RoadGraph {
    region_id: String,
    version: String,
    max_speed_mps: f64,
    #[serde(default)]
    bbox: [f64; 4],
    nodes: Vec<RoadNode>,
    edges: Vec<RoadEdge>,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct RoadNode {
    id: u64,
    lat: f64,
    lng: f64,
}

#[derive(Serialize, Deserialize, ToSchema)]
pub struct RoadEdge {
    id: String,
    from: u64,
    to: u64,
    bidirectional: bool,
    name: String,
    highway_type: String,
    length_m: f64,
    speed_mps: f64,
    coordinates: Vec<[f64; 2]>,
}

#[utoipa::path(
    get,
    path = "/bff/v1/volcanoes/{code}/roads",
    tag = "Geohazards & Location",
    params(("code" = String, Path, description = "MAGMA volcano code")),
    responses(
        (status = 200, description = "OSM roads within the graph bounds, independent of evacuation packs", body = RoadGraph),
        (status = 400, description = "Invalid volcano code", body = ErrorResponse),
        (status = 404, description = "Unknown volcano", body = ErrorResponse),
        (status = 429, description = "Road provider busy", body = ErrorResponse),
        (status = 502, description = "Road provider unavailable", body = ErrorResponse),
        (status = 503, description = "No usable road coverage", body = ErrorResponse)
    )
)]
pub async fn get_roads(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> AppResult<impl IntoResponse> {
    let code = code.trim().to_ascii_lowercase();
    if !(2..=12).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(AppError::BadRequest("invalid MAGMA volcano code".into()));
    }
    let volcanoes = state.magma.fetch_volcano_list().await?;
    let volcano = volcanoes
        .iter()
        .find(|v| v.ga_code.trim().eq_ignore_ascii_case(&code))
        .ok_or_else(|| AppError::NotFound("unknown MAGMA volcano".into()))?;
    let (lat, lng) = volcano
        .ga_lat_gapi
        .zip(volcano.ga_lon_gapi)
        .filter(|&(lat, lng)| is_in_indonesia_bbox(lat, lng))
        .ok_or_else(|| AppError::ServiceUnavailable("no summit coordinates".into()))?;
    let path = state.config.pack_dir.join(format!("{code}.graph.json"));
    let bytes = match tokio::fs::metadata(&path).await {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES as u64 => {
            tokio::task::spawn_blocking(move || {
                let raw = std::fs::read(path).map_err(|e| AppError::Storage(e.to_string()))?;
                let graph = read_local_graph(&raw, &code, lat, lng).ok_or_else(|| {
                    AppError::ServiceUnavailable("invalid catalog road graph".into())
                })?;
                encode_graph(&graph)
            })
            .await
            .map_err(|e| AppError::Internal(e.to_string()))??
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            cached_overpass_graph(&state, &code, lat, lng).await?
        }
        _ => {
            return Err(AppError::ServiceUnavailable(
                "cannot load local roads".into(),
            ));
        }
    };
    Ok((
        [
            (CONTENT_TYPE, "application/json"),
            (CACHE_CONTROL, "public, max-age=3600"),
        ],
        bytes,
    ))
}

fn encode_graph(graph: &RoadGraph) -> AppResult<Vec<u8>> {
    serde_json::to_vec(graph).map_err(|e| AppError::Internal(e.to_string()))
}

fn read_local_graph(raw: &[u8], code: &str, lat: f64, lng: f64) -> Option<RoadGraph> {
    let mut graph: RoadGraph = serde_json::from_slice(raw).ok()?;
    if graph.region_id != code
        || graph.version.is_empty()
        || graph.max_speed_mps <= 0.0
        || graph.nodes.is_empty()
        || graph.edges.is_empty()
    {
        return None;
    }
    let mut nodes = HashMap::with_capacity(graph.nodes.len());
    let mut bounds = [180_f64, 90_f64, -180_f64, -90_f64];
    for node in &graph.nodes {
        if !is_in_indonesia_bbox(node.lat, node.lng)
            || nodes.insert(node.id, [node.lng, node.lat]).is_some()
        {
            return None;
        }
        bounds[0] = bounds[0].min(node.lng);
        bounds[1] = bounds[1].min(node.lat);
        bounds[2] = bounds[2].max(node.lng);
        bounds[3] = bounds[3].max(node.lat);
    }
    // Road extents can fall on only one side of an island volcano.
    if haversine_distance_km(
        lat,
        lng,
        lat.clamp(bounds[1], bounds[3]),
        lng.clamp(bounds[0], bounds[2]),
    ) > 50.0
    {
        return None;
    }
    graph.bbox = bounds;
    let mut ids = HashSet::new();
    for edge in &graph.edges {
        if edge.id.is_empty()
            || !ids.insert(&edge.id)
            || edge.length_m <= 0.0
            || edge.speed_mps <= 0.0
            || edge.coordinates.len() < 2
            || edge.coordinates.first()? != nodes.get(&edge.from)?
            || edge.coordinates.last()? != nodes.get(&edge.to)?
            || edge
                .coordinates
                .iter()
                .any(|&[x, y]| !is_in_indonesia_bbox(y, x))
        {
            return None;
        }
    }
    Some(graph)
}

async fn cached_overpass_graph(
    state: &AppState,
    code: &str,
    lat: f64,
    lng: f64,
) -> AppResult<Vec<u8>> {
    let key = format!("osm:roads:v1:{code}:{lat}:{lng}");
    if let Ok(Some(bytes)) = state.cache.get_bytes(&key).await {
        return Ok(bytes);
    }
    // Serialize public queries and recheck the shared cache after a concurrent fill.
    let mut recent = tokio::time::timeout(Duration::from_secs(5), OVERPASS_LOCK.lock())
        .await
        .map_err(|_| AppError::RateLimited {
            message: "OSM import busy".into(),
            retry_after_secs: 30,
        })?;
    if let Some(graph) = recent.as_ref() {
        if graph.key == key && graph.saved.elapsed() < Duration::from_secs(ROAD_TTL) {
            return Ok(graph.bytes.clone());
        }
    }
    if let Ok(Some(bytes)) = state.cache.get_bytes(&key).await {
        return Ok(bytes);
    }
    let retry_key = format!("{key}:pending");
    if state.cache.get_bytes(&retry_key).await?.is_some() {
        return Err(AppError::RateLimited {
            message: "OSM import retry pending".into(),
            retry_after_secs: 60,
        });
    }
    state.cache.set_bytes_ex(&retry_key, b"1", 60).await?;
    let bounds = [lng - 0.18, lat - 0.18, lng + 0.18, lat + 0.18];
    let osm = fetch_roads(bounds).await?;
    let region = code.to_owned();
    let bytes =
        tokio::task::spawn_blocking(move || encode_graph(&build_osm_graph(osm, region, bounds)?))
            .await
            .map_err(|e| AppError::Internal(e.to_string()))??;
    if bytes.len() <= 4 * 1024 * 1024 {
        match state.cache.set_bytes_ex(&key, &bytes, ROAD_TTL).await {
            Ok(()) => return Ok(bytes),
            Err(e) => tracing::warn!(error = %e, "using process cache for OSM graph"),
        }
    }
    if bytes.len() <= MAX_BYTES {
        *recent = Some(RecentGraph {
            key,
            bytes: bytes.clone(),
            saved: Instant::now(),
        });
    }
    Ok(bytes)
}

async fn fetch_roads([west, south, east, north]: [f64; 4]) -> AppResult<OsmResponse> {
    let query = format!(
        r#"[out:json][timeout:18];way["highway"~"^((trunk|primary|secondary|tertiary)(_link)?|unclassified|residential)$"]({south},{west},{north},{east});out body geom qt;"#
    );
    for url in OVERPASS_MIRRORS {
        match request_roads(url, &query).await {
            Ok(osm) if osm.remark.is_none() => return Ok(osm),
            Ok(_) => tracing::warn!(url, "incomplete Overpass result"),
            Err(error) => tracing::warn!(url, %error, "Overpass request failed"),
        }
    }
    Err(AppError::Upstream("OSM mirrors unavailable".into()))
}

async fn request_roads(url: &str, query: &str) -> AppResult<OsmResponse> {
    let mut response = reqwest::Client::new()
        .post(url)
        .header("User-Agent", "SIGAP-Rute-BFF/0.1")
        .timeout(Duration::from_secs(22))
        .form(&[("data", query)])
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?
    {
        if bytes.len() + chunk.len() > MAX_BYTES {
            return Err(AppError::ServiceUnavailable(
                "OSM response too large".into(),
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    tokio::task::spawn_blocking(move || {
        serde_json::from_slice(&bytes).map_err(|e| AppError::Upstream(e.to_string()))
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?
}

#[derive(Deserialize)]
struct OsmResponse {
    remark: Option<String>,
    elements: Vec<OsmWay>,
}

#[derive(Deserialize)]
struct OsmWay {
    id: u64,
    tags: HashMap<String, String>,
    nodes: Vec<u64>,
    geometry: Vec<OsmPoint>,
}

#[derive(Deserialize)]
struct OsmPoint {
    lat: f64,
    lon: f64,
}

fn build_osm_graph(osm: OsmResponse, region_id: String, bbox: [f64; 4]) -> AppResult<RoadGraph> {
    if osm.remark.is_some() {
        return Err(AppError::Upstream("incomplete OSM response".into()));
    }
    let mut nodes = HashMap::new();
    let mut edges = Vec::new();
    for way in osm.elements {
        let tag = |key: &str| way.tags.get(key).map_or("", String::as_str);
        if way.nodes.len() != way.geometry.len()
            || tag("area") == "yes"
            || ["access", "vehicle", "motor_vehicle", "motorcar"]
                .iter()
                .any(|key| !matches!(tag(key), "" | "yes" | "permissive" | "designated"))
        {
            continue;
        }
        let highway = tag("highway");
        let speed_mps = match highway {
            "trunk" | "trunk_link" => 16.7,
            "primary" | "primary_link" => 13.9,
            "secondary" | "secondary_link" => 11.1,
            "tertiary" | "tertiary_link" => 8.3,
            "unclassified" => 6.9,
            "residential" => 5.6,
            _ => continue,
        };
        let (reverse, bidirectional) = match tag("oneway") {
            "-1" => (true, false),
            "yes" | "1" | "true" => (false, false),
            "no" | "0" | "false" => (false, true),
            "" => (false, tag("junction") != "roundabout"),
            _ => continue,
        };
        let name = way
            .tags
            .get("name")
            .or_else(|| way.tags.get("ref"))
            .cloned()
            .unwrap_or_default();
        // Keep adjacent OSM nodes. Never connect across a missing or clipped point.
        for (index, segment) in way.geometry.windows(2).enumerate() {
            let mut from = way.nodes[index];
            let mut to = way.nodes[index + 1];
            if from == to
                || !segment
                    .iter()
                    .all(|p| is_in_bbox(p.lat, p.lon, bbox) && is_in_indonesia_bbox(p.lat, p.lon))
            {
                continue;
            }
            let length_m = haversine_distance_km(
                segment[0].lat,
                segment[0].lon,
                segment[1].lat,
                segment[1].lon,
            ) * 1000.0;
            if length_m <= 0.0 {
                continue;
            }
            for (id, point) in [from, to].into_iter().zip(segment) {
                nodes.entry(id).or_insert(RoadNode {
                    id,
                    lat: point.lat,
                    lng: point.lon,
                });
            }
            let mut coordinates: Vec<_> = segment.iter().map(|p| [p.lon, p.lat]).collect();
            if reverse {
                std::mem::swap(&mut from, &mut to);
                coordinates.reverse();
            }
            edges.push(RoadEdge {
                id: format!("osm-{}-{index}", way.id),
                from,
                to,
                bidirectional,
                name: name.clone(),
                highway_type: highway.to_owned(),
                length_m,
                speed_mps,
                coordinates,
            });
            if edges.len() > 100_000 {
                return Err(AppError::ServiceUnavailable("OSM graph too large".into()));
            }
        }
    }
    if edges.is_empty() {
        return Err(AppError::ServiceUnavailable("no usable OSM roads".into()));
    }
    Ok(RoadGraph {
        region_id,
        version: format!("osm-{}", jiff::Timestamp::now().as_second()),
        max_speed_mps: 16.7,
        bbox,
        nodes: nodes.into_values().collect(),
        edges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_only_permitted_road_segments_with_osm_direction_and_geometry() {
        let response: OsmResponse = serde_json::from_value(json!({
            "elements": [
                {"id": 101, "tags": {"highway": "tertiary", "oneway": "-1"},
                 "nodes": [1, 2, 3, 4],
                 "geometry": [
                     {"lat": -7.2, "lon": 110.2}, {"lat": -7.21, "lon": 110.22},
                     {"lat": -6.5, "lon": 110.2}, {"lat": -7.25, "lon": 110.23}
                 ]},
                {"id": 102, "tags": {"highway": "residential", "motor_vehicle": "no"},
                 "nodes": [1, 4],
                 "geometry": [{"lat": -7.2, "lon": 110.2}, {"lat": -7.25, "lon": 110.23}]}
            ]
        }))
        .unwrap();
        let graph = build_osm_graph(response, "mer".into(), [110., -8., 111., -7.]).unwrap();
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(graph.edges.len(), 1);
        assert!(!graph.edges[0].bidirectional);
        assert_eq!((graph.edges[0].from, graph.edges[0].to), (2, 1));
        assert_eq!(graph.edges[0].coordinates, [[110.22, -7.21], [110.2, -7.2]]);
        let bytes = encode_graph(&graph).unwrap();
        assert!(read_local_graph(&bytes, "bro", -7.2, 110.2).is_none());
        assert!(read_local_graph(&bytes, "mer", -7.2, 110.2).is_some());
    }
}
