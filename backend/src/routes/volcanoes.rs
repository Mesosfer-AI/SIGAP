use std::collections::HashSet;

use axum::{Json, extract::State, response::IntoResponse};
use chrono::{DateTime, Utc};
use http::header::CACHE_CONTROL;
use serde::Serialize;
use utoipa::ToSchema;

use crate::core::error::{AppError, AppResult, ErrorResponse};
use crate::core::state::AppState;
use crate::hazard::snapshot::supported_regions;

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
    /// Time the BFF received this list from MAGMA. Legacy cached lists have no timestamp.
    fetched_at: Option<DateTime<Utc>>,
    volcanoes: Vec<VolcanoCatalogItem>,
}

#[utoipa::path(
    get,
    path = "/bff/v1/volcanoes",
    tag = "Geohazards & Location",
    responses(
        (status = 200, description = "Complete monitored volcano catalog from MAGMA", body = VolcanoCatalog),
        (status = 429, description = "MAGMA is rate limited and no cached list is available", body = ErrorResponse),
        (status = 502, description = "Unable to obtain the MAGMA volcano catalog", body = ErrorResponse)
    )
)]
pub async fn list_volcanoes(State(state): State<AppState>) -> AppResult<impl IntoResponse> {
    let (fetched_at, list) = state.magma.fetch_volcano_catalog().await?;
    let regions = supported_regions();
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
                    || item.smithsonian_id == Some(region.smithsonian_id)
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
        [(CACHE_CONTROL, "public, max-age=300")],
        Json(VolcanoCatalog {
            fetched_at,
            volcanoes,
        }),
    ))
}
