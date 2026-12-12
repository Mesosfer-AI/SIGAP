#[cfg(test)]
use crate::models::region::{ShelterItem, SimulationScenario};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use geojson::{Feature, FeatureCollection, Geometry, feature::Id as GeoJsonId};
use serde_json::{Map, Value, json};

use crate::core::error::{AppError, AppResult};
use crate::hazard::geometry::{
    circle_polygon, is_in_bbox, point_buffer_polygon, sector_wedge_polygon,
};
use crate::hazard::krb::official_krb_zones;
use crate::hazard::parser::{
    ExtractedVolcanoZones, GroundMovementClass, ParsedAshPlume, classify_ground_movement,
    extract_volcano_zones, parse_vona_ash_plume, volcano_status_label,
};
use crate::hazard::sanitizer::html_to_plain_text;
use crate::models::magma::{
    CapAlertDetail, GroundMovementItem, PressReleaseItem, VarItem, VenItem, VisualCameraItem,
    VolcanoItem, VonaItem,
};
use crate::models::region::{RegionDefinition, RegionPackManifest};
use crate::models::snapshot::{
    AdvisoriesAndPress, HazardType, PressReleaseSummary, RoutingAction, UnifiedHazardSnapshot,
    VisualCameraSummary, VolcanoSummary,
};

const SNAPSHOT_SOURCE: &str = "MAGMA Indonesia Open API v2 (PVMBG)";
const PACK_VERSION: &str = "2026.12.1";
const CIRCLE_STEPS: usize = 32;
const SECTOR_STEPS: usize = 16;
const BUFFER_STEPS: usize = 24;
const LANDSLIDE_BUFFER_M: f64 = 400.0;
const RELOCATION_BUFFER_M: f64 = 200.0;
const VONA_SOFT_PENALTY: f64 = 5.0;
const LOW_STATUS_RADIUS_PENALTY: f64 = 2.5;
const PRESS_SUMMARY_MAX_CHARS: usize = 280;
const MAX_PRESS_RELEASES: usize = 10;
const INACTIVE_CAMERA_LABEL: &str = "Kamera tidak aktif";
const ACTIVE_CAMERA_LABEL: &str = "Tangkapan terakhir";

#[derive(Debug, Clone, Default)]
pub struct SnapshotInputs {
    pub volcanoes: Vec<VolcanoItem>,
    pub vars: Vec<VarItem>,
    pub vens: Vec<VenItem>,
    pub vonas: Vec<VonaItem>,
    pub cap_alerts: Vec<CapAlertDetail>,
    pub ground_movements: Vec<GroundMovementItem>,
    pub visual_cameras: Vec<VisualCameraItem>,
    pub press_releases: Vec<PressReleaseItem>,
}

pub fn supported_regions() -> Vec<RegionDefinition> {
    vec![
        RegionDefinition {
            region_id: "merapi".to_owned(),
            name: "Kawasan G. Merapi (Sleman - Magelang - Boyolali - Klaten)".to_owned(),
            volcano_code: "MER".to_owned(),
            smithsonian_id: 263250,
            center_lat: -7.542,
            center_lng: 110.446,
            bbox: [110.10, -7.85, 110.75, -7.25],
            version: PACK_VERSION.to_owned(),
            pmtiles_bytes: 24_500_000,
            graph_bytes: 3_800_000,
            shelters_count: 15,
        },
        RegionDefinition {
            region_id: "semeru".to_owned(),
            name: "Kawasan G. Semeru (Lumajang - Malang)".to_owned(),
            volcano_code: "SMR".to_owned(),
            smithsonian_id: 263300,
            center_lat: -8.108,
            center_lng: 112.920,
            bbox: [112.60, -8.45, 113.30, -7.80],
            version: PACK_VERSION.to_owned(),
            pmtiles_bytes: 22_400_000,
            graph_bytes: 3_400_000,
            shelters_count: 15,
        },
    ]
}

pub fn supported_regions_in_dir(pack_dir: &Path) -> Vec<RegionDefinition> {
    let mut regions = supported_regions();
    if let Ok(entries) = std::fs::read_dir(pack_dir) {
        let mut additional: Vec<_> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name();
                let id = name.to_str()?.strip_suffix(".region.json")?;
                let region = load_region_definition(id, pack_dir)?;
                crate::hazard::krb::additional_region_krb(&region, pack_dir)?;
                Some(region)
            })
            .collect();
        additional.sort_by(|a, b| a.name.cmp(&b.name));
        for region in additional {
            if !regions.iter().any(|item| {
                item.region_id == region.region_id
                    || item.volcano_code.eq_ignore_ascii_case(&region.volcano_code)
            }) {
                regions.push(region);
            }
        }
    }
    for region in &mut regions {
        region.pmtiles_bytes = 0;
        region.graph_bytes = 0;
        let pmtiles_path = pack_dir.join(format!("{}.pmtiles", region.region_id));
        if let Ok(meta) = std::fs::metadata(&pmtiles_path)
            && meta.is_file()
        {
            region.pmtiles_bytes = meta.len();
        }
        let graph_path = road_graph_path(pack_dir, &region.region_id);
        if let Ok(meta) = std::fs::metadata(&graph_path)
            && meta.is_file()
        {
            region.graph_bytes = meta.len();
        }
    }
    regions
}

pub fn find_region(region_id: &str) -> Option<RegionDefinition> {
    let normalized = normalize_region_id(region_id);
    supported_regions()
        .into_iter()
        .find(|region| region.region_id == normalized)
}

pub fn find_region_in_dir(region_id: &str, pack_dir: &Path) -> Option<RegionDefinition> {
    find_region(region_id).or_else(|| {
        let region = load_region_definition(&normalize_region_id(region_id), pack_dir)?;
        crate::hazard::krb::additional_region_krb(&region, pack_dir)?;
        Some(region)
    })
}

fn load_region_definition(id: &str, pack_dir: &Path) -> Option<RegionDefinition> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
    {
        return None;
    }
    let path = pack_dir.join(format!("{id}.region.json"));
    if std::fs::metadata(&path).ok()?.len() > 16_384 {
        return None;
    }
    let region: RegionDefinition = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let [west, south, east, north] = region.bbox;
    if region.region_id != id
        || region.name.trim().is_empty()
        || region.version.trim().is_empty()
        || region.volcano_code.is_empty()
        || !region
            .volcano_code
            .bytes()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
        || !is_in_bbox(region.center_lat, region.center_lng, region.bbox)
        || west >= east
        || south >= north
        || !crate::hazard::geometry::is_in_indonesia_bbox(south, west)
        || !crate::hazard::geometry::is_in_indonesia_bbox(north, east)
    {
        return None;
    }
    for extension in ["graph.json", "krb.geojson"] {
        let meta = std::fs::metadata(pack_dir.join(format!("{id}.{extension}"))).ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
    }
    Some(region)
}

#[cfg(test)]
pub fn shelters_for_region(region_id: &str) -> Vec<ShelterItem> {
    match normalize_region_id(region_id).as_str() {
        "merapi" => merapi_shelters(),
        "semeru" => semeru_shelters(),
        _ => Vec::new(),
    }
}

pub fn build_region_pack_manifest(region_id: &str, pack_dir: &Path) -> Option<RegionPackManifest> {
    let region = find_region_in_dir(region_id, pack_dir)?;
    let pmtiles_path = pack_dir.join(format!("{}.pmtiles", region.region_id));
    let pmtiles_available_locally = pmtiles_path.is_file();
    let pmtiles_url = format!("/packs/{}.pmtiles", region.region_id);
    let shelters = Vec::new();
    let (road_graph, graph_available_locally) =
        load_road_graph_with_source(&region.region_id, pack_dir);
    let road_graph_sample = (*road_graph).clone();

    let notes =
        "Regional road graph and official hazard zones for offline zone-exit routing.".to_owned();

    Some(RegionPackManifest {
        region_id: region.region_id.clone(),
        version: region.version,
        generated_at: Utc::now(),
        bbox: region.bbox,
        pmtiles_url,
        pmtiles_available_locally,
        graph_available_locally,
        shelters,
        road_graph_sample,
        official_krb_zones: official_krb_zones(&region.region_id, pack_dir),
        notes,
    })
}

#[cfg(test)]
pub fn simulation_scenarios(region_id: &str) -> Option<Vec<SimulationScenario>> {
    let region = find_region(region_id)?;
    let id = &region.region_id;
    let is_merapi = id == "merapi";

    let (sector_bearing, sector_half_angle, sector_radius_km, sector_label) = if is_merapi {
        (
            210.0,
            25.0,
            8.0,
            "Selatan-Barat Daya (Kali Boyong - Bebeng)",
        )
    } else {
        (135.0, 20.0, 15.0, "Tenggara (Besuk Kobokan)")
    };

    let (ash_bearing, ash_radius_km, ash_dir, ash_summit_m, ash_asl_m) = if is_merapi {
        (180.0, 16.0, "south", 2000.0, 4930.0)
    } else {
        (150.0, 18.0, "south-southeast", 2500.0, 6176.0)
    };

    let (bridge_lat, bridge_lng, bridge_name) = if is_merapi {
        (
            -7.624,
            110.427,
            "Jembatan Kali Kuning (Jl. Kaliurang KM 18)",
        )
    } else {
        (
            -8.210,
            113.005,
            "Jembatan Gladak Perak (Jalur Lintas Selatan)",
        )
    };

    let eruption_features = vec![
        make_feature(
            format!("sim-{id}-eruption-radius-5km"),
            circle_polygon(region.center_lat, region.center_lng, 5.0, CIRCLE_STEPS),
            json!({
                "hazard_type": HazardType::VolcanoExclusionRadius,
                "routing_action": RoutingAction::HardBlock,
                "penalty_multiplier": Value::Null,
                "severity": "CRITICAL",
                "title": format!("Simulasi Level IV: Radius Eksklusi 5 km ({})", region.volcano_code),
                "radius_km": 5.0,
                "source_endpoint": "simulation",
                "is_simulated": true
            }),
        ),
        make_feature(
            format!("sim-{id}-eruption-lahar-sector"),
            sector_wedge_polygon(
                region.center_lat,
                region.center_lng,
                sector_bearing,
                sector_half_angle,
                sector_radius_km,
                SECTOR_STEPS,
            ),
            json!({
                "hazard_type": HazardType::VolcanoSectorHazard,
                "routing_action": RoutingAction::HardBlock,
                "penalty_multiplier": Value::Null,
                "severity": "CRITICAL",
                "title": format!("Simulasi Aliran Lahar & Awan Panas Sektor {sector_label}"),
                "sector_label": sector_label,
                "bearing_deg": sector_bearing,
                "half_angle_deg": sector_half_angle,
                "radius_km": sector_radius_km,
                "source_endpoint": "simulation",
                "is_simulated": true
            }),
        ),
    ];

    let ash_features = vec![make_feature(
        format!("sim-{id}-vona-red-plume"),
        sector_wedge_polygon(
            region.center_lat,
            region.center_lng,
            ash_bearing,
            30.0,
            ash_radius_km,
            SECTOR_STEPS,
        ),
        json!({
            "hazard_type": HazardType::VonaAshPlume,
            "routing_action": RoutingAction::SoftPenalty,
            "penalty_multiplier": VONA_SOFT_PENALTY,
            "severity": "HIGH",
            "vona_color": "RED",
            "title": format!("Simulasi VONA RED: Sebaran Abu Vulkanik ke Arah {ash_dir}"),
            "ash_direction": ash_dir,
            "ash_height_above_summit_m": ash_summit_m,
            "ash_height_asl_m": ash_asl_m,
            "bearing_deg": ash_bearing,
            "reach_km": ash_radius_km,
            "source_endpoint": "simulation",
            "is_simulated": true
        }),
    )];

    let landslide_features = vec![make_feature(
        format!("sim-{id}-bridge-landslide-400m"),
        point_buffer_polygon(bridge_lat, bridge_lng, LANDSLIDE_BUFFER_M, BUFFER_STEPS),
        json!({
            "hazard_type": HazardType::GroundMovement,
            "routing_action": RoutingAction::HardBlock,
            "penalty_multiplier": Value::Null,
            "severity": "CRITICAL",
            "title": format!("Simulasi Longsor Memutus {bridge_name}"),
            "buffer_radius_m": LANDSLIDE_BUFFER_M,
            "source_endpoint": "simulation",
            "is_simulated": true
        }),
    )];

    Some(vec![
        SimulationScenario {
            scenario_id: format!("{id}-eruption-lv4"),
            region_id: id.clone(),
            title: "Erupsi Level IV & Perluasan Aliran Lahar".to_owned(),
            description: format!(
                "Menyimulasikan kenaikan status ke Level IV (Awas) dengan perluasan radius eksklusi puncak 5 km dan koridor lahar sektor {sector_label}."
            ),
            is_simulated: true,
            hazard_polygons: feature_collection_value(eruption_features),
        },
        SimulationScenario {
            scenario_id: format!("{id}-vona-red-shift"),
            region_id: id.clone(),
            title: "Pergeseran Sebaran Abu Vulkanik VONA RED".to_owned(),
            description: format!(
                "Menyimulasikan kolom abu VONA RED mengarah ke {ash_dir} melintasi koridor evakuasi utama dengan penalti rute 5x."
            ),
            is_simulated: true,
            hazard_polygons: feature_collection_value(ash_features),
        },
        SimulationScenario {
            scenario_id: format!("{id}-bridge-landslide"),
            region_id: id.clone(),
            title: format!("Longsor Memutus {bridge_name}"),
            description: format!(
                "Menyimulasikan longsor aktif beradius 400 m yang memblokir total akses {bridge_name} dan memicu pengalihan jalur otomatis."
            ),
            is_simulated: true,
            hazard_polygons: feature_collection_value(landslide_features),
        },
    ])
}

