use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::core::error::{AppError, AppResult};
use crate::models::magma::{
    AreaItem, GroundMovementItem, MyLocationData, PressReleaseItem, VarItem, VenItem,
    VisualCameraItem, VolcanoItem, VonaItem,
};

pub fn parse_volcano_list(val: Value) -> AppResult<Vec<VolcanoItem>> {
    parse_list(val, "volcano")
}

pub fn parse_var_list(val: Value) -> AppResult<Vec<VarItem>> {
    parse_list(val, "var")
}

pub fn parse_ven_list(val: Value) -> AppResult<Vec<VenItem>> {
    parse_list(val, "ven")
}

pub fn parse_ven_latest(val: Value) -> AppResult<Option<VenItem>> {
    parse_optional(val, "ven_latest")
}

pub fn parse_vona_list(val: Value) -> AppResult<Vec<VonaItem>> {
    parse_list(val, "vona")
}

pub fn parse_vona_latest(val: Value) -> AppResult<Option<VonaItem>> {
    parse_optional(val, "vona_latest")
}

pub fn parse_ground_movements(val: Value) -> AppResult<Vec<GroundMovementItem>> {
    parse_list(val, "ground_movement")
}

pub fn parse_visual_cameras(val: Value) -> AppResult<Vec<VisualCameraItem>> {
    parse_list(val, "visual_camera")
}

pub fn parse_press_releases(val: Value) -> AppResult<Vec<PressReleaseItem>> {
    parse_list(val, "press_release")
}

pub fn parse_press_release_detail(val: Value) -> AppResult<Option<PressReleaseItem>> {
    parse_optional(val, "press_release_detail")
}

pub fn parse_areas(val: Value) -> AppResult<Vec<AreaItem>> {
    parse_list(val, "area")
}

pub fn parse_my_location(val: Value) -> AppResult<MyLocationData> {
    let Some(obj) = extract_object(val)? else {
        return Ok(MyLocationData::default());
    };
    serde_json::from_value(obj).map_err(|err| {
        tracing::warn!(
            kind = "my_location",
            error = %err,
            "failed to deserialize magma my-location payload"
        );
        AppError::Upstream(format!("failed to deserialize magma my_location: {err}"))
    })
}

fn parse_list<T: DeserializeOwned>(val: Value, kind: &'static str) -> AppResult<Vec<T>> {
    let raw_items = extract_array(val)?;
    Ok(deserialize_items(raw_items, kind))
}

fn parse_optional<T: DeserializeOwned>(val: Value, kind: &'static str) -> AppResult<Option<T>> {
    let Some(obj) = extract_object(val)? else {
        return Ok(None);
    };
    serde_json::from_value(obj).map(Some).map_err(|err| {
        tracing::warn!(kind, error = %err, "failed to deserialize single magma payload");
        AppError::Upstream(format!("failed to deserialize magma {kind}: {err}"))
    })
}

