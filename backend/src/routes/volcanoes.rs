use std::collections::{BTreeMap, HashSet};

use axum::{
    Json,
    extract::{Path, State},
    response::IntoResponse,
};
use http::header::CACHE_CONTROL;
use jiff::Timestamp;
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::hazard::krb::{CATALOG_KRB, catalog_krb_zones};
use crate::hazard::parser::extract_volcano_zones;
use crate::hazard::snapshot::{
    collect_recommendations, feature_collection_value, recommendation_zone_features,
    supported_regions_in_dir,
};
use crate::magma::client::with_fresh_magma;
use crate::models::magma::{VarItem, VolcanoItem};

#[derive(Serialize, ToSchema)]
pub struct VolcanoCatalogItem {
    code: String,
    name: String,
    province: Option<String>,
    regency: Option<String>,
    latitude: Option<f64>,
    longitude: Option<f64>,
    elevation_m: Option<f64>,
    activity_level: Option<i32>,
    has_vona: bool,
    /// SIGAP-Rute evacuation pack ID where available.
    region_id: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct VolcanoCatalog {
    source: &'static str,
    /// Time the BFF received this list from MAGMA. Legacy cached lists have no timestamp.
    #[schema(value_type = Option<String>, format = DateTime)]
    fetched_at: Option<Timestamp>,
    volcanoes: Vec<VolcanoCatalogItem>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RecommendationStatus {
    Available,
    NoBoundary,
    Unavailable,
}

#[derive(Serialize, ToSchema)]
pub struct VolcanoCatalogHazards {
    /// Approximate polygons derived from the MAGMA activity report recommendations.
    #[schema(value_type = Object)]
    hazard_polygons: Value,
    /// Published PVMBG zoning with source and edition metadata, where verified.
    #[schema(value_type = Option<Object>)]
    official_krb_zones: Option<Value>,
    recommendation_issued_at: Option<String>,
    recommendation_status: RecommendationStatus,
}

// This is a download filter, never a decision that a user is in a zone.
// Only the client evaluates its GPS position against the full polygons.
fn extend_bounds(bounds: &mut Option<[f64; 4]>, coords: &Value) {
    let Some(items) = coords.as_array() else {
        return;
    };
    if let (Some(x), Some(y)) = (
        items.first().and_then(Value::as_f64),
        items.get(1).and_then(Value::as_f64),
    ) {
        let b = bounds.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    } else {
        for item in items {
            extend_bounds(bounds, item);
        }
    }
}

type Bounds = BTreeMap<String, [f64; 4]>;

struct Catalog {
    failure: Option<AppError>,
    at: Option<Timestamp>,
    items: Vec<VolcanoItem>,
    source: &'static str,
}

// Only for display and KRB lookup. Never supply cached activity to live snapshot sync.
async fn available_catalog(state: &AppState) -> Catalog {
    let failure = match state.current_catalog().await {
        Ok((at, items)) => {
            return Catalog {
                at,
                items,
                source: "magma",
                failure: None,
            };
        }
        Err(error) => Some(error),
    };
    let mut saved = state.pg.load_catalog().await.unwrap_or_else(|error| {
        tracing::warn!(%error, "could not read saved MAGMA catalog");
        None
    });
    // Import an existing Redis copy on the first deployment during an outage.
    if let Some((Some(at), items)) = state.magma.saved_catalog().await
        && saved.as_ref().is_none_or(|(old, _)| *old < at)
        && !items.is_empty()
        && items
            .iter()
            .all(|v| !v.ga_code.trim().is_empty() && !v.ga_nama_gapi.trim().is_empty())
    {
        if let Err(error) = state.pg.save_catalog(at, &items).await {
            tracing::warn!(%error, "could not import saved MAGMA catalog");
        }
        saved = Some((at, items));
    }
    if let Some((at, mut items)) = saved {
        for item in &mut items {
            item.ga_status = 0;
            item.has_vona = false;
        }
        return Catalog {
            at: Some(at),
            items,
            source: "saved",
            failure,
        };
    }
    let items = CATALOG_KRB
        .iter()
        .map(|&(code, name, _)| (code, name))
        .chain([("MER", "Merapi"), ("SMR", "Semeru")])
        .map(|(code, name)| VolcanoItem {
            ga_code: code.into(),
            ga_nama_gapi: name.into(),
            ..Default::default()
        })
        .collect();
    Catalog {
        at: None,
        items,
        source: "krb",
        failure,
    }
}

// The wrapped fallback cannot be mistaken for full coverage by older clients.
#[derive(serde::Deserialize, Serialize)]
#[serde(untagged)]
pub enum ZoneIndex {
    Krb { krb_only: Bounds },
    Current(Bounds),
}

#[utoipa::path(get, path="/bff/v1/volcanoes/zone-index", tag="Geohazards & Location",
    responses((status=200, description="Bounds by code, west/south/east/north. Limited coverage is wrapped in krb_only and cannot authorize automatic routing.",body=Object),
              (status=502,description="Zone index unavailable",body=ErrorResponse)))]