pub fn build_unified_snapshot(
    region_id: &str,
    inputs: &SnapshotInputs,
) -> AppResult<UnifiedHazardSnapshot> {
    let region = find_region(region_id)
        .ok_or_else(|| AppError::NotFound(format!("unsupported region_id: {region_id}")))?;
    build_snapshot_for_region(region, inputs)
}

pub(crate) fn build_snapshot_for_region(
    region: RegionDefinition,
    inputs: &SnapshotInputs,
) -> AppResult<UnifiedHazardSnapshot> {
    let volcano = inputs.volcanoes.iter().find(|v| {
        v.ga_code.eq_ignore_ascii_case(&region.volcano_code)
            || (region.smithsonian_id > 0 && v.smithsonian_id == Some(region.smithsonian_id))
    });
    let var = inputs.vars.iter().find(|item| {
        item.gunung_api
            .code
            .eq_ignore_ascii_case(&region.volcano_code)
    });
    let latest_ven = select_latest_ven(&inputs.vens, &region.volcano_code);
    let matching_vonas = collect_sorted_vonas(&inputs.vonas, &region);
    let latest_vona = matching_vonas.first().copied();

    let volcano_name = resolve_volcano_name(&region, volcano, var, latest_ven, latest_vona);
    let status_level = resolve_status_level(volcano, var, latest_ven);
    let (volcano_lat, volcano_lng) =
        resolve_volcano_coords(&region, volcano, var, latest_ven, latest_vona);

    let matching_caps: Vec<&CapAlertDetail> = inputs
        .cap_alerts
        .iter()
        .filter(|cap| cap_matches_region(cap, &region, &volcano_name, &matching_vonas, latest_ven))
        .collect();

    let var_report = var.and_then(|v| v.laporan_terakhir.as_ref());
    let var_issued_at = var_report.and_then(|r| r.tanggal.clone());
    let var_wind_desc = var_report
        .and_then(|r| r.klimatologi.as_ref())
        .and_then(|k| k.deskripsi.as_deref());

    let recommendations = collect_recommendations(var_report, latest_ven, &matching_caps);
    let zones = extract_volcano_zones(&recommendations);

    let volcano_source_endpoint = if latest_ven.is_some() {
        "/api/v2/volcano/ven/latest"
    } else {
        "/api/v2/volcano/var"
    };
    let volcano_issued_at = latest_ven
        .and_then(|v| v.iso_datetime.clone())
        .or(var_issued_at);

    let mut features = recommendation_zone_features(
        &region.volcano_code,
        &volcano_name,
        (volcano_lat, volcano_lng),
        zones,
        status_level >= 3 || latest_ven.is_some(),
        (volcano_source_endpoint, volcano_issued_at.as_deref()),
    );

    for cap in &matching_caps {
        for (idx, circle) in cap.circles.iter().enumerate() {
            if !circle.radius_km.is_finite()
                || circle.radius_km <= 0.0
                || !is_in_bbox(circle.lat, circle.lng, region.bbox)
            {
                continue;
            }
            let title = cap
                .headline
                .as_deref()
                .map(html_to_plain_text)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "Area Peringatan CAP G. {} ({} km)",
                        volcano_name,
                        format_km_display(circle.radius_km)
                    )
                });
            features.push(make_feature(
                format!(
                    "hz-{}-cap-{}-{}",
                    region.volcano_code.to_ascii_lowercase(),
                    slugify_id(&cap.identifier),
                    idx
                ),
                circle_polygon(circle.lat, circle.lng, circle.radius_km, CIRCLE_STEPS),
                json!({
                    "hazard_type": HazardType::VolcanoExclusionRadius,
                    "routing_action": RoutingAction::HardBlock,
                    "penalty_multiplier": Value::Null,
                    "severity": "CRITICAL",
                    "cap_severity": &cap.severity,
                    "cap_identifier": &cap.identifier,
                    "title": title,
                    "radius_km": circle.radius_km,
                    "source_endpoint": "/api/public/cap",
                    "issued_at": &cap.sent,
                    "expires_at": &cap.expires,
                    "is_simulated": false
                }),
            ));
        }
    }

    if let Some((plume_vona, plume)) =
        select_vona_plume(&matching_vonas, &matching_caps, var_wind_desc)
    {
        let (apex_lat, apex_lng) = plume_vona
            .volcano_information
            .as_ref()
            .and_then(|info| Some((info.latitude?, info.longitude?)))
            .filter(|&(lat, lng)| is_in_bbox(lat, lng, region.bbox))
            .unwrap_or((volcano_lat, volcano_lng));
        let vona_color = normalize_vona_color(&plume_vona.cu_code);

        features.push(make_feature(
            format!("hz-{}-vona-ash", region.volcano_code.to_ascii_lowercase()),
            sector_wedge_polygon(
                apex_lat,
                apex_lng,
                plume.bearing_deg,
                plume.half_angle_deg,
                plume.reach_km,
                SECTOR_STEPS,
            ),
            json!({
                "hazard_type": HazardType::VonaAshPlume,
                "routing_action": RoutingAction::SoftPenalty,
                "penalty_multiplier": VONA_SOFT_PENALTY,
                "severity": "HIGH",
                "vona_color": &vona_color,
                "noticenumber": &plume_vona.noticenumber,
                "title": format!(
                    "Estimasi Sebaran Abu Vulkanik ke Arah {} (VONA)",
                    plume.direction_label
                ),
                "ash_direction": &plume.direction_label,
                "ash_height_above_summit_m": plume.ash_height.as_ref().map(|h| h.above_summit_m),
                "ash_height_asl_m": plume.ash_height.as_ref().map(|h| h.asl_m),
                "ash_height_source": plume.ash_height.as_ref().map(|h| h.source),
                "bearing_deg": plume.bearing_deg,
                "reach_km": plume.reach_km,
                "source_endpoint": "/api/v2/volcano/vona",
                "issued_at": &plume_vona.issued_utc,
                "is_simulated": false
            }),
        ));
    }

    append_ground_movement_features(&mut features, &inputs.ground_movements, region.bbox);

    let optional_nonempty = |value: &str| {
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    };
    let (vona_color, vona_notice_id) = latest_vona
        .and_then(|v| {
            normalize_vona_color(&v.cu_code).map(|color| {
                let notice_id = optional_nonempty(&v.noticenumber)
                    .or_else(|| optional_nonempty(&v.uuid))
                    .or_else(|| v.issued_utc.as_deref().and_then(optional_nonempty));
                (Some(color), notice_id)
            })
        })
        .or_else(|| {
            matching_caps.iter().find_map(|c| {
                c.aviation_color_code
                    .as_deref()
                    .and_then(normalize_vona_color)
                    .map(|color| (Some(color), optional_nonempty(&c.identifier)))
            })
        })
        .unwrap_or_default();

    let generated_at = Utc::now();
    let snapshot_id = format!(
        "{}-{}",
        region.region_id,
        generated_at.format("%Y-%m-%dT%H:%M:%SZ")
    );

    let advisories_and_press = AdvisoriesAndPress {
        press_releases: build_press_summaries(&inputs.press_releases, &region, &volcano_name),
        visual_cameras: build_camera_summaries(&inputs.visual_cameras, &region.volcano_code),
    };

    Ok(UnifiedHazardSnapshot {
        snapshot_id,
        region_id: region.region_id,
        generated_at,
        source: SNAPSHOT_SOURCE.to_owned(),
        uses_reported_inputs: true,
        volcano_summary: VolcanoSummary {
            ga_code: region.volcano_code,
            smithsonian_id: volcano
                .and_then(|v| v.smithsonian_id)
                .or_else(|| (region.smithsonian_id > 0).then_some(region.smithsonian_id)),
            name: volcano_name,
            status_level,
            status_label: volcano_status_label(status_level).to_owned(),
            vona_color,
            vona_notice_id,
            last_var_noticenumber: var_report.and_then(|r| r.noticenumber.clone()),
            official_recommendations: recommendations,
        },
        hazard_polygons: feature_collection_value(features),
        advisories_and_press,
    })
}

fn normalize_region_id(region_id: &str) -> String {
    region_id.trim().to_ascii_lowercase()
}

fn normalize_vona_color(code: &str) -> Option<String> {
    let trimmed = code.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_ascii_uppercase())
}

fn parse_rfc3339_utc(raw: Option<&str>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| DateTime::parse_from_rfc3339(s.trim()).ok())
        .map(|dt| dt.with_timezone(&Utc))
}

fn select_latest_ven<'a>(vens: &'a [VenItem], volcano_code: &str) -> Option<&'a VenItem> {
    let mut best: Option<(Option<DateTime<Utc>>, &'a VenItem)> = None;
    for ven in vens
        .iter()
        .filter(|v| v.code_ga.eq_ignore_ascii_case(volcano_code))
    {
        let ts = parse_rfc3339_utc(ven.iso_datetime.as_deref());
        let is_newer = match &best {
            None => true,
            Some((best_ts, _)) => match (ts, best_ts) {
                (Some(a), Some(b)) => a > *b,
                (Some(_), None) => true,
                _ => false,
            },
        };
        if is_newer {
            best = Some((ts, ven));
        }
    }
    best.map(|(_, ven)| ven)
}

fn collect_sorted_vonas<'a>(vonas: &'a [VonaItem], region: &RegionDefinition) -> Vec<&'a VonaItem> {
    let mut indexed: Vec<(usize, Option<DateTime<Utc>>, &'a VonaItem)> = vonas
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            v.code_id.eq_ignore_ascii_case(&region.volcano_code)
                || (region.smithsonian_id > 0 && v.smithsonian_id == Some(region.smithsonian_id))
        })
        .map(|(idx, v)| (idx, parse_rfc3339_utc(v.issued_utc.as_deref()), v))
        .collect();

    indexed.sort_by(|a, b| match (b.1, a.1) {
        (Some(tb), Some(ta)) => tb.cmp(&ta).then_with(|| a.0.cmp(&b.0)),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => a.0.cmp(&b.0),
    });

    indexed.into_iter().map(|(_, _, v)| v).collect()
}