fn value_kind(val: &Value) -> &'static str {
    match val {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn extract_error_message(map: &Map<String, Value>) -> Option<&str> {
    if let Some(msg) = map.get("message").and_then(Value::as_str) {
        return Some(msg);
    }
    match map.get("error") {
        Some(Value::String(msg)) => Some(msg.as_str()),
        Some(Value::Object(err_obj)) => err_obj.get("message").and_then(Value::as_str),
        _ => None,
    }
}

fn has_non_empty_errors(val: &Value) -> bool {
    match val {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(entries) => !entries.is_empty(),
        _ => true,
    }
}

fn check_envelope_error(map: &Map<String, Value>) -> AppResult<()> {
    if let Some(success) = map.get("success")
        && success != &Value::Bool(true)
    {
        let message = extract_error_message(map).unwrap_or("upstream returned non-true success");
        return Err(AppError::Upstream(format!("magma api error: {message}")));
    }

    let no_payload =
        map.get("data").is_none_or(Value::is_null) && map.get("latest").is_none_or(Value::is_null);
    let explicit_success = map.get("success") == Some(&Value::Bool(true));

    if no_payload && !explicit_success {
        let has_message = map.get("message").is_some_and(Value::is_string);
        let has_error = map
            .get("error")
            .is_some_and(|v| !v.is_null() && v != &Value::Bool(false));
        let has_errors = map.get("errors").is_some_and(has_non_empty_errors);

        if has_message || has_error || has_errors {
            let message = extract_error_message(map).unwrap_or("upstream returned error payload");
            return Err(AppError::Upstream(format!("magma api error: {message}")));
        }
    }

    Ok(())
}

// Normalizes MAGMA CF-07 list envelopes: raw arrays, Laravel Resources, legacy flat paginators,
// 0-based nested `data.data`, `{ success, data }`, and dashboard-style `{ latest: [...] }` wrappers.
fn extract_array(val: Value) -> AppResult<Vec<Value>> {
    match val {
        Value::Array(items) => Ok(items),
        Value::Null => Ok(Vec::new()),
        Value::Object(mut map) => {
            check_envelope_error(&map)?;

            if let Some(data) = map.remove("data") {
                return extract_array_from_data(data);
            }

            if let Some(latest) = map.remove("latest") {
                return extract_array_from_field(latest, "latest");
            }

            Err(AppError::Upstream(
                "unexpected magma array envelope: missing 'data' or 'latest' field".to_owned(),
            ))
        }
        other => Err(AppError::Upstream(format!(
            "expected magma array or envelope object, got {}",
            value_kind(&other)
        ))),
    }
}

fn extract_array_from_data(data: Value) -> AppResult<Vec<Value>> {
    match data {
        Value::Array(items) => Ok(items),
        Value::Null => Ok(Vec::new()),
        Value::Object(mut inner) => {
            if let Some(nested) = inner.remove("data") {
                return extract_array_from_field(nested, "data.data");
            }

            if let Some(latest) = inner.remove("latest") {
                return extract_array_from_field(latest, "data.latest");
            }

            Err(AppError::Upstream(
                "unexpected object in 'data' field: expected array or nested 'data' array"
                    .to_owned(),
            ))
        }
        other => Err(AppError::Upstream(format!(
            "expected array in 'data' field, got {}",
            value_kind(&other)
        ))),
    }
}

fn extract_array_from_field(field: Value, name: &str) -> AppResult<Vec<Value>> {
    match field {
        Value::Array(items) => Ok(items),
        Value::Null => Ok(Vec::new()),
        other => Err(AppError::Upstream(format!(
            "expected array in '{name}' envelope, got {}",
            value_kind(&other)
        ))),
    }
}

// Normalizes single-object MAGMA envelopes, treating explicit `null`, empty `{}`/`[]`,
// and `{ "success": true }` without `data` as `None`.
fn extract_object(val: Value) -> AppResult<Option<Value>> {
    match val {
        Value::Null => Ok(None),
        Value::Array(items) => extract_first_object(items),
        Value::Object(mut map) => {
            check_envelope_error(&map)?;

            if let Some(data) = map.remove("data") {
                return extract_object_from_inner(data);
            }

            if let Some(latest) = map.remove("latest") {
                return extract_object_from_inner(latest);
            }

            if map.get("success") == Some(&Value::Bool(true)) || map.is_empty() {
                return Ok(None);
            }

            Ok(Some(Value::Object(map)))
        }
        other => Err(AppError::Upstream(format!(
            "expected magma object or envelope, got {}",
            value_kind(&other)
        ))),
    }
}

fn extract_object_from_inner(inner: Value) -> AppResult<Option<Value>> {
    match inner {
        Value::Null => Ok(None),
        Value::Array(items) => extract_first_object(items),
        Value::Object(mut map) => {
            if let Some(nested) = map.remove("data") {
                return match nested {
                    Value::Null => Ok(None),
                    Value::Array(items) => extract_first_object(items),
                    Value::Object(obj) if obj.is_empty() => Ok(None),
                    Value::Object(obj) => Ok(Some(Value::Object(obj))),
                    other => Err(AppError::Upstream(format!(
                        "expected object in nested 'data.data' envelope, got {}",
                        value_kind(&other)
                    ))),
                };
            }

            if map.is_empty() {
                return Ok(None);
            }

            Ok(Some(Value::Object(map)))
        }
        other => Err(AppError::Upstream(format!(
            "expected object in envelope payload, got {}",
            value_kind(&other)
        ))),
    }
}

fn extract_first_object(items: Vec<Value>) -> AppResult<Option<Value>> {
    match items.into_iter().next() {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) if map.is_empty() => Ok(None),
        Some(Value::Object(map)) => Ok(Some(Value::Object(map))),
        Some(other) => Err(AppError::Upstream(format!(
            "expected object item in magma array envelope, got {}",
            value_kind(&other)
        ))),
    }
}