pub async fn zone_index(State(state): State<AppState>) -> AppResult<Json<ZoneIndex>> {
    const KEY: &str = "sigap:volcano:bounds:v2";
    if let Ok(Some(bounds)) = state.cache.get_json::<ZoneIndex>(KEY).await {
        return Ok(Json(bounds));
    }
    // Coalesce concurrent cold starts instead of parsing all KRB files per device.
    static INDEX_BUILD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = INDEX_BUILD.lock().await;
    if let Ok(Some(bounds)) = state.cache.get_json::<ZoneIndex>(KEY).await {
        return Ok(Json(bounds));
    }
    let (catalog, reports) = tokio::join!(
        available_catalog(&state),
        with_fresh_magma(state.magma.fetch_var_list())
    );
    let limited = catalog.source != "magma" || !matches!(&reports, Ok(rows) if !rows.is_empty());
    let reports = if limited {
        Vec::new()
    } else {
        reports.unwrap_or_default()
    };
    let catalog = catalog.items;
    let dir = state.config.pack_dir.clone();
    let index = tokio::task::spawn_blocking(move || {
        let mut index = Bounds::new();
        for item in &catalog {
            let code = item.ga_code.trim().to_ascii_uppercase();
            if !(2..=12).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
                continue;
            }
            let name = item.ga_nama_gapi.trim();
            let krb = catalog_krb_zones(&code, Some(name), &dir);
            let var = reports
                .iter()
                .find(|v| v.gunung_api.code.trim().eq_ignore_ascii_case(&code));
            let (zones, _, _) = build_var_overlay(&code, name, Some(item), var);
            let mut bounds = None;
            for collection in krb.iter().chain(std::iter::once(&zones)) {
                if let Some(features) = collection["features"].as_array() {
                    for feature in features {
                        extend_bounds(&mut bounds, &feature["geometry"]["coordinates"]);
                    }
                }
            }
            if let Some(b) = bounds {
                index.insert(code, b);
            }
        }
        index
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?;
    if index.is_empty() {
        return Err(AppError::Upstream("No mapped zones available".into()));
    }
    let index = if limited {
        ZoneIndex::Krb { krb_only: index }
    } else {
        ZoneIndex::Current(index)
    };
    let _ = state
        .cache
        .set_json_ex(KEY, &index, if limited { 30 } else { 120 })
        .await;
    Ok(Json(index))
}

#[test]
fn envelope_includes_disconnected_polygons_and_recommendations() {
    let mut b = None;
    extend_bounds(
        &mut b,
        &serde_json::json!([[[[110.1, -7.1], [110.3, -7.5]]], [[[110.6, -7.4]]]]),
    );
    extend_bounds(&mut b, &serde_json::json!([[[110.2, -7.7]]]));
    assert_eq!(b, Some([110.1, -7.7, 110.6, -7.1]));
}

#[utoipa::path(
    get,
    path = "/bff/v1/volcanoes",
    tag = "Geohazards & Location",
    responses(
        (status = 200, description = "Catalog source is magma, saved or krb. Only magma includes activity levels.", body = VolcanoCatalog),
        (status = 429, description = "MAGMA is rate limited and no cached list is available", body = ErrorResponse),
        (status = 502, description = "Unable to obtain the MAGMA volcano catalog", body = ErrorResponse)
    )
)]
pub async fn list_volcanoes(State(state): State<AppState>) -> AppResult<impl IntoResponse> {
    let Catalog {
        at: fetched_at,
        items: list,
        source,
        ..
    } = available_catalog(&state).await;
    let regions = supported_regions_in_dir(&state.config.pack_dir);
    let mut seen = HashSet::new();
    let mut volcanoes = Vec::with_capacity(list.len());
    for item in list {
        let code = item.ga_code.trim().to_ascii_uppercase();
        let name = item.ga_nama_gapi.trim();
        if code.is_empty() || name.is_empty() || !seen.insert(code.clone()) {
            continue;
        }
        let region_id = regions
            .iter()
            .find(|region| {
                region.volcano_code.eq_ignore_ascii_case(&code)
                    || (region.smithsonian_id > 0
                        && item.smithsonian_id == Some(region.smithsonian_id))
            })
            .map(|region| region.region_id.clone());
        volcanoes.push(VolcanoCatalogItem {
            code,
            name: name.to_owned(),
            province: item.ga_prov_gapi,
            regency: item.ga_kab_gapi,
            latitude: item.ga_lat_gapi.filter(|lat| (-90.0..=90.0).contains(lat)),
            longitude: item
                .ga_lon_gapi
                .filter(|lng| (-180.0..=180.0).contains(lng)),
            elevation_m: item.ga_elev_gapi,
            activity_level: (1..=4).contains(&item.ga_status).then_some(item.ga_status),
            has_vona: item.has_vona,
            region_id,
        });
    }
    if volcanoes.is_empty() {
        return Err(AppError::Upstream(
            "MAGMA returned an empty volcano catalog".to_owned(),
        ));
    }
    volcanoes.sort_by_cached_key(|item| item.name.to_lowercase());
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(VolcanoCatalog {
            source,
            fetched_at,
            volcanoes,
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/bff/v1/volcanoes/{code}/hazards",
    tag = "Geohazards & Location",
    params(("code" = String, Path, description = "MAGMA volcano code")),
    responses(
        (status = 200, description = "Hazard overlays for the volcano, independent of evacuation packs", body = VolcanoCatalogHazards),
        (status = 400, description = "Invalid MAGMA volcano code", body = ErrorResponse),
        (status = 404, description = "Unknown MAGMA volcano", body = ErrorResponse),
        (status = 429, description = "Catalog source rate limited", body = ErrorResponse),
        (status = 502, description = "Catalog source unavailable", body = ErrorResponse)
    )
)]
pub async fn get_catalog_hazards(
    State(state): State<AppState>,
    Path(code): Path<String>,
) -> AppResult<impl IntoResponse> {
    let code = code.trim().to_ascii_uppercase();
    if !(2..=12).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(AppError::BadRequest(
            "invalid MAGMA volcano code".to_owned(),
        ));
    }

    let (catalog, reports) = tokio::join!(
        available_catalog(&state),
        with_fresh_magma(state.magma.fetch_var_list())
    );
    let volcano = catalog
        .items
        .iter()
        .find(|item| item.ga_code.trim().eq_ignore_ascii_case(&code));
    let var = reports.as_ref().ok().and_then(|items| {
        items
            .iter()
            .find(|item| item.gunung_api.code.trim().eq_ignore_ascii_case(&code))
    });
    let catalog_name = volcano
        .map(|item| item.ga_nama_gapi.trim())
        .filter(|name| !name.is_empty());
    let name = catalog_name
        .or_else(|| {
            var.map(|item| item.gunung_api.nama.trim())
                .filter(|name| !name.is_empty())
        })
        .unwrap_or(&code);
    let official_krb_zones = catalog_krb_zones(&code, catalog_name, &state.config.pack_dir);

    if volcano.is_none() && var.is_none() && official_krb_zones.is_none() {
        if let Some(error) = catalog.failure {
            return Err(error);
        }
        return Err(AppError::NotFound(format!("unknown MAGMA volcano: {code}")));
    }

    let (hazard_polygons, recommendation_issued_at, recommendation_status) =
        build_var_overlay(&code, name, volcano, var);
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(VolcanoCatalogHazards {
            hazard_polygons,
            official_krb_zones,
            recommendation_issued_at,
            recommendation_status,
        }),
    ))
}