fn is_active_plume_color(color: &str) -> bool {
    matches!(color, "ORANGE" | "RED")
}

// Matches either the full identifier or an exact delimiter-bounded token (preserving hyphens for UUIDs).
fn identifier_has_token(identifier: &str, raw_target: &str) -> bool {
    let target = raw_target.trim();
    if target.is_empty() {
        return false;
    }
    if identifier.trim().eq_ignore_ascii_case(target) {
        return true;
    }
    identifier
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
        .any(|tok| tok.eq_ignore_ascii_case(target))
}

fn is_magma_notice_token(token: &str, volcano_code: &str) -> bool {
    let bytes = token.as_bytes();
    let code_len = volcano_code.len();
    if code_len == 0 || bytes.len() <= 4 + code_len {
        return false;
    }
    bytes[..4].iter().all(u8::is_ascii_digit)
        && token[4..4 + code_len].eq_ignore_ascii_case(volcano_code)
        && bytes[4 + code_len..].iter().all(u8::is_ascii_digit)
}

fn identifier_has_volcano_code(identifier: &str, volcano_code: &str) -> bool {
    let code = volcano_code.trim();
    if code.is_empty() {
        return false;
    }
    identifier
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|tok| tok.eq_ignore_ascii_case(code) || is_magma_notice_token(tok, code))
}

// Only attach a CAP alert whose identifier token-matches the VONA's notice number or UUID
// so an unrelated or prefix-colliding CAP notice cannot override a VONA height.
fn match_cap_for_vona<'a>(
    vona: &VonaItem,
    matching_caps: &[&'a CapAlertDetail],
) -> Option<&'a CapAlertDetail> {
    if !vona.noticenumber.trim().is_empty()
        && let Some(cap) = matching_caps
            .iter()
            .copied()
            .find(|c| identifier_has_token(&c.identifier, &vona.noticenumber))
    {
        return Some(cap);
    }

    if !vona.uuid.trim().is_empty()
        && let Some(cap) = matching_caps
            .iter()
            .copied()
            .find(|c| identifier_has_token(&c.identifier, &vona.uuid))
    {
        return Some(cap);
    }

    None
}

fn select_vona_plume<'a>(
    sorted_vonas: &[&'a VonaItem],
    matching_caps: &[&CapAlertDetail],
    var_wind_desc: Option<&str>,
) -> Option<(&'a VonaItem, ParsedAshPlume)> {
    let mut fallback: Option<(&'a VonaItem, ParsedAshPlume)> = None;

    for &vona in sorted_vonas {
        let cap_for_vona = match_cap_for_vona(vona, matching_caps);
        let explicit_color = normalize_vona_color(&vona.cu_code).or_else(|| {
            cap_for_vona
                .and_then(|cap| cap.aviation_color_code.as_deref())
                .and_then(normalize_vona_color)
        });
        if let Some(color) = explicit_color.as_deref()
            && !is_active_plume_color(color)
        {
            break;
        }

        if let Some(plume) = parse_vona_ash_plume(vona, cap_for_vona, var_wind_desc) {
            if plume.ash_height.is_some() {
                return Some((vona, plume));
            }
            if fallback.is_none() {
                fallback = Some((vona, plume));
            }
        }
    }

    fallback
}

fn cap_matches_region(
    cap: &CapAlertDetail,
    region: &RegionDefinition,
    volcano_name: &str,
    matching_vonas: &[&VonaItem],
    latest_ven: Option<&VenItem>,
) -> bool {
    if identifier_has_volcano_code(&cap.identifier, &region.volcano_code) {
        return true;
    }
    if matching_vonas.iter().any(|v| {
        identifier_has_token(&cap.identifier, &v.noticenumber)
            || identifier_has_token(&cap.identifier, &v.uuid)
    }) {
        return true;
    }
    if let Some(ven) = latest_ven
        && identifier_has_token(&cap.identifier, &ven.id)
    {
        return true;
    }

    let name_lower = volcano_name.to_ascii_lowercase();
    let text_matches = [&cap.headline, &cap.description, &cap.event]
        .iter()
        .any(|field| {
            field
                .as_deref()
                .is_some_and(|s| s.to_ascii_lowercase().contains(&name_lower))
        });
    if text_matches {
        return true;
    }

    cap.circles
        .iter()
        .any(|c| is_in_bbox(c.lat, c.lng, region.bbox))
}

fn resolve_volcano_name(
    region: &RegionDefinition,
    volcano: Option<&VolcanoItem>,
    var: Option<&VarItem>,
    ven: Option<&VenItem>,
    vona: Option<&VonaItem>,
) -> String {
    let candidates = [
        volcano.map(|v| v.ga_nama_gapi.as_str()),
        var.map(|v| v.gunung_api.nama.as_str()),
        ven.map(|v| v.nama_gunung_api.as_str()),
        vona.map(|v| v.volcano.as_str()),
    ];
    for candidate in candidates.into_iter().flatten() {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    match region.region_id.as_str() {
        "merapi" => "Merapi".to_owned(),
        "semeru" => "Semeru".to_owned(),
        _ => region.name.clone(),
    }
}

fn resolve_status_level(
    volcano: Option<&VolcanoItem>,
    var: Option<&VarItem>,
    ven: Option<&VenItem>,
) -> i32 {
    if let Some(level) = volcano
        .map(|v| v.ga_status)
        .filter(|&s| (1..=4).contains(&s))
    {
        return level;
    }
    if let Some(level) = var
        .map(|v| v.gunung_api.status)
        .filter(|&s| (1..=4).contains(&s))
    {
        return level;
    }
    if let Some(text) = ven.and_then(|v| v.tingkat_aktivitas.as_deref()) {
        let lower = text.to_ascii_lowercase();
        if lower.contains("level iv") || lower.contains("awas") {
            return 4;
        }
        if lower.contains("level iii") || lower.contains("siaga") {
            return 3;
        }
        if lower.contains("level ii") || lower.contains("waspada") {
            return 2;
        }
        if lower.contains("level i") || lower.contains("normal") {
            return 1;
        }
    }
    0
}

fn resolve_volcano_coords(
    region: &RegionDefinition,
    volcano: Option<&VolcanoItem>,
    var: Option<&VarItem>,
    ven: Option<&VenItem>,
    vona: Option<&VonaItem>,
) -> (f64, f64) {
    [
        volcano.and_then(|v| Some((v.ga_lat_gapi?, v.ga_lon_gapi?))),
        var.and_then(|v| v.gunung_api.koordinat.as_ref())
            .and_then(|k| Some((k.latitude?, k.longitude?))),
        ven.and_then(|v| Some((v.latitude?, v.longitude?))),
        vona.and_then(|v| v.volcano_information.as_ref())
            .and_then(|info| Some((info.latitude?, info.longitude?))),
    ]
    .into_iter()
    .flatten()
    .find(|&(lat, lng)| is_in_bbox(lat, lng, region.bbox))
    .unwrap_or((region.center_lat, region.center_lng))
}

pub(crate) fn recommendation_zone_features(
    code: &str,
    volcano_name: &str,
    (lat, lng): (f64, f64),
    zones: ExtractedVolcanoZones,
    is_hard_block: bool,
    (source_endpoint, issued_at): (&str, Option<&str>),
) -> Vec<Feature> {
    let code = code.to_ascii_lowercase();
    let mut features = Vec::new();

    if let Some(radius_km) = zones
        .circular_radius_km
        .filter(|r| r.is_finite() && *r > 0.0)
    {
        let (routing_action, penalty_multiplier, severity) = if is_hard_block {
            (RoutingAction::HardBlock, Value::Null, "CRITICAL")
        } else {
            (
                RoutingAction::SoftPenalty,
                json!(LOW_STATUS_RADIUS_PENALTY),
                "MODERATE",
            )
        };

        features.push(make_feature(
            format!("hz-{}-radius-{}km", code, format_km_slug(radius_km)),
            circle_polygon(lat, lng, radius_km, CIRCLE_STEPS),
            json!({
                "hazard_type": HazardType::VolcanoExclusionRadius,
                "routing_action": routing_action,
                "penalty_multiplier": penalty_multiplier,
                "severity": severity,
                "title": format!(
                    "Radius Bahaya Puncak G. {} ({} km)",
                    volcano_name,
                    format_km_display(radius_km)
                ),
                "radius_km": radius_km,
                "source_endpoint": source_endpoint,
                "issued_at": issued_at,
                "geometry_is_approximate": true,
                "is_simulated": false
            }),
        ));
    }

    for (idx, sector) in zones.sectors.iter().enumerate() {
        if !sector.radius_km.is_finite() || sector.radius_km <= 0.0 {
            continue;
        }
        features.push(make_feature(
            format!(
                "hz-{}-sector-{}-{}km",
                code,
                idx,
                format_km_slug(sector.radius_km)
            ),
            sector_wedge_polygon(
                lat,
                lng,
                sector.bearing_deg,
                sector.half_angle_deg,
                sector.radius_km,
                SECTOR_STEPS,
            ),
            json!({
                "hazard_type": HazardType::VolcanoSectorHazard,
                "routing_action": RoutingAction::HardBlock,
                "penalty_multiplier": Value::Null,
                "severity": "CRITICAL",
                "title": format!(
                    "Sektor Bahaya {} G. {} ({} km)",
                    sector.label,
                    volcano_name,
                    format_km_display(sector.radius_km)
                ),
                "sector_label": &sector.label,
                "bearing_deg": sector.bearing_deg,
                "half_angle_deg": sector.half_angle_deg,
                "radius_km": sector.radius_km,
                "source_endpoint": source_endpoint,
                "issued_at": issued_at,
                "geometry_is_approximate": true,
                "is_simulated": false
            }),
        ));
    }

    features
}

pub(crate) fn collect_recommendations(
    var_report: Option<&crate::models::magma::VarReport>,
    latest_ven: Option<&VenItem>,
    matching_caps: &[&CapAlertDetail],
) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    let mut push_clean = |raw: &str| {
        let cleaned = html_to_plain_text(raw);
        for line in cleaned.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
                out.push(trimmed.to_owned());
            }
        }
    };

    if let Some(report) = var_report {
        for rec in &report.rekomendasi {
            push_clean(rec);
        }
    }
    if let Some(rec) = latest_ven.and_then(|v| v.rekomendasi.as_deref()) {
        push_clean(rec);
    }
    for cap in matching_caps {
        if let Some(instruction) = cap.instruction.as_deref() {
            push_clean(instruction);
        }
    }

    out
}

fn append_ground_movement_features(
    features: &mut Vec<Feature>,
    items: &[GroundMovementItem],
    bbox: [f64; 4],
) {
    for (idx, item) in items.iter().enumerate() {
        let (Some(lat), Some(lng)) = (item.latitude, item.longitude) else {
            continue;
        };
        if !is_in_bbox(lat, lng, bbox) {
            continue;
        }

        let class = classify_ground_movement(item);
        let (hazard_type, routing_action, severity, buffer_m, fallback_title) = match class {
            GroundMovementClass::ActiveLandslide => (
                HazardType::GroundMovement,
                RoutingAction::HardBlock,
                "CRITICAL",
                LANDSLIDE_BUFFER_M,
                "Titik Gerakan Tanah Aktif",
            ),
            GroundMovementClass::RelocationSurvey => (
                HazardType::GroundMovementRelocationInfo,
                RoutingAction::InfoOnly,
                "INFO",
                RELOCATION_BUFFER_M,
                "Survei Kelayakan Lahan Relokasi",
            ),
        };

        let title = {
            let cleaned = html_to_plain_text(&item.judul);
            if cleaned.is_empty() {
                fallback_title.to_owned()
            } else {
                cleaned
            }
        };
        let kerentanan = item
            .kerentanan
            .as_deref()
            .map(html_to_plain_text)
            .filter(|s| !s.is_empty());
        let rekomendasi = item
            .rekomendasi
            .as_deref()
            .map(html_to_plain_text)
            .filter(|s| !s.is_empty());

        let id_suffix = if item.id.trim().is_empty() {
            idx.to_string()
        } else {
            slugify_id(&item.id)
        };

        features.push(make_feature(
            format!("hz-gm-{id_suffix}"),
            point_buffer_polygon(lat, lng, buffer_m, BUFFER_STEPS),
            json!({
                "hazard_type": hazard_type,
                "routing_action": routing_action,
                "penalty_multiplier": Value::Null,
                "severity": severity,
                "title": title,
                "buffer_radius_m": buffer_m,
                "report_id": &item.id,
                "provinsi": &item.provinsi,
                "kabupaten_kota": &item.kabupaten_kota,
                "kecamatan": &item.kecamatan,
                "kerentanan": kerentanan,
                "rekomendasi": rekomendasi,
                "source_endpoint": "/api/v2/ground-movement",
                "issued_at": &item.iso_datetime,
                "is_simulated": false
            }),
        ));
    }
}