fn deserialize_items<T: DeserializeOwned>(items: Vec<Value>, kind: &'static str) -> Vec<T> {
    let mut parsed = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        if item.as_object().is_none_or(Map::is_empty) {
            tracing::warn!(
                kind,
                index,
                value_type = value_kind(&item),
                "skipping malformed magma item: expected non-empty object"
            );
            continue;
        }
        match serde_json::from_value::<T>(item) {
            Ok(value) => parsed.push(value),
            Err(err) => {
                tracing::warn!(kind, index, error = %err, "skipping malformed magma item");
            }
        }
    }
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_1_raw_array_parses_volcano_and_var_lists() {
        let volcanoes_payload = json!([
            {
                "ga_code": "MER",
                "smithsonian_id": 263250,
                "ga_nama_gapi": "Merapi",
                "ga_kab_gapi": "Sleman",
                "ga_prov_gapi": "DI Yogyakarta",
                "ga_elev_gapi": 2968,
                "ga_lon_gapi": 110.442,
                "ga_lat_gapi": -7.542,
                "ga_status": 3,
                "has_vona": true,
                "since": { "date": "2026-07-14", "timezone_type": 7 }
            },
            {
                "ga_code": "AGU",
                "smithsonian_id": null,
                "ga_nama_gapi": "Agung",
                "ga_kab_gapi": null,
                "ga_prov_gapi": "Bali",
                "ga_elev_gapi": 3142.0,
                "ga_lon_gapi": 115.508,
                "ga_lat_gapi": -8.342,
                "ga_status": 1,
                "has_vona": false
            }
        ]);

        let volcanoes = parse_volcano_list(volcanoes_payload).expect("valid raw volcano array");
        assert_eq!(volcanoes.len(), 2);
        assert_eq!(volcanoes[0].ga_code, "MER");
        assert_eq!(volcanoes[0].ga_status, 3);
        assert!(volcanoes[0].has_vona);
        assert_eq!(volcanoes[1].ga_code, "AGU");
        assert_eq!(volcanoes[1].smithsonian_id, None);
        assert_eq!(volcanoes[1].ga_kab_gapi, None);

        let var_payload = json!([
            {
                "gunung_api": {
                    "code": "LEW",
                    "nama": "Ili Lewotolok",
                    "status": 2,
                    "koordinat": { "latitude": -8.272, "longitude": 123.505 },
                    "elevation": 1423.0
                },
                "laporan_terakhir": {
                    "noticenumber": "202612042400",
                    "tanggal": "2026-12-04",
                    "klimatologi": { "deskripsi": "Angin lemah ke barat." },
                    "rekomendasi": null
                }
            }
        ]);

        let vars = parse_var_list(var_payload).expect("valid raw var array");
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].gunung_api.code, "LEW");
        let report = vars[0]
            .laporan_terakhir
            .as_ref()
            .expect("present var report");
        assert!(report.rekomendasi.is_empty());
    }

    #[test]
    fn envelope_2_laravel_resource_parses_ven_vona_ground_movement_and_press_releases() {
        let ven_payload = json!({
            "data": [
                {
                    "id": "1ab9e0cb-575f-490c-b082-2aa1954d4554",
                    "code_ga": "SMR",
                    "nama_gunung_api": "Semeru",
                    "latitude": -8.108,
                    "longitude": 112.92,
                    "elevation": 3676.0,
                    "tingkat_aktivitas": "Level III (Siaga)",
                    "rekomendasi": null,
                    "iso_datetime": "2026-12-05T05:39:00Z"
                }
            ],
            "links": { "first": "https://vsi.esdm.go.id/data/api/v2/volcano/ven?page=1" },
            "meta": { "current_page": 1, "last_page": 4, "per_page": 15, "total": 52 }
        });
        let vens = parse_ven_list(ven_payload).expect("valid laravel resource ven");
        assert_eq!(vens.len(), 1);
        assert_eq!(vens[0].code_ga, "SMR");
        assert_eq!(vens[0].rekomendasi, None);

        let vona_payload = json!({
            "data": [
                {
                    "uuid": "0f1ce343-6e7d-4901-a279-15d81659b6ea",
                    "noticenumber": "2026SMR2280",
                    "issued_utc": "2026-12-05T05:39:00Z",
                    "code_id": "SMR",
                    "smithsonian_id": 263300,
                    "volcano": "Semeru",
                    "cu_code": "ORANGE",
                    "prev_code": null,
                    "vch_summit": 2876.0,
                    "vch_asl": 800,
                    "vch_other": "",
                    "description": "Best estimate of ash-cloud top is around 4476 M above sea level.",
                    "volcano_information": {
                        "code": "SMR",
                        "name": "Semeru",
                        "latitude": -8.108,
                        "longitude": 112.92,
                        "elevation": 3676.0
                    }
                }
            ],
            "links": {},
            "meta": { "current_page": 1 }
        });
        let vonas = parse_vona_list(vona_payload).expect("valid laravel resource vona");
        assert_eq!(vonas.len(), 1);
        assert_eq!(vonas[0].noticenumber, "2026SMR2280");
        assert_eq!(vonas[0].prev_code, None);
        assert_eq!(vonas[0].vch_asl, Some(800.0));

        let gm_payload = json!({
            "data": [
                {
                    "id": "fa0de4c1-f277-4a9f-9d0f-722688429466",
                    "judul": "Laporan Penyelidikan Gerakan Tanah di Kecamatan Talaga",
                    "latitude": -7.016005,
                    "longitude": 108.281668,
                    "iso_datetime": "2026-04-18T03:09:00+07:00",
                    "provinsi": "JAWA BARAT",
                    "kabupaten_kota": "KABUPATEN MAJALENGKA",
                    "kecamatan": "TALAGA",
                    "deskripsi": "Ringkasan laporan...",
                    "kerentanan": null,
                    "rekomendasi": null
                }
            ],
            "links": {},
            "meta": { "current_page": 1 }
        });
        let gms = parse_ground_movements(gm_payload).expect("valid laravel resource gm");
        assert_eq!(gms.len(), 1);
        assert_eq!(gms[0].id, "fa0de4c1-f277-4a9f-9d0f-722688429466");
        assert_eq!(gms[0].kerentanan, None);
        assert_eq!(gms[0].rekomendasi, None);

        let press_payload = json!({
            "data": [
                {
                    "id": "38479f1c-a8ca-4716-9b48-42881c558061",
                    "title": "KONFIRMASI VIDEO HOAKS G. ANAK KRAKATAU",
                    "route": "konfirmasi-video-hoaks-g-anak-krakatau",
                    "letter_number": "1159.Lap/GL.03/BGL/2026",
                    "date": "2026-07-04T18:31:00Z",
                    "author": "PVMBG",
                    "volcano": { "code": "KRA", "name": "Anak Krakatau" },
                    "thumbnail": null,
                    "detail_url": "https://vsi.esdm.go.id/press-release/konfirmasi-video-hoaks-g-anak-krakatau"
                }
            ],
            "links": {},
            "meta": { "current_page": 1 }
        });
        let releases = parse_press_releases(press_payload).expect("valid press releases");
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].route, "konfirmasi-video-hoaks-g-anak-krakatau");
        assert_eq!(
            releases[0].volcano.as_ref().map(|v| v.code.as_str()),
            Some("KRA")
        );
        assert_eq!(releases[0].content, None);
    }

    #[test]
    fn envelope_3_legacy_flat_paginator_parses_var_filter() {
        let payload = json!({
            "current_page": 1,
            "from": 1,
            "last_page": 2,
            "per_page": 15,
            "to": 1,
            "total": 16,
            "data": [
                {
                    "gunung_api": {
                        "code": "KRA",
                        "nama": "Anak Krakatau",
                        "status": 3,
                        "koordinat": { "latitude": -6.102, "longitude": 105.423 },
                        "elevation": 157.0
                    },
                    "laporan_terakhir": {
                        "noticenumber": "202607141200",
                        "tanggal": "2026-07-14",
                        "rekomendasi": "1. Stay outside 5 km radius.\n2. Follow local guidance."
                    }
                }
            ]
        });

        let vars = parse_var_list(payload).expect("valid legacy flat paginator");
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].gunung_api.code, "KRA");
        assert_eq!(vars[0].gunung_api.status, 3);
        let report = vars[0]
            .laporan_terakhir
            .as_ref()
            .expect("present var report");
        assert_eq!(report.rekomendasi.len(), 2);
    }

    #[test]
    fn envelope_4_nested_zero_based_data_data_parses_visual_cameras_with_nulls() {
        let payload = json!({
            "success": true,
            "data": {
                "total": 78,
                "offset": 0,
                "limit": 10,
                "data": [
                    {
                        "id": "AMB:PAMB:CCTV:0",
                        "volcano_code": "AMB",
                        "volcano_name": "Ambang",
                        "station": "PAMB",
                        "sensor": "CCTV",
                        "captured_at": null,
                        "urls": null
                    },
                    {
                        "id": "KRA:LV93:CCTV:0",
                        "volcano_code": "KRA",
                        "volcano_name": "Anak Krakatau",
                        "station": "LV93",
                        "sensor": "CCTV",
                        "captured_at": "2026-11-04T10:32:16Z",
                        "urls": ["https://vsi.esdm.go.id/outpost-hub/visual-images/render/frame.jpg"]
                    }
                ]
            }
        });

        let cameras = parse_visual_cameras(payload).expect("valid nested data.data");
        assert_eq!(cameras.len(), 2);
        assert_eq!(cameras[0].id, "AMB:PAMB:CCTV:0");
        assert_eq!(cameras[0].captured_at, None);
        assert!(cameras[0].urls.is_empty());
        assert_eq!(
            cameras[1].captured_at.as_deref(),
            Some("2026-11-04T10:32:16Z")
        );
        assert_eq!(cameras[1].urls.len(), 1);

        let empty_nested = json!({
            "success": true,
            "data": { "total": 0, "offset": 0, "limit": 10, "data": null }
        });
        assert!(
            parse_visual_cameras(empty_nested)
                .expect("null nested data.data")
                .is_empty()
        );
    }

    #[test]
    fn envelope_5_success_data_parses_single_objects_areas_and_my_location() {
        let ven_latest = json!({
            "success": true,
            "data": {
                "id": "1ab9e0cb-575f-490c-b082-2aa1954d4554",
                "code_ga": "SMR",
                "nama_gunung_api": "Semeru",
                "iso_datetime": "2026-12-05T05:39:00Z"
            }
        });
        let ven = parse_ven_latest(ven_latest)
            .expect("valid ven latest")
            .expect("present ven latest");
        assert_eq!(ven.code_ga, "SMR");

        let vona_latest = json!({
            "success": true,
            "data": {
                "uuid": "0f1ce343-6e7d-4901-a279-15d81659b6ea",
                "noticenumber": "2026SMR2282",
                "code_id": "SMR",
                "volcano": "Semeru",
                "cu_code": "ORANGE"
            }
        });
        let vona = parse_vona_latest(vona_latest)
            .expect("valid vona latest")
            .expect("present vona latest");
        assert_eq!(vona.noticenumber, "2026SMR2282");

        let press_detail = json!({
            "success": true,
            "data": {
                "id": "38479f1c-a8ca-4716-9b48-42881c558061",
                "title": "Detail Release",
                "route": "detail-release",
                "content": "<p>Sanitize later</p>"
            }
        });
        let detail = parse_press_release_detail(press_detail)
            .expect("valid press release detail")
            .expect("present press release detail");
        assert_eq!(detail.content.as_deref(), Some("<p>Sanitize later</p>"));

        let areas_payload = json!({
            "success": true,
            "data": [
                { "id": "11", "name": "ACEH" },
                { "id": "34", "name": "DI YOGYAKARTA" }
            ]
        });
        let areas = parse_areas(areas_payload).expect("valid areas");
        assert_eq!(areas.len(), 2);
        assert_eq!(areas[1].id, "34");
        assert_eq!(areas[1].name, "DI YOGYAKARTA");

        let location_payload = json!({
            "success": true,
            "data": {
                "provinsi": "JAWA TENGAH",
                "kab_kota": "MAGELANG",
                "volcano": { "namobj": "MERAPI", "indga": 3, "remark": "KRB III" },
                "volcano_advisory": {
                    "namobj": "Pemodelan Lahar",
                    "indga": 0,
                    "remark": "Survei deliniasi akurat masih berlangsung"
                },
                "ground_movement": {
                    "unsur": "Tinggi",
                    "keterangan": "Zona kerentanan tinggi",
                    "wilayah": "Jawa Tengah",
                    "zona": "004"
                },
                "earthquake": { "kelas": "Rendah" },
                "tsunami": null
            }
        });
        let loc = parse_my_location(location_payload).expect("valid my-location");
        assert_eq!(loc.provinsi.as_deref(), Some("JAWA TENGAH"));
        assert_eq!(loc.volcano.as_ref().and_then(|v| v.indga), Some(3));
        assert_eq!(loc.volcano_advisory.as_ref().and_then(|v| v.indga), Some(0));
        assert!(loc.earthquake.is_some());
        assert!(loc.tsunami.is_none());
    }

    #[test]
    fn single_object_success_with_null_or_empty_data_returns_none_or_default() {
        let null_payload = json!({ "success": true, "data": null });

        assert!(
            parse_ven_latest(null_payload.clone())
                .expect("ven null data")
                .is_none()
        );
        assert!(
            parse_vona_latest(null_payload.clone())
                .expect("vona null data")
                .is_none()
        );
        assert!(
            parse_press_release_detail(null_payload.clone())
                .expect("press release null data")
                .is_none()
        );
        assert!(
            parse_areas(null_payload.clone())
                .expect("areas null data")
                .is_empty()
        );

        let default_loc = parse_my_location(null_payload).expect("my-location null data");
        assert!(default_loc.provinsi.is_none());
        assert!(default_loc.kab_kota.is_none());
        assert!(default_loc.volcano.is_none());
        assert!(default_loc.volcano_advisory.is_none());
        assert!(default_loc.ground_movement.is_none());
        assert!(default_loc.earthquake.is_none());
        assert!(default_loc.tsunami.is_none());

        assert!(
            parse_ven_latest(json!({ "success": true, "data": [] }))
                .expect("php empty array")
                .is_none()
        );
        assert!(
            parse_vona_latest(json!({ "success": true, "data": {} }))
                .expect("empty data object")
                .is_none()
        );
        assert!(
            parse_press_release_detail(json!({ "data": null }))
                .expect("bare data null")
                .is_none()
        );
    }

    #[test]
    fn envelope_6_custom_latest_wrapper_and_null_fallbacks() {
        let dashboard_list = json!({
            "url": "https://vsi.esdm.go.id",
            "latest": [
                {
                    "ga_code": "SMR",
                    "ga_nama_gapi": "Semeru",
                    "ga_status": 3,
                    "has_vona": true
                }
            ]
        });
        let volcanoes = parse_volcano_list(dashboard_list).expect("latest array wrapper");
        assert_eq!(volcanoes.len(), 1);
        assert_eq!(volcanoes[0].ga_code, "SMR");

        let latest_single = json!({
            "url": "https://vsi.esdm.go.id",
            "latest": {
                "id": "ven-99",
                "code_ga": "MER",
                "nama_gunung_api": "Merapi"
            }
        });
        let ven = parse_ven_latest(latest_single)
            .expect("latest single wrapper")
            .expect("present ven");
        assert_eq!(ven.id, "ven-99");

        assert!(
            parse_ground_movements(json!({ "data": null }))
                .expect("data null list")
                .is_empty()
        );
        assert!(
            parse_volcano_list(json!({ "url": "", "latest": null }))
                .expect("latest null list")
                .is_empty()
        );
    }

    #[test]
    fn skips_malformed_items_without_failing_snapshot() {
        let payload = json!({
            "data": [
                {
                    "id": "valid-1",
                    "judul": "Kejadian Gerakan Tanah di Sleman",
                    "latitude": -7.75,
                    "longitude": 110.35,
                    "kerentanan": null,
                    "rekomendasi": null
                },
                null,
                {},
                "unexpected-string-entry",
                {
                    "id": "broken-lat",
                    "judul": "Corrupted numeric field",
                    "latitude": "not-a-float"
                },
                {
                    "id": "valid-2",
                    "judul": "Kejadian Gerakan Tanah di Lumajang",
                    "latitude": -8.13,
                    "longitude": 113.22,
                    "kerentanan": "Tinggi",
                    "rekomendasi": "Hindari lereng curam"
                }
            ]
        });

        let items = parse_ground_movements(payload).expect("should skip malformed items");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "valid-1");
        assert_eq!(items[1].id, "valid-2");
    }

    #[test]
    fn rejects_upstream_error_and_invalid_envelope_shapes() {
        let rate_limited = json!({
            "success": false,
            "message": "Too many requests, please try again shortly"
        });
        let err = parse_my_location(rate_limited).expect_err("success=false must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("Too many requests"));

        let unauth = json!({ "message": "Unauthenticated." });
        let err = parse_ven_latest(unauth).expect_err("error message envelope must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("Unauthenticated."));

        let missing_keys = json!({ "unexpected": 42 });
        let err = parse_volcano_list(missing_keys).expect_err("unknown list envelope must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");

        let primitive = json!("raw-html-error-page");
        let err = parse_vona_list(primitive).expect_err("primitive payload must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");

        let corrupt_single = json!({
            "success": true,
            "data": { "id": "ven-bad", "latitude": "not-a-number" }
        });
        let err = parse_ven_latest(corrupt_single).expect_err("corrupt single item must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");

        let error_string = json!({ "error": "service unavailable" });
        let err = parse_my_location(error_string).expect_err("error string must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("service unavailable"));

        let error_object = json!({ "error": { "message": "gateway timeout" } });
        let err = parse_my_location(error_object).expect_err("nested error object must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("gateway timeout"));

        let message_with_null_data = json!({
            "message": "Rate limit exceeded",
            "data": null
        });
        let err = parse_my_location(message_with_null_data.clone())
            .expect_err("message with null data must error on my-location");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("Rate limit exceeded"));
        let err = parse_areas(message_with_null_data)
            .expect_err("message with null data must error on list");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");

        let numeric_success = json!({ "success": 0 });
        let err = parse_my_location(numeric_success).expect_err("non-bool success must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");

        let numeric_success_with_err = json!({
            "success": 0,
            "error": { "message": "invalid token" }
        });
        let err = parse_volcano_list(numeric_success_with_err)
            .expect_err("success=0 with error.message must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
        assert!(err.to_string().contains("invalid token"));

        let validation_errors = json!({
            "errors": { "lat": ["must be between -11.5 and 6.5"] }
        });
        let err = parse_my_location(validation_errors).expect_err("non-empty errors must error");
        assert_eq!(err.error_code(), "UPSTREAM_ERROR");
    }
}