fn build_var_overlay(
    code: &str,
    name: &str,
    volcano: Option<&VolcanoItem>,
    var: Option<&VarItem>,
) -> (Value, Option<String>, RecommendationStatus) {
    let Some((var, report)) = var.and_then(|var| Some((var, var.laporan_terakhir.as_ref()?)))
    else {
        return (
            feature_collection_value(Vec::new()),
            None,
            RecommendationStatus::Unavailable,
        );
    };
    let issued_at = report.tanggal.clone();
    let recommendations = collect_recommendations(Some(report), None, &[]);
    let zones = extract_volcano_zones(&recommendations);
    if zones.circular_radius_km.is_none() && zones.sectors.is_empty() {
        return (
            feature_collection_value(Vec::new()),
            issued_at,
            RecommendationStatus::NoBoundary,
        );
    }

    let var_center = var
        .gunung_api
        .koordinat
        .as_ref()
        .and_then(|point| Some((point.latitude?, point.longitude?)));
    let catalog_center = volcano.and_then(|item| Some((item.ga_lat_gapi?, item.ga_lon_gapi?)));
    let Some(center) = [var_center, catalog_center]
        .into_iter()
        .flatten()
        .find(|&(lat, lng)| is_in_indonesia_bbox(lat, lng))
    else {
        return (
            feature_collection_value(Vec::new()),
            issued_at,
            RecommendationStatus::Unavailable,
        );
    };

    let status_level = if (1..=4).contains(&var.gunung_api.status) {
        var.gunung_api.status
    } else {
        volcano.map_or(0, |item| item.ga_status)
    };
    let features = recommendation_zone_features(
        code,
        name,
        center,
        zones,
        status_level >= 3,
        ("/api/v2/volcano/var", issued_at.as_deref()),
    );
    let status = if features.is_empty() {
        RecommendationStatus::NoBoundary
    } else {
        RecommendationStatus::Available
    };
    (feature_collection_value(features), issued_at, status)
}