fn build_press_summaries(
    press_releases: &[PressReleaseItem],
    region: &RegionDefinition,
    volcano_name: &str,
) -> Vec<PressReleaseSummary> {
    let name_lower = volcano_name.to_ascii_lowercase();
    let mut matched = Vec::new();
    let mut general = Vec::new();

    for item in press_releases {
        let by_code = item
            .volcano
            .as_ref()
            .is_some_and(|v| v.code.eq_ignore_ascii_case(&region.volcano_code));
        let by_title = item.title.to_ascii_lowercase().contains(&name_lower);
        if by_code || by_title {
            matched.push(item);
        } else {
            general.push(item);
        }
    }

    matched
        .into_iter()
        .chain(general)
        .take(MAX_PRESS_RELEASES)
        .map(|item| {
            let clean_title = html_to_plain_text(&item.title);
            let sanitized_summary = item
                .content
                .as_deref()
                .map(html_to_plain_text)
                .filter(|s| !s.is_empty())
                .map(|s| truncate_chars(&s, PRESS_SUMMARY_MAX_CHARS));

            PressReleaseSummary {
                id: item.id.clone(),
                title: clean_title,
                route: item.route.clone(),
                letter_number: item.letter_number.clone(),
                date: item.date.clone(),
                volcano_code: item
                    .volcano
                    .as_ref()
                    .map(|v| v.code.clone())
                    .filter(|s| !s.is_empty()),
                volcano_name: item
                    .volcano
                    .as_ref()
                    .map(|v| v.name.clone())
                    .filter(|s| !s.is_empty()),
                detail_url: item.detail_url.clone(),
                sanitized_summary,
            }
        })
        .collect()
}

fn build_camera_summaries(
    cameras: &[VisualCameraItem],
    volcano_code: &str,
) -> Vec<VisualCameraSummary> {
    cameras
        .iter()
        .filter(|cam| cam.volcano_code.eq_ignore_ascii_case(volcano_code))
        .map(|cam| {
            let captured_at = cam
                .captured_at
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let status_label = if captured_at.is_none() {
                INACTIVE_CAMERA_LABEL.to_owned()
            } else {
                ACTIVE_CAMERA_LABEL.to_owned()
            };
            let image_url = cam
                .urls
                .iter()
                .map(|u| u.trim())
                .find(|u| !u.is_empty())
                .map(str::to_owned);

            VisualCameraSummary {
                id: cam.id.clone(),
                volcano_code: cam.volcano_code.clone(),
                volcano_name: cam.volcano_name.clone(),
                station: cam.station.clone(),
                sensor: cam.sensor.clone(),
                captured_at,
                status_label,
                image_url,
            }
        })
        .collect()
}

fn make_feature(id: String, geometry: Geometry, props: Value) -> Feature {
    let properties = match props {
        Value::Object(map) => Some(map),
        _ => Some(Map::new()),
    };
    Feature {
        bbox: None,
        geometry: Some(geometry),
        id: Some(GeoJsonId::String(id)),
        properties,
        foreign_members: None,
    }
}

pub(crate) fn feature_collection_value(features: Vec<Feature>) -> Value {
    let collection = FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    };
    serde_json::to_value(collection).unwrap_or_else(|_| {
        json!({
            "type": "FeatureCollection",
            "features": []
        })
    })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    if max_chars <= 1 {
        return "…".to_owned();
    }
    let prefix: String = text.chars().take(max_chars - 1).collect();
    format!("{}…", prefix.trim_end())
}

fn format_km_display(km: f64) -> String {
    if (km.fract()).abs() < 1e-6 {
        format!("{km:.0}")
    } else {
        format!("{km:.1}")
    }
}

fn format_km_slug(km: f64) -> String {
    format_km_display(km).replace('.', "_")
}

fn slugify_id(raw: &str) -> String {
    let slug: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
fn merapi_shelters() -> Vec<ShelterItem> {
    vec![
        ShelterItem {
            shelter_id: "merapi-tes-pakem".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Pakem (Sleman)".to_owned(),
            lat: -7.6675,
            lng: 110.4192,
            capacity: 600,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-umbulharjo".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Glagaharjo / Umbulharjo (Cangkringan)".to_owned(),
            lat: -7.6540,
            lng: 110.4535,
            capacity: 500,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "KRB I / Di luar KRB III".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-denggung".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Lapangan Denggung / Kompleks Pemda Sleman".to_owned(),
            lat: -7.7165,
            lng: 110.3558,
            capacity: 1500,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "helipad".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-muntilan".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Tamanagung Muntilan (Magelang)".to_owned(),
            lat: -7.5818,
            lng: 110.2895,
            capacity: 850,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-selo".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Selo / Cepogo (Boyolali)".to_owned(),
            lat: -7.5085,
            lng: 110.5255,
            capacity: 450,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "KRB I / Di luar KRB III".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-turi".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Girikerto / Turi (Sleman)".to_owned(),
            lat: -7.6495,
            lng: 110.3765,
            capacity: 550,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-wukirsari".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Gayam / Wukirsari (Cangkringan, Sleman)".to_owned(),
            lat: -7.6745,
            lng: 110.4485,
            capacity: 500,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-tempel".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Lumbungrejo / Tempel (Sleman)".to_owned(),
            lat: -7.6580,
            lng: 110.3260,
            capacity: 700,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-ngemplak".to_owned(),
            region_id: "merapi".to_owned(),
            name: "Barak Pengungsian Bimomartani / Ngemplak (Sleman)".to_owned(),
            lat: -7.7055,
            lng: 110.4420,
            capacity: 650,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-dukun".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Banyubiru / Dukun (Magelang)".to_owned(),
            lat: -7.5620,
            lng: 110.3350,
            capacity: 600,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-sawangan".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Deyangan / Sawangan (Magelang)".to_owned(),
            lat: -7.5060,
            lng: 110.3180,
            capacity: 700,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-srumbung".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Jumoyo / Srumbung (Magelang)".to_owned(),
            lat: -7.6145,
            lng: 110.3240,
            capacity: 650,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-musuk".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TPPS Musuk / Tamansari (Boyolali)".to_owned(),
            lat: -7.5480,
            lng: 110.5620,
            capacity: 500,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-kemalang".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Dompol / Kemalang (Klaten)".to_owned(),
            lat: -7.6285,
            lng: 110.5280,
            capacity: 600,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "KRB I / Di luar KRB III".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "merapi-tes-kebondalem".to_owned(),
            region_id: "merapi".to_owned(),
            name: "TEA Kebondalem Lor / Prambanan (Klaten)".to_owned(),
            lat: -7.7215,
            lng: 110.5125,
            capacity: 900,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "helipad".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
    ]
}

#[cfg(test)]
fn semeru_shelters() -> Vec<ShelterItem> {
    vec![
        ShelterItem {
            shelter_id: "semeru-tes-candipuro".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Lapangan Candipuro (Lumajang)".to_owned(),
            lat: -8.1985,
            lng: 113.0630,
            capacity: 900,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-penanggal".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Lapangan Penanggal (Candipuro, Lumajang)".to_owned(),
            lat: -8.1650,
            lng: 113.0580,
            capacity: 1200,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "helipad".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-pronojiwo".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Pronojiwo (Lumajang)".to_owned(),
            lat: -8.2135,
            lng: 112.9410,
            capacity: 750,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "KRB I / Di luar KRB III".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-pasirian".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Balai Desa & Lapangan Pasirian (Lumajang)".to_owned(),
            lat: -8.2085,
            lng: 113.1180,
            capacity: 1100,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-sumberwuluh-atas".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Sumberwuluh Atas / Senduro (Lumajang)".to_owned(),
            lat: -8.0940,
            lng: 113.0950,
            capacity: 600,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-sumbermujur".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Huntap & Posko Pengungsian Sumbermujur (Candipuro, Lumajang)".to_owned(),
            lat: -8.1680,
            lng: 113.0285,
            capacity: 1000,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-jarit".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Balai Desa & Posko Jarit (Candipuro, Lumajang)".to_owned(),
            lat: -8.1890,
            lng: 113.0885,
            capacity: 700,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-oro-oro-ombo".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Oro-Oro Ombo (Pronojiwo, Lumajang)".to_owned(),
            lat: -8.2060,
            lng: 112.9685,
            capacity: 650,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "KRB I / Di luar KRB III".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-tamanayu".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Tamanayu / Sidomulyo (Pronojiwo, Lumajang)".to_owned(),
            lat: -8.2480,
            lng: 112.9320,
            capacity: 550,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-bades".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Balai Desa & Lapangan Bades (Pasirian, Lumajang)".to_owned(),
            lat: -8.2425,
            lng: 113.1050,
            capacity: 800,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-pasrujambe".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Pasrujambe (Lumajang)".to_owned(),
            lat: -8.1220,
            lng: 113.0680,
            capacity: 650,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-senduro".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Alun-Alun & Posko Kecamatan Senduro (Lumajang)".to_owned(),
            lat: -8.0815,
            lng: 113.1360,
            capacity: 1100,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "helipad".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-tempeh".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Lapangan & Posko Kecamatan Tempeh (Lumajang)".to_owned(),
            lat: -8.1915,
            lng: 113.1755,
            capacity: 1200,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
                "ruang_ramah_anak".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-ampelgading".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko Pengungsian Kecamatan Ampelgading (Malang)".to_owned(),
            lat: -8.2155,
            lng: 112.8680,
            capacity: 850,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
        ShelterItem {
            shelter_id: "semeru-tes-dampit".to_owned(),
            region_id: "semeru".to_owned(),
            name: "Posko & Lapangan Dampit (Malang)".to_owned(),
            lat: -8.2110,
            lng: 112.7520,
            capacity: 1300,
            facilities: vec![
                "dapur_umum".to_owned(),
                "mck".to_owned(),
                "pos_kesehatan".to_owned(),
                "air_bersih".to_owned(),
                "helipad".to_owned(),
                "listrik_genset".to_owned(),
            ],
            krb_status: "Di luar KRB (Aman)".to_owned(),
            validated_safe: true,
        },
    ]
}

#[cfg(test)]
struct SampleNode {
    id: u32,
    lat: f64,
    lng: f64,
    label: &'static str,
    shelter_id: Option<&'static str>,
}

#[cfg(test)]
struct SampleEdge {
    id: &'static str,
    from: u32,
    to: u32,
    name: &'static str,
    highway_type: &'static str,
    speed_mps: f64,
}

type DiskGraphCache = RwLock<HashMap<PathBuf, (Option<SystemTime>, Arc<Value>)>>;

fn disk_graph_cache() -> &'static DiskGraphCache {
    static CACHE: OnceLock<DiskGraphCache> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn road_graph_path(pack_dir: &Path, id: &str) -> PathBuf {
    let file = format!("{id}.graph.json");
    let primary = pack_dir.join(&file);
    // Never mask an unreadable or malformed operator-supplied graph.
    if matches!(id, "merapi" | "semeru")
        && matches!(primary.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        && let Some(dir) = std::env::var_os("SIGAP_BUNDLED_GRAPH_DIR").filter(|s| !s.is_empty())
    {
        return PathBuf::from(dir).join(file);
    }
    primary
}

fn load_disk_road_graph(normalized_region: &str, pack_dir: &Path) -> Option<Arc<Value>> {
    let region = find_region_in_dir(normalized_region, pack_dir)?;
    let graph_path = road_graph_path(pack_dir, &region.region_id);
    let meta = std::fs::metadata(&graph_path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta.modified().ok();

    {
        let guard = disk_graph_cache()
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((cached_mtime, cached_graph)) = guard.get(&graph_path)
            && *cached_mtime == modified
        {
            return Some(Arc::clone(cached_graph));
        }
    }

    let bytes = match std::fs::read(&graph_path) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(
                region_id = %region.region_id,
                error = %err,
                "failed to read disk road graph"
            );
            return None;
        }
    };

    let parsed: Value = match serde_json::from_slice(&bytes) {
        Ok(val) => val,
        Err(err) => {
            tracing::warn!(
                region_id = %region.region_id,
                error = %err,
                "malformed disk road graph JSON"
            );
            return None;
        }
    };

    if parsed["region_id"].as_str() != Some(region.region_id.as_str()) {
        tracing::warn!(
            region_id = %region.region_id,
            "disk road graph region does not match requested region"
        );
        return None;
    }

    let has_records = |key: &str| {
        parsed[key]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    };
    if !has_records("nodes") || !has_records("edges") {
        tracing::warn!(
            region_id = %region.region_id,
            "disk road graph has missing or empty nodes or edges"
        );
        return None;
    }

    let graph = Arc::new(parsed);
    let mut guard = disk_graph_cache()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard.insert(graph_path, (modified, Arc::clone(&graph)));
    Some(graph)
}

pub(crate) fn load_road_graph_with_source(region_id: &str, pack_dir: &Path) -> (Arc<Value>, bool) {
    let normalized = normalize_region_id(region_id);
    if let Some(graph) = load_disk_road_graph(&normalized, pack_dir) {
        return (graph, true);
    }
    (Arc::new(Value::Null), false)
}

pub fn road_graph_for_region_in_dir(region_id: &str, pack_dir: &Path) -> Arc<Value> {
    load_road_graph_with_source(region_id, pack_dir).0
}

#[cfg(test)]
pub fn road_graph_for_region(region_id: &str) -> Value {
    sample_road_graph(&region_id.trim().to_ascii_lowercase())
}

#[cfg(test)]
fn sample_road_graph(region_id: &str) -> Value {
    let (nodes, edges): (&[SampleNode], &[SampleEdge]) = match region_id {
        "merapi" => (MERAPI_SAMPLE_NODES, MERAPI_SAMPLE_EDGES),
        "semeru" => (SEMERU_SAMPLE_NODES, SEMERU_SAMPLE_EDGES),
        _ => (&[], &[]),
    };

    let node_values: Vec<Value> = nodes
        .iter()
        .map(|n| {
            json!({
                "id": n.id,
                "lat": n.lat,
                "lng": n.lng,
                "label": n.label,
                "shelter_id": n.shelter_id
            })
        })
        .collect();

    let edge_values: Vec<Value> = edges
        .iter()
        .filter_map(|e| {
            let from = nodes.iter().find(|n| n.id == e.from)?;
            let to = nodes.iter().find(|n| n.id == e.to)?;
            let length_m = approx_road_length_m(from.lat, from.lng, to.lat, to.lng);
            Some(json!({
                "id": e.id,
                "from": e.from,
                "to": e.to,
                "bidirectional": true,
                "name": e.name,
                "highway_type": e.highway_type,
                "length_m": length_m,
                "speed_mps": e.speed_mps,
                "coordinates": [[from.lng, from.lat], [to.lng, to.lat]]
            }))
        })
        .collect();

    json!({
        "region_id": region_id,
        "version": PACK_VERSION,
        "max_speed_mps": 16.7,
        "nodes": node_values,
        "edges": edge_values
    })
}

// Applies a 1.15x curvature factor over straight-line distance so A* heuristics remain admissible.
#[cfg(test)]
fn approx_road_length_m(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let avg_lat = ((lat1 + lat2) * 0.5).to_radians();
    let dy = (lat2 - lat1) * 111_132.0;
    let dx = (lng2 - lng1) * 111_320.0 * avg_lat.cos();
    (dx.hypot(dy) * 1.15).round().max(50.0)
}

#[cfg(test)]
const MERAPI_SAMPLE_NODES: &[SampleNode] = &[
    SampleNode {
        id: 1,
        lat: -7.5960,
        lng: 110.4250,
        label: "Kaliurang Atas",
        shelter_id: None,
    },
    SampleNode {
        id: 2,
        lat: -7.5890,
        lng: 110.4530,
        label: "Kinahrejo / Cangkringan Utara",
        shelter_id: None,
    },
    SampleNode {
        id: 3,
        lat: -7.6240,
        lng: 110.4270,
        label: "Jembatan Kali Kuning (Jl. Kaliurang KM 18)",
        shelter_id: None,
    },
    SampleNode {
        id: 4,
        lat: -7.6480,
        lng: 110.3820,
        label: "Simpang Turi",
        shelter_id: None,
    },
    SampleNode {
        id: 5,
        lat: -7.6600,
        lng: 110.4400,
        label: "Simpang Ngemplak",
        shelter_id: None,
    },
    SampleNode {
        id: 6,
        lat: -7.5880,
        lng: 110.3520,
        label: "Srumbung (Magelang)",
        shelter_id: None,
    },
    SampleNode {
        id: 7,
        lat: -7.5030,
        lng: 110.4580,
        label: "Simpang Jrakah (Boyolali)",
        shelter_id: None,
    },
    SampleNode {
        id: 8,
        lat: -7.6675,
        lng: 110.4192,
        label: "Barak Pengungsian Pakem",
        shelter_id: Some("merapi-tes-pakem"),
    },
    SampleNode {
        id: 9,
        lat: -7.6540,
        lng: 110.4535,
        label: "Barak Glagaharjo / Umbulharjo",
        shelter_id: Some("merapi-tes-umbulharjo"),
    },
    SampleNode {
        id: 10,
        lat: -7.7165,
        lng: 110.3558,
        label: "Lapangan Denggung Sleman",
        shelter_id: Some("merapi-tes-denggung"),
    },
    SampleNode {
        id: 11,
        lat: -7.5818,
        lng: 110.2895,
        label: "TEA Tamanagung Muntilan",
        shelter_id: Some("merapi-tes-muntilan"),
    },
    SampleNode {
        id: 12,
        lat: -7.5085,
        lng: 110.5255,
        label: "Barak Pengungsian Selo / Cepogo",
        shelter_id: Some("merapi-tes-selo"),
    },
];

#[cfg(test)]
const MERAPI_SAMPLE_EDGES: &[SampleEdge] = &[
    SampleEdge {
        id: "mer-e01",
        from: 1,
        to: 3,
        name: "Jl. Kaliurang Atas",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e02",
        from: 3,
        to: 8,
        name: "Jl. Kaliurang - Pakem",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e03",
        from: 1,
        to: 4,
        name: "Jl. Turi - Kaliurang",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e04",
        from: 4,
        to: 8,
        name: "Jl. Pakem - Turi",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e05",
        from: 4,
        to: 10,
        name: "Jl. Sleman - Turi",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e06",
        from: 8,
        to: 10,
        name: "Jl. Palagan - Sleman",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e07",
        from: 2,
        to: 9,
        name: "Jl. Cangkringan",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e08",
        from: 2,
        to: 3,
        name: "Jl. Lingkar Kaliurang Timur",
        highway_type: "tertiary",
        speed_mps: 8.3,
    },
    SampleEdge {
        id: "mer-e09",
        from: 9,
        to: 5,
        name: "Jl. Ngemplak - Umbulharjo",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e10",
        from: 5,
        to: 8,
        name: "Jl. Pakem - Ngemplak",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e11",
        from: 1,
        to: 6,
        name: "Jl. Lingkar Barat Merapi",
        highway_type: "tertiary",
        speed_mps: 8.3,
    },
    SampleEdge {
        id: "mer-e12",
        from: 6,
        to: 11,
        name: "Jl. Srumbung - Muntilan",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e13",
        from: 4,
        to: 6,
        name: "Jl. Tempel - Turi",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e14",
        from: 10,
        to: 11,
        name: "Jl. Magelang - Yogyakarta",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "mer-e15",
        from: 7,
        to: 12,
        name: "Jl. Selo - Boyolali",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "mer-e16",
        from: 6,
        to: 7,
        name: "Jl. Lingkar Barat Laut Merapi",
        highway_type: "tertiary",
        speed_mps: 8.3,
    },
];

#[cfg(test)]
const SEMERU_SAMPLE_NODES: &[SampleNode] = &[
    SampleNode {
        id: 1,
        lat: -8.1760,
        lng: 112.9680,
        label: "Supiturang (Pronojiwo)",
        shelter_id: None,
    },
    SampleNode {
        id: 2,
        lat: -8.1860,
        lng: 113.0250,
        label: "Sumberwuluh (Candipuro)",
        shelter_id: None,
    },
    SampleNode {
        id: 3,
        lat: -8.2100,
        lng: 113.0050,
        label: "Jembatan Gladak Perak",
        shelter_id: None,
    },
    SampleNode {
        id: 4,
        lat: -8.2040,
        lng: 112.9520,
        label: "Oro-Oro Ombo (Pronojiwo)",
        shelter_id: None,
    },
    SampleNode {
        id: 5,
        lat: -8.1520,
        lng: 113.0350,
        label: "Simpang Tambahrejo",
        shelter_id: None,
    },
    SampleNode {
        id: 6,
        lat: -8.1200,
        lng: 113.0400,
        label: "Simpang Pasrujambe",
        shelter_id: None,
    },
    SampleNode {
        id: 7,
        lat: -8.1750,
        lng: 113.1050,
        label: "Simpang Tempeh",
        shelter_id: None,
    },
    SampleNode {
        id: 8,
        lat: -8.1985,
        lng: 113.0630,
        label: "Posko Lapangan Candipuro",
        shelter_id: Some("semeru-tes-candipuro"),
    },
    SampleNode {
        id: 9,
        lat: -8.1650,
        lng: 113.0580,
        label: "Lapangan Penanggal",
        shelter_id: Some("semeru-tes-penanggal"),
    },
    SampleNode {
        id: 10,
        lat: -8.2135,
        lng: 112.9410,
        label: "Posko Pronojiwo",
        shelter_id: Some("semeru-tes-pronojiwo"),
    },
    SampleNode {
        id: 11,
        lat: -8.2085,
        lng: 113.1180,
        label: "Balai Desa Pasirian",
        shelter_id: Some("semeru-tes-pasirian"),
    },
    SampleNode {
        id: 12,
        lat: -8.0940,
        lng: 113.0950,
        label: "Posko Sumberwuluh Atas / Senduro",
        shelter_id: Some("semeru-tes-sumberwuluh-atas"),
    },
];

#[cfg(test)]
const SEMERU_SAMPLE_EDGES: &[SampleEdge] = &[
    SampleEdge {
        id: "smr-e01",
        from: 1,
        to: 4,
        name: "Jl. Supiturang - Oro-Oro Ombo",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e02",
        from: 4,
        to: 10,
        name: "Jl. Raya Pronojiwo",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e03",
        from: 4,
        to: 3,
        name: "Jalur Lintas Selatan Barat",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e04",
        from: 3,
        to: 2,
        name: "Jalur Lintas Selatan - Gladak Perak",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e05",
        from: 2,
        to: 8,
        name: "Jl. Raya Candipuro",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e06",
        from: 2,
        to: 5,
        name: "Jl. Alternatif Sumberwuluh - Penanggal",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e07",
        from: 5,
        to: 9,
        name: "Jl. Penanggal",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e08",
        from: 9,
        to: 8,
        name: "Jl. Penanggal - Candipuro",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e09",
        from: 8,
        to: 11,
        name: "Jl. Candipuro - Pasirian",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e10",
        from: 9,
        to: 7,
        name: "Jl. Penanggal - Tempeh",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e11",
        from: 7,
        to: 11,
        name: "Jl. Tempeh - Pasirian",
        highway_type: "primary",
        speed_mps: 13.9,
    },
    SampleEdge {
        id: "smr-e12",
        from: 5,
        to: 6,
        name: "Jl. Pasrujambe Selatan",
        highway_type: "tertiary",
        speed_mps: 8.3,
    },
    SampleEdge {
        id: "smr-e13",
        from: 6,
        to: 12,
        name: "Jl. Senduro - Pasrujambe",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e14",
        from: 7,
        to: 12,
        name: "Jl. Lingkar Timur Semeru",
        highway_type: "secondary",
        speed_mps: 11.1,
    },
    SampleEdge {
        id: "smr-e15",
        from: 1,
        to: 5,
        name: "Jl. Lereng Utara Kobokan",
        highway_type: "tertiary",
        speed_mps: 8.3,
    },
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::magma::{
        CapCircle, PressVolcanoRef, VarClimatology, VarCoordinates, VarReport, VarVolcano,
        VonaVolcanoInfo,
    };

    fn extract_features(snapshot_polygons: &Value) -> &[Value] {
        snapshot_polygons["features"]
            .as_array()
            .expect("FeatureCollection must have features array")
    }

    #[test]
    fn snapshot_without_region_status_reports_unknown() {
        let inputs = SnapshotInputs {
            volcanoes: vec![VolcanoItem {
                ga_code: "SMR".to_owned(),
                ga_status: 1,
                ..Default::default()
            }],
            ..Default::default()
        };

        let merapi = build_unified_snapshot("merapi", &inputs).unwrap();
        assert_eq!(merapi.volcano_summary.status_level, 0);
        assert_eq!(merapi.volcano_summary.status_label, "Status belum tersedia");

        let semeru = build_unified_snapshot("semeru", &inputs).unwrap();
        assert_eq!(semeru.volcano_summary.status_level, 1);
        assert_eq!(semeru.volcano_summary.status_label, "Level I (Normal)");
    }

    #[test]
    fn merapi_snapshot_builds_zones_cap_vona_and_sanitized_advisories() {
        let long_html = format!(
            "<p class=\"MsoNormal\">Klarifikasi &ndash; {}</p>",
            "Informasi resmi PVMBG tentang aktivitas G. Merapi (suhu 25&deg;C). ".repeat(8)
        );
        let inputs = SnapshotInputs {
            volcanoes: vec![VolcanoItem {
                ga_code: "MER".to_owned(),
                smithsonian_id: Some(263250),
                ga_nama_gapi: "Merapi".to_owned(),
                ga_lat_gapi: Some(-7.542),
                ga_lon_gapi: Some(110.446),
                ga_elev_gapi: Some(2968.0),
                ga_status: 3,
                has_vona: true,
                ..Default::default()
            }],
            vars: vec![VarItem {
                gunung_api: VarVolcano {
                    code: "MER".to_owned(),
                    nama: "Merapi".to_owned(),
                    status: 3,
                    koordinat: Some(VarCoordinates {
                        latitude: Some(-7.542),
                        longitude: Some(110.446),
                    }),
                    elevation: Some(2968.0),
                },
                laporan_terakhir: Some(VarReport {
                    noticenumber: Some("202612100600".to_owned()),
                    tanggal: Some("2026-12-10".to_owned()),
                    klimatologi: Some(VarClimatology {
                        deskripsi: Some("Angin lemah ke selatan. Suhu 20&deg;C.".to_owned()),
                    }),
                    rekomendasi: vec![
                        "<p>Potensi bahaya pada sektor selatan-barat daya sejauh maksimal 7 km dan lontaran material vulkanik menjangkau radius 3 km dari puncak.</p>".to_owned(),
                    ],
                }),
            }],
            vonas: vec![VonaItem {
                uuid: "vona-mer-1".to_owned(),
                noticenumber: "2026MER0010".to_owned(),
                issued_utc: Some("2026-12-10T06:15:00Z".to_owned()),
                code_id: "MER".to_owned(),
                smithsonian_id: Some(263250),
                volcano: "Merapi".to_owned(),
                cu_code: "ORANGE".to_owned(),
                vch_other: Some("Ash cloud moving to south.".to_owned()),
                description: Some(
                    "Best estimate of ash-cloud top is around (3968 M) above sea level or (1000 M) above summit. Ash cloud moving to south.".to_owned(),
                ),
                volcano_information: Some(VonaVolcanoInfo {
                    code: Some("MER".to_owned()),
                    name: Some("Merapi".to_owned()),
                    latitude: Some(-7.542),
                    longitude: Some(110.446),
                    elevation: Some(2968.0),
                }),
                ..Default::default()
            }],
            cap_alerts: vec![CapAlertDetail {
                identifier: "urn:magma:ven:mer-cap-1".to_owned(),
                sent: Some("2026-12-10T06:20:00Z".to_owned()),
                headline: Some("<b>Peringatan Dini G. Merapi</b>".to_owned()),
                circles: vec![CapCircle {
                    lat: -7.542,
                    lng: 110.446,
                    radius_km: 3.0,
                }],
                ..Default::default()
            }],
            visual_cameras: vec![
                VisualCameraItem {
                    id: "MER:DELES:CCTV:0".to_owned(),
                    volcano_code: "MER".to_owned(),
                    volcano_name: "Merapi".to_owned(),
                    station: "Deles".to_owned(),
                    sensor: "CCTV".to_owned(),
                    captured_at: Some("2026-12-10T06:00:00Z".to_owned()),
                    urls: vec![
                        "https://example.org/merapi-1.jpg".to_owned(),
                        "https://example.org/merapi-2.jpg".to_owned(),
                    ],
                },
                VisualCameraItem {
                    id: "MER:BABADAN:CCTV:1".to_owned(),
                    volcano_code: "MER".to_owned(),
                    volcano_name: "Merapi".to_owned(),
                    station: "Babadan".to_owned(),
                    sensor: "CCTV".to_owned(),
                    captured_at: None,
                    urls: vec![],
                },
            ],
            press_releases: vec![PressReleaseItem {
                id: "pr-mer-1".to_owned(),
                title: "<p>Klarifikasi Hoaks &ndash; Aktivitas Merapi</p>".to_owned(),
                route: "klarifikasi-hoaks-merapi".to_owned(),
                volcano: Some(PressVolcanoRef {
                    code: "MER".to_owned(),
                    name: "Merapi".to_owned(),
                }),
                content: Some(long_html),
                ..Default::default()
            }],
            ..Default::default()
        };

        let snapshot = build_unified_snapshot("merapi", &inputs).expect("merapi snapshot");
        assert_eq!(snapshot.region_id, "merapi");
        assert_eq!(snapshot.volcano_summary.ga_code, "MER");
        assert_eq!(snapshot.volcano_summary.status_level, 3);
        assert_eq!(snapshot.volcano_summary.status_label, "Level III (Siaga)");
        assert_eq!(
            snapshot.volcano_summary.vona_color.as_deref(),
            Some("ORANGE")
        );
        assert_eq!(
            snapshot.volcano_summary.vona_notice_id.as_deref(),
            Some("2026MER0010")
        );
        assert_eq!(
            snapshot.volcano_summary.last_var_noticenumber.as_deref(),
            Some("202612100600")
        );
        assert!(!snapshot.volcano_summary.official_recommendations[0].contains("<p>"));

        let features = extract_features(&snapshot.hazard_polygons);
        assert!(features.iter().any(|f| {
            f["properties"]["hazard_type"] == "VOLCANO_EXCLUSION_RADIUS"
                && f["properties"]["routing_action"] == "HARD_BLOCK"
                && f["properties"]["source_endpoint"] == "/api/v2/volcano/var"
        }));
        assert!(features.iter().any(|f| {
            f["properties"]["hazard_type"] == "VOLCANO_SECTOR_HAZARD"
                && f["properties"]["routing_action"] == "HARD_BLOCK"
        }));
        assert!(features.iter().any(|f| {
            f["properties"]["source_endpoint"] == "/api/public/cap"
                && f["properties"]["routing_action"] == "HARD_BLOCK"
        }));

        let vona_feature = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
            .expect("vona plume feature");
        assert_eq!(vona_feature["properties"]["routing_action"], "SOFT_PENALTY");
        assert_eq!(vona_feature["properties"]["penalty_multiplier"], 5.0);
        assert_eq!(vona_feature["properties"]["ash_direction"], "south");
        assert_eq!(
            vona_feature["properties"]["ash_height_above_summit_m"],
            1000.0
        );
        assert_eq!(vona_feature["properties"]["ash_height_asl_m"], 3968.0);
        assert_eq!(vona_feature["properties"]["is_simulated"], false);

        assert_eq!(snapshot.advisories_and_press.press_releases.len(), 1);
        let pr = &snapshot.advisories_and_press.press_releases[0];
        assert_eq!(pr.title, "Klarifikasi Hoaks – Aktivitas Merapi");
        let summary = pr.sanitized_summary.as_deref().expect("sanitized summary");
        assert!(summary.chars().count() <= 280);
        assert!(summary.ends_with('…'));
        assert!(!summary.contains("MsoNormal"));
        assert!(summary.contains("25°C"));

        assert_eq!(snapshot.advisories_and_press.visual_cameras.len(), 2);
        assert_eq!(
            snapshot.advisories_and_press.visual_cameras[0]
                .image_url
                .as_deref(),
            Some("https://example.org/merapi-1.jpg")
        );
        assert_eq!(
            snapshot.advisories_and_press.visual_cameras[1].status_label,
            INACTIVE_CAMERA_LABEL
        );
        assert_eq!(
            snapshot.advisories_and_press.visual_cameras[1].image_url,
            None
        );
    }

    #[test]
    fn semeru_snapshot_prefers_observed_vona_ash_plume_over_unobserved_latest() {
        let semeru_info = VonaVolcanoInfo {
            code: Some("SMR".to_owned()),
            name: Some("Semeru".to_owned()),
            latitude: Some(-8.108),
            longitude: Some(112.92),
            elevation: Some(3676.0),
        };
        let inputs = SnapshotInputs {
            volcanoes: vec![VolcanoItem {
                ga_code: "SMR".to_owned(),
                smithsonian_id: Some(263300),
                ga_nama_gapi: "Semeru".to_owned(),
                ga_lat_gapi: Some(-8.108),
                ga_lon_gapi: Some(112.92),
                ga_elev_gapi: Some(3676.0),
                ga_status: 3,
                has_vona: true,
                ..Default::default()
            }],
            vars: vec![VarItem {
                gunung_api: VarVolcano {
                    code: "SMR".to_owned(),
                    nama: "Semeru".to_owned(),
                    status: 3,
                    ..Default::default()
                },
                laporan_terakhir: Some(VarReport {
                    klimatologi: Some(VarClimatology {
                        deskripsi: Some("Angin lemah ke arah selatan.".to_owned()),
                    }),
                    rekomendasi: vec![
                        "Tidak melakukan aktivitas di sektor tenggara sepanjang Besuk Kobokan sejauh 13 km hingga 17 km dari puncak dan radius 5 km dari kawah.".to_owned(),
                    ],
                    ..Default::default()
                }),
            }],
            vens: vec![VenItem {
                id: "ven-smr-1".to_owned(),
                code_ga: "SMR".to_owned(),
                nama_gunung_api: "Semeru".to_owned(),
                latitude: Some(-8.108),
                longitude: Some(112.92),
                iso_datetime: Some("2026-12-05T06:00:00Z".to_owned()),
                ..Default::default()
            }],
            vonas: vec![
                VonaItem {
                    uuid: "vona-smr-2282".to_owned(),
                    noticenumber: "2026SMR2282".to_owned(),
                    issued_utc: Some("2026-12-05T07:00:00Z".to_owned()),
                    code_id: "SMR".to_owned(),
                    smithsonian_id: Some(263300),
                    volcano: "Semeru".to_owned(),
                    cu_code: "ORANGE".to_owned(),
                    vch_summit: Some(0.0),
                    vch_asl: Some(0.0),
                    description: Some("Eruption at 0700 UTC. Ash-cloud is not observed.".to_owned()),
                    volcano_information: Some(semeru_info.clone()),
                    ..Default::default()
                },
                VonaItem {
                    uuid: "vona-smr-2280".to_owned(),
                    noticenumber: "2026SMR2280".to_owned(),
                    issued_utc: Some("2026-12-05T05:39:00Z".to_owned()),
                    code_id: "SMR".to_owned(),
                    smithsonian_id: Some(263300),
                    volcano: "Semeru".to_owned(),
                    cu_code: "ORANGE".to_owned(),
                    vch_summit: Some(2876.0),
                    vch_asl: Some(800.0),
                    vch_other: Some("Ash cloud moving to south.".to_owned()),
                    description: Some(
                        "Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. Ash cloud moving to south.".to_owned(),
                    ),
                    volcano_information: Some(semeru_info),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let snapshot = build_unified_snapshot("semeru", &inputs).expect("semeru snapshot");
        assert_eq!(snapshot.region_id, "semeru");
        assert_eq!(snapshot.volcano_summary.ga_code, "SMR");

        let features = extract_features(&snapshot.hazard_polygons);
        let vona = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
            .expect("observed Semeru VONA ash plume must be present");
        assert_eq!(vona["properties"]["noticenumber"], "2026SMR2280");
        assert_eq!(vona["properties"]["ash_direction"], "south");
        assert_eq!(vona["properties"]["ash_height_above_summit_m"], 800.0);
        assert_eq!(vona["properties"]["ash_height_asl_m"], 4476.0);

        let sector = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VOLCANO_SECTOR_HAZARD")
            .expect("Semeru southeast sector");
        assert_eq!(sector["properties"]["radius_km"], 17.0);
        assert_eq!(sector["properties"]["routing_action"], "HARD_BLOCK");
    }

    #[test]
    fn unrelated_cap_notice_does_not_override_vona_ash_height() {
        let semeru_info = VonaVolcanoInfo {
            code: Some("SMR".to_owned()),
            name: Some("Semeru".to_owned()),
            latitude: Some(-8.108),
            longitude: Some(112.92),
            elevation: Some(3676.0),
        };
        let vona_2280 = VonaItem {
            uuid: "0f1ce343-6e7d-4901-a279-15d81659b6ea".to_owned(),
            noticenumber: "2026SMR2280".to_owned(),
            issued_utc: Some("2026-12-05T05:39:00Z".to_owned()),
            code_id: "SMR".to_owned(),
            smithsonian_id: Some(263300),
            volcano: "Semeru".to_owned(),
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(2876.0),
            vch_asl: Some(800.0),
            vch_other: Some("Ash cloud moving to south.".to_owned()),
            description: Some(
                "Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. Ash cloud moving to south.".to_owned(),
            ),
            volcano_information: Some(semeru_info),
            ..Default::default()
        };

        let unrelated_cap = CapAlertDetail {
            identifier: "2026SMR1417".to_owned(),
            sent: Some("2026-07-10T01:00:00Z".to_owned()),
            headline: Some("Semeru VONA ORANGE".to_owned()),
            ash_height_m: Some(500.0),
            aviation_color_code: Some("ORANGE".to_owned()),
            ..Default::default()
        };

        let inputs = SnapshotInputs {
            vonas: vec![vona_2280.clone()],
            cap_alerts: vec![unrelated_cap.clone()],
            ..Default::default()
        };
        let snapshot = build_unified_snapshot("semeru", &inputs).expect("snapshot");
        let features = extract_features(&snapshot.hazard_polygons);
        let vona = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
            .expect("Semeru VONA ash plume");
        assert_eq!(vona["properties"]["noticenumber"], "2026SMR2280");
        assert_eq!(vona["properties"]["ash_height_above_summit_m"], 800.0);
        assert_eq!(vona["properties"]["ash_height_asl_m"], 4476.0);
        assert_eq!(vona["properties"]["ash_height_source"], "description_regex");

        let matching_cap = CapAlertDetail {
            identifier: "urn:magma:vona:2026smr2280".to_owned(),
            ash_height_m: Some(850.0),
            aviation_color_code: Some("ORANGE".to_owned()),
            ..Default::default()
        };
        let matched_inputs = SnapshotInputs {
            vonas: vec![vona_2280],
            cap_alerts: vec![unrelated_cap, matching_cap],
            ..Default::default()
        };
        let matched_snapshot =
            build_unified_snapshot("semeru", &matched_inputs).expect("matched snapshot");
        let matched_features = extract_features(&matched_snapshot.hazard_polygons);
        let matched_vona = matched_features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
            .expect("matched Semeru VONA ash plume");
        assert_eq!(
            matched_vona["properties"]["ash_height_above_summit_m"],
            850.0
        );
        assert_eq!(matched_vona["properties"]["ash_height_asl_m"], 4526.0);
        assert_eq!(
            matched_vona["properties"]["ash_height_source"],
            "cap_ash_height_m"
        );
    }

    #[test]
    fn unknown_region_returns_not_found_and_empty_helpers() {
        let err = build_unified_snapshot("unknown", &SnapshotInputs::default())
            .expect_err("unknown region must fail");
        assert!(matches!(err, AppError::NotFound(_)));
        assert!(find_region("unknown").is_none());
        assert!(shelters_for_region("unknown").is_empty());
        assert!(build_region_pack_manifest("unknown", Path::new(".")).is_none());
        assert!(simulation_scenarios("unknown").is_none());
    }

    #[test]
    fn cf06_relocation_survey_is_info_only_and_out_of_bbox_is_excluded() {
        let inputs = SnapshotInputs {
            ground_movements: vec![
                GroundMovementItem {
                    id: "gm-active".to_owned(),
                    judul: "Tanggapan Kejadian Gerakan Tanah / Longsor di Pakem".to_owned(),
                    latitude: Some(-7.62),
                    longitude: Some(110.42),
                    deskripsi: Some("Longsor menutup badan jalan utama.".to_owned()),
                    ..Default::default()
                },
                GroundMovementItem {
                    id: "gm-relokasi".to_owned(),
                    judul: "Laporan Pemeriksaan Lahan Relokasi Huntap di Sleman".to_owned(),
                    latitude: Some(-7.66),
                    longitude: Some(110.39),
                    deskripsi: Some("Kajian kelayakan calon lahan hunian tetap.".to_owned()),
                    kerentanan: None,
                    rekomendasi: None,
                    ..Default::default()
                },
                GroundMovementItem {
                    id: "gm-outside".to_owned(),
                    judul: "Kejadian Longsor di Majalengka".to_owned(),
                    latitude: Some(-7.016),
                    longitude: Some(108.281),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let snapshot = build_unified_snapshot("merapi", &inputs).expect("snapshot");
        let features = extract_features(&snapshot.hazard_polygons);

        let active = features
            .iter()
            .find(|f| f["properties"]["report_id"] == "gm-active")
            .expect("active landslide inside bbox");
        assert_eq!(active["properties"]["hazard_type"], "GROUND_MOVEMENT");
        assert_eq!(active["properties"]["routing_action"], "HARD_BLOCK");
        assert_eq!(active["properties"]["buffer_radius_m"], 400.0);

        let relocation = features
            .iter()
            .find(|f| f["properties"]["report_id"] == "gm-relokasi")
            .expect("relocation survey inside bbox");
        assert_eq!(
            relocation["properties"]["hazard_type"],
            "GROUND_MOVEMENT_RELOCATION_INFO"
        );
        assert_eq!(relocation["properties"]["routing_action"], "INFO_ONLY");
        assert_ne!(relocation["properties"]["routing_action"], "HARD_BLOCK");
        assert_eq!(relocation["properties"]["buffer_radius_m"], 200.0);

        assert!(
            !features
                .iter()
                .any(|f| f["properties"]["report_id"] == "gm-outside"),
            "ground movements outside region bbox must be excluded"
        );
    }

    #[test]
    fn absent_reported_radius_does_not_invent_exclusion_radius() {
        let inputs = SnapshotInputs {
            volcanoes: vec![VolcanoItem {
                ga_code: "MER".to_owned(),
                ga_nama_gapi: "Merapi".to_owned(),
                ga_status: 2,
                ..Default::default()
            }],
            ..Default::default()
        };

        let snapshot = build_unified_snapshot("merapi", &inputs).expect("snapshot");
        let features = extract_features(&snapshot.hazard_polygons);
        assert!(
            !features
                .iter()
                .any(|f| f["properties"]["hazard_type"] == "VOLCANO_EXCLUSION_RADIUS")
        );
    }

    #[test]
    fn simulation_scenarios_stamp_is_simulated_true_on_all_features() {
        for region_id in ["merapi", "semeru"] {
            let scenarios = simulation_scenarios(region_id).expect("pilot scenarios");
            assert_eq!(scenarios.len(), 3);
            assert_eq!(
                scenarios[0].scenario_id,
                format!("{region_id}-eruption-lv4")
            );
            assert_eq!(
                scenarios[1].scenario_id,
                format!("{region_id}-vona-red-shift")
            );
            assert_eq!(
                scenarios[2].scenario_id,
                format!("{region_id}-bridge-landslide")
            );

            for scenario in &scenarios {
                assert!(scenario.is_simulated);
                let features = extract_features(&scenario.hazard_polygons);
                assert!(!features.is_empty());
                for feature in features {
                    assert_eq!(feature["properties"]["is_simulated"], true);
                }
            }
        }
    }

    #[test]
    fn additional_volcano_requires_complete_assets_and_correct_krb_source() {
        let dir =
            std::env::temp_dir().join(format!("sigap-region-registry-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let write = |name: &str, payload: &Value| {
            std::fs::write(dir.join(name), serde_json::to_vec(payload).unwrap()).unwrap();
        };
        write(
            "awu.region.json",
            &json!({
                "region_id":"awu", "name":"Awu", "volcano_code":"AWU", "smithsonian_id":0,
                "center_lat":3.682, "center_lng":125.45, "bbox":[125.3,3.55,125.7,3.85],
                "version":"test-only", "pmtiles_bytes":0, "graph_bytes":0, "shelters_count":0
            }),
        );
        assert!(find_region_in_dir("awu", &dir).is_none());
        write(
            "awu.graph.json",
            &json!({"region_id":"awu","nodes":[{"id":1},{"id":2}],"edges":[{"id":"a","from":1,"to":2}]}),
        );
        let geometry = json!({"type":"Polygon","coordinates":[[[125.40,3.60],[125.50,3.60],[125.50,3.70],[125.40,3.60]]]});
        let mut zones = json!({
            "type":"FeatureCollection", "source":"https://example.test/invalid", "edition":2016,
            "features":[
                {"type":"Feature","geometry":geometry,"properties":{"namobj":"Awu","indga":2}},
                {"type":"Feature","geometry":geometry,"properties":{"namobj":"Awu","indga":3}}
            ]
        });
        write("awu.krb.geojson", &zones);
        assert!(find_region_in_dir("awu", &dir).is_none());

        zones["source"] =
            json!("https://vsi.esdm.go.id/portalmbg/api/download-asset/ga/krb/vector/AWU");
        write("awu.krb.geojson", &zones);
        assert!(
            supported_regions_in_dir(&dir)
                .iter()
                .any(|r| r.region_id == "awu")
        );
        let manifest = build_region_pack_manifest("awu", &dir).unwrap();
        assert!(manifest.graph_available_locally);
        assert!(manifest.official_krb_zones.is_some());
        assert!(!manifest.pmtiles_available_locally);
        let region = find_region_in_dir("AWU", &dir).unwrap();
        assert_eq!(
            build_snapshot_for_region(region, &SnapshotInputs::default())
                .unwrap()
                .region_id,
            "awu"
        );
        for file in ["awu.region.json", "awu.krb.geojson", "awu.graph.json"] {
            std::fs::remove_file(dir.join(file)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn region_pack_manifest_reports_local_assets_without_sample_shelters() {
        let regions = supported_regions();
        assert_eq!(regions.len(), 2);

        for region in &regions {
            let shelters = shelters_for_region(&region.region_id);
            assert_eq!(shelters.len(), 15);
            assert_eq!(shelters.len(), region.shelters_count);
            let mut seen_ids = HashSet::new();
            let [min_lng, min_lat, max_lng, max_lat] = region.bbox;
            for shelter in &shelters {
                assert!(
                    seen_ids.insert(shelter.shelter_id.as_str()),
                    "duplicate shelter_id {}",
                    shelter.shelter_id
                );
                assert!(
                    shelter.lng > min_lng
                        && shelter.lng < max_lng
                        && shelter.lat > min_lat
                        && shelter.lat < max_lat,
                    "shelter {} ({}, {}) must lie strictly within {} bbox {:?}",
                    shelter.shelter_id,
                    shelter.lat,
                    shelter.lng,
                    region.region_id,
                    region.bbox
                );
                let summit_dist_km = crate::hazard::geometry::haversine_distance_km(
                    region.center_lat,
                    region.center_lng,
                    shelter.lat,
                    shelter.lng,
                );
                assert!(
                    summit_dist_km > 6.0,
                    "shelter {} is only {:.2} km from {} summit (must be > 6 km)",
                    shelter.shelter_id,
                    summit_dist_km,
                    region.region_id
                );
                assert!(shelter.validated_safe);
            }
        }

        let tmp_dir =
            std::env::temp_dir().join(format!("sigap-rute-pack-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).expect("create temp pack dir");

        let missing = build_region_pack_manifest("merapi", &tmp_dir).expect("merapi manifest");
        assert!(!missing.pmtiles_available_locally);
        assert_eq!(missing.pmtiles_url, "/packs/merapi.pmtiles");
        assert!(
            !missing.notes.contains(tmp_dir.to_string_lossy().as_ref()),
            "manifest notes must not expose host filesystem paths"
        );
        assert!(missing.shelters.is_empty());
        assert!(missing.road_graph_sample.is_null());

        let pmtiles_payload = b"PMTiles\x03mock-archive";
        let custom_graph = json!({
            "region_id": "merapi",
            "version": "2026.12.1",
            "nodes": [
                { "id": 100, "lat": -7.60, "lng": 110.42 },
                { "id": 101, "lat": -7.62, "lng": 110.43 }
            ],
            "edges": [
                {
                    "id": "disk-e1",
                    "from": 100,
                    "to": 101,
                    "name": "Jl. Disk Test",
                    "highway_type": "primary",
                    "length_m": 2500.0,
                    "speed_mps": 13.9,
                    "coordinates": [[110.42, -7.60], [110.43, -7.62]]
                }
            ]
        });
        let custom_graph_bytes = serde_json::to_vec(&custom_graph).expect("serialize custom graph");
        std::fs::write(tmp_dir.join("merapi.pmtiles"), pmtiles_payload)
            .expect("write dummy pmtiles");
        std::fs::write(tmp_dir.join("merapi.graph.json"), &custom_graph_bytes)
            .expect("write custom graph");

        let disk_regions = supported_regions_in_dir(&tmp_dir);
        let merapi_def = disk_regions
            .iter()
            .find(|r| r.region_id == "merapi")
            .expect("merapi region def");
        assert_eq!(merapi_def.pmtiles_bytes, pmtiles_payload.len() as u64);
        assert_eq!(merapi_def.graph_bytes, custom_graph_bytes.len() as u64);
        assert_eq!(merapi_def.shelters_count, 15);

        let present = build_region_pack_manifest("merapi", &tmp_dir).expect("merapi manifest");
        assert!(present.pmtiles_available_locally);
        assert!(present.graph_available_locally);
        assert!(!present.notes.contains(tmp_dir.to_string_lossy().as_ref()));
        assert_eq!(present.road_graph_sample["edges"][0]["id"], "disk-e1");

        // Second load hits the Arc cache.
        let cached_a = road_graph_for_region_in_dir("merapi", &tmp_dir);
        let cached_b = road_graph_for_region_in_dir("merapi", &tmp_dir);
        assert!(Arc::ptr_eq(&cached_a, &cached_b));

        // Malformed graph JSON falls back to the sample graph without failing.
        std::fs::write(tmp_dir.join("semeru.graph.json"), b"{not valid json")
            .expect("write malformed graph");
        assert!(road_graph_for_region_in_dir("semeru", &tmp_dir).is_null());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn cap_notice_prefix_does_not_match_longer_identifier() {
        let cap_1417 = CapAlertDetail {
            identifier: "2026SMR1417".to_owned(),
            ash_height_m: Some(500.0),
            aviation_color_code: Some("ORANGE".to_owned()),
            ..Default::default()
        };
        let vona_141 = VonaItem {
            noticenumber: "2026SMR141".to_owned(),
            code_id: "SMR".to_owned(),
            cu_code: "ORANGE".to_owned(),
            ..Default::default()
        };

        assert!(match_cap_for_vona(&vona_141, &[&cap_1417]).is_none());

        let cap_141_urn = CapAlertDetail {
            identifier: "urn:magma:vona:2026SMR141".to_owned(),
            ash_height_m: Some(600.0),
            ..Default::default()
        };
        assert_eq!(
            match_cap_for_vona(&vona_141, &[&cap_1417, &cap_141_urn])
                .map(|c| c.identifier.as_str()),
            Some("urn:magma:vona:2026SMR141")
        );
    }

    #[test]
    fn newer_green_or_yellow_vona_suppresses_older_orange_ash_plume() {
        let semeru_info = VonaVolcanoInfo {
            code: Some("SMR".to_owned()),
            name: Some("Semeru".to_owned()),
            latitude: Some(-8.108),
            longitude: Some(112.92),
            elevation: Some(3676.0),
        };
        let older_orange = VonaItem {
            uuid: "vona-smr-older".to_owned(),
            noticenumber: "2026SMR2280".to_owned(),
            issued_utc: Some("2026-12-05T05:39:00Z".to_owned()),
            code_id: "SMR".to_owned(),
            smithsonian_id: Some(263300),
            volcano: "Semeru".to_owned(),
            cu_code: "ORANGE".to_owned(),
            vch_other: Some("Ash cloud moving to south.".to_owned()),
            description: Some(
                "Best estimate of ash-cloud top is around (4476 M) above sea level or (800 M) above summit. Ash cloud moving to south.".to_owned(),
            ),
            volcano_information: Some(semeru_info.clone()),
            ..Default::default()
        };

        for downgraded_color in ["GREEN", "YELLOW"] {
            let newer_downgraded = VonaItem {
                uuid: format!("vona-smr-{downgraded_color}"),
                noticenumber: "2026SMR2290".to_owned(),
                issued_utc: Some("2026-12-05T09:00:00Z".to_owned()),
                code_id: "SMR".to_owned(),
                smithsonian_id: Some(263300),
                volcano: "Semeru".to_owned(),
                cu_code: downgraded_color.to_owned(),
                description: Some("Volcanic activity subsided.".to_owned()),
                volcano_information: Some(semeru_info.clone()),
                ..Default::default()
            };

            let inputs = SnapshotInputs {
                vonas: vec![newer_downgraded, older_orange.clone()],
                ..Default::default()
            };
            let snapshot = build_unified_snapshot("semeru", &inputs).expect("semeru snapshot");
            assert_eq!(
                snapshot.volcano_summary.vona_color.as_deref(),
                Some(downgraded_color)
            );
            let features = extract_features(&snapshot.hazard_polygons);
            assert!(
                !features
                    .iter()
                    .any(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME"),
                "newer {downgraded_color} VONA must suppress older ORANGE ash plume"
            );
        }
    }

    #[test]
    fn cap_region_matching_rejects_emergency_substring_false_positive() {
        let merapi = find_region("merapi").expect("merapi region");
        let unrelated_emergency = CapAlertDetail {
            identifier: "urn:oasis:names:tc:emergency:cap:1.2".to_owned(),
            headline: Some("National emergency broadcast test".to_owned()),
            instruction: Some("Avoid 99 km test radius.".to_owned()),
            ..Default::default()
        };
        assert!(!cap_matches_region(
            &unrelated_emergency,
            &merapi,
            "Merapi",
            &[],
            None
        ));

        let inputs = SnapshotInputs {
            cap_alerts: vec![unrelated_emergency],
            ..Default::default()
        };
        let snapshot = build_unified_snapshot("merapi", &inputs).expect("snapshot");
        assert!(snapshot.volcano_summary.official_recommendations.is_empty());

        let merapi_notice_cap = CapAlertDetail {
            identifier: "2026MER0010".to_owned(),
            ..Default::default()
        };
        assert!(cap_matches_region(
            &merapi_notice_cap,
            &merapi,
            "Merapi",
            &[],
            None
        ));
    }

    #[test]
    fn out_of_bbox_or_nan_volcano_and_vona_coords_fallback_to_region_center() {
        let merapi = find_region("merapi").expect("merapi region");
        let inputs = SnapshotInputs {
            volcanoes: vec![VolcanoItem {
                ga_code: "MER".to_owned(),
                ga_nama_gapi: "Merapi".to_owned(),
                ga_lat_gapi: Some(0.0),
                ga_lon_gapi: Some(0.0),
                ga_status: 3,
                ..Default::default()
            }],
            vars: vec![VarItem {
                gunung_api: VarVolcano {
                    code: "MER".to_owned(),
                    nama: "Merapi".to_owned(),
                    status: 3,
                    koordinat: Some(VarCoordinates {
                        latitude: Some(110.446),
                        longitude: Some(-7.542),
                    }),
                    elevation: Some(2968.0),
                },
                laporan_terakhir: Some(VarReport {
                    rekomendasi: vec!["Dilarang beraktivitas dalam radius 3 km dari puncak.".to_owned()],
                    ..Default::default()
                }),
            }],
            vonas: vec![VonaItem {
                noticenumber: "2026MER0020".to_owned(),
                code_id: "MER".to_owned(),
                cu_code: "ORANGE".to_owned(),
                vch_other: Some("Ash cloud moving to south.".to_owned()),
                description: Some(
                    "Best estimate of ash-cloud top is around (3968 M) above sea level or (1000 M) above summit. Ash cloud moving to south.".to_owned(),
                ),
                volcano_information: Some(VonaVolcanoInfo {
                    code: Some("MER".to_owned()),
                    name: Some("Merapi".to_owned()),
                    latitude: Some(f64::NAN),
                    longitude: Some(110.446),
                    elevation: Some(2968.0),
                }),
                ..Default::default()
            }],
            ..Default::default()
        };

        let snapshot = build_unified_snapshot("merapi", &inputs).expect("snapshot");
        let features = extract_features(&snapshot.hazard_polygons);
        let vona = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
            .expect("vona ash plume");
        let apex = &vona["geometry"]["coordinates"][0][0];
        assert!((apex[0].as_f64().unwrap() - merapi.center_lng).abs() < 1e-6);
        assert!((apex[1].as_f64().unwrap() - merapi.center_lat).abs() < 1e-6);

        let radius = features
            .iter()
            .find(|f| f["properties"]["hazard_type"] == "VOLCANO_EXCLUSION_RADIUS")
            .expect("exclusion radius");
        let ring = radius["geometry"]["coordinates"][0]
            .as_array()
            .expect("polygon ring");
        for pt in ring {
            let lng = pt[0].as_f64().expect("finite lng");
            let lat = pt[1].as_f64().expect("finite lat");
            assert!(is_in_bbox(lat, lng, merapi.bbox));
        }
    }
}
