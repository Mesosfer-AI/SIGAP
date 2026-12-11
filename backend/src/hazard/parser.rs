use std::sync::OnceLock;

use regex::Regex;

use crate::hazard::sanitizer::html_to_plain_text;
use crate::models::magma::{CapAlertDetail, GroundMovementItem, VonaItem};

const SINGLE_SECTOR_HALF_ANGLE_DEG: f64 = 25.0;
const SECTOR_WING_MARGIN_DEG: f64 = 12.5;
const MAX_SECTOR_HALF_ANGLE_DEG: f64 = 90.0;
const ASH_PLUME_HALF_ANGLE_DEG: f64 = 30.0;
const DEFAULT_PLUME_REACH_KM: f64 = 5.0;
const MIN_OBSERVED_PLUME_REACH_KM: f64 = 8.0;
const MAX_OBSERVED_PLUME_REACH_KM: f64 = 20.0;

const TITLE_RELOCATION_KEYWORDS: &[&str] = &[
    "relokasi",
    "calon lahan",
    "huntap",
    "hunian tetap",
    "kelayakan lahan",
];

const DESC_RELOCATION_PHRASES: &[&str] = &[
    "calon lahan",
    "lahan relokasi",
    "lokasi relokasi",
    "kelayakan lahan",
    "huntap",
    "hunian tetap",
];

const ACTIVE_LANDSLIDE_TITLE_MARKERS: &[&str] =
    &["kejadian gerakan tanah", "bencana gerakan tanah", "longsor"];

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedSector {
    pub bearing_deg: f64,
    pub half_angle_deg: f64,
    pub radius_km: f64,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExtractedVolcanoZones {
    pub circular_radius_km: Option<f64>,
    pub sectors: Vec<ExtractedSector>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedAshHeight {
    pub above_summit_m: f64,
    pub asl_m: f64,
    pub source: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedAshPlume {
    pub direction_label: String,
    pub bearing_deg: f64,
    pub half_angle_deg: f64,
    pub reach_km: f64,
    pub ash_height: Option<ResolvedAshHeight>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundMovementClass {
    ActiveLandslide,
    RelocationSurvey,
}

fn radius_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\bradius\s+(?:radial\s+)?(\d+(?:[.,]\d+)?)\s*(?:km|kilometer)\b")
            .expect("valid radius regex")
    })
}

fn following_sector_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*(?:(?:ke|untuk|di|pada)\s+)?(?:perluasan\s+)?sektor(?:al)?\b")
            .expect("valid following-sector regex")
    })
}

fn sector_anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\b(?:perluasan\s+)?sektor(?:al)?\b").expect("valid sector-anchor regex")
    })
}

fn km_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s*(?:km|kilometer)\b").expect("valid km regex")
    })
}

fn prefix_km_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\d+(?:[.,]\d+)?)\s*(?:km|kilometer)\s*(?:(?:ke|untuk|di|pada)\s*)?$")
            .expect("valid prefix-km regex")
    })
}

fn id_compass_atom_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:timur\s*laut|barat\s*daya|barat\s*laut|tenggara|utara|timur|selatan|barat)\b",
        )
        .expect("valid Indonesian compass atom regex")
    })
}

fn id_direction_chain_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:timur\s*laut|barat\s*daya|barat\s*laut|tenggara|utara|timur|selatan|barat)\b(?:(?:,\s*(?:dan|serta|hingga|sampai)\s+|\s*[-–/,]\s*|\s+(?:dan|serta|hingga|sampai)\s+|\s+)\b(?:timur\s*laut|barat\s*daya|barat\s*laut|tenggara|utara|timur|selatan|barat)\b)*",
        )
        .expect("valid Indonesian direction chain regex")
    })
}

fn id_ke_arah_direction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\bke\s+(?:arah\s+)?(?:bagian\s+)?(\b(?:timur\s*laut|barat\s*daya|barat\s*laut|tenggara|utara|timur|selatan|barat)\b(?:(?:,\s*(?:dan|serta|hingga|sampai)\s+|\s*[-–/,]\s*|\s+(?:dan|serta|hingga|sampai)\s+|\s+)\b(?:timur\s*laut|barat\s*daya|barat\s*laut|tenggara|utara|timur|selatan|barat)\b)*)",
        )
        .expect("valid Indonesian ke-arah direction regex")
    })
}

fn en_to_direction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:to|towards?)\s+(?:the\s+)?(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b(?:(?:\s*[-–/]\s*|\s+and\s+)(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b)?",
        )
        .expect("valid English destination direction regex")
    })
}

fn en_moving_direction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:moving|drifting|blowing|heading)\s+(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b(?:(?:\s*[-–/]\s*|\s+and\s+)(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b)?",
        )
        .expect("valid English moving direction regex")
    })
}

fn en_standalone_direction_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b(?:(?:\s*[-–/]\s*|\s+and\s+)(north[\s-]*east|north[\s-]*west|south[\s-]*east|south[\s-]*west|north|east|south|west)\b)?",
        )
        .expect("valid English standalone direction regex")
    })
}

fn vona_asl_summit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?is)\(?\s*(\d+(?:\.\d+)?)\s*m\b\s*\)?\s*above\s+sea\s+level.*?\(?\s*(\d+(?:\.\d+)?)\s*m\b\s*\)?\s*above\s+summit",
        )
        .expect("valid VONA ASL/summit regex")
    })
}

fn vona_summit_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\(?\s*(\d+(?:\.\d+)?)\s*m\b\s*\)?\s*above\s+summit")
            .expect("valid VONA summit-only regex")
    })
}

pub fn volcano_status_label(status_level: i32) -> &'static str {
    match status_level {
        1 => "Level I (Normal)",
        2 => "Level II (Waspada)",
        3 => "Level III (Siaga)",
        4 => "Level IV (Awas)",
        _ => "Unknown",
    }
}

pub fn fallback_radius_for_status(status_level: i32) -> Option<f64> {
    match status_level {
        4 => Some(5.0),
        3 => Some(3.0),
        2 => Some(1.5),
        _ => None,
    }
}

// CF-03: MAGMA API provides textual recommendations instead of vector polygons.
pub fn extract_volcano_zones(texts: &[String], status_level: i32) -> ExtractedVolcanoZones {
    let mut circular_radius_km: Option<f64> = None;
    let mut sectors: Vec<ExtractedSector> = Vec::new();

    for text in texts {
        let plain = html_to_plain_text(text);
        for raw_line in plain.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }

            if let Some(radius) = extract_max_circular_radius(line) {
                circular_radius_km = Some(circular_radius_km.map_or(radius, |cur| cur.max(radius)));
            }

            for sector in extract_sectors_from_line(line) {
                merge_sector(&mut sectors, sector);
            }
        }
    }

    if circular_radius_km.is_none() {
        circular_radius_km = fallback_radius_for_status(status_level);
    }

    ExtractedVolcanoZones {
        circular_radius_km,
        sectors,
    }
}

// CF-02: JSON VONA swaps `vch_asl` and `vch_summit`; prefer CAP or description text first.
pub fn resolve_vona_ash_height(
    vona: &VonaItem,
    cap_ash_height_m: Option<f64>,
) -> Option<ResolvedAshHeight> {
    let elevation = vona
        .volcano_information
        .as_ref()
        .and_then(|info| info.elevation)
        .filter(|e| e.is_finite() && *e > 0.0)
        .unwrap_or(0.0);

    if let Some(height) = cap_ash_height_m.filter(|h| h.is_finite() && *h > 0.0) {
        return Some(ResolvedAshHeight {
            above_summit_m: height,
            asl_m: elevation + height,
            source: "cap_ash_height_m",
        });
    }

    if let Some(desc) = vona.description.as_deref() {
        if let Some(caps) = vona_asl_summit_re().captures(desc)
            && let (Some(asl_m), Some(above_summit_m)) =
                (parse_positive_f64(&caps[1]), parse_positive_f64(&caps[2]))
        {
            return Some(ResolvedAshHeight {
                above_summit_m,
                asl_m,
                source: "description_regex",
            });
        }

        if let Some(caps) = vona_summit_only_re().captures(desc)
            && let Some(above_summit_m) = parse_positive_f64(&caps[1])
        {
            return Some(ResolvedAshHeight {
                above_summit_m,
                asl_m: elevation + above_summit_m,
                source: "description_regex",
            });
        }
    }

    if let Some(raw_asl) = vona.vch_asl.filter(|v| v.is_finite() && *v > 0.0) {
        if elevation > 0.0 && raw_asl < elevation {
            return Some(ResolvedAshHeight {
                above_summit_m: raw_asl,
                asl_m: elevation + raw_asl,
                source: "vona_swapped_fallback",
            });
        }

        if let Some(neg_summit) = vona.vch_summit.filter(|s| s.is_finite() && *s < 0.0) {
            let asl_m = if elevation > 0.0 {
                elevation + raw_asl
            } else {
                (raw_asl + neg_summit).max(0.0) + raw_asl
            };
            return Some(ResolvedAshHeight {
                above_summit_m: raw_asl,
                asl_m,
                source: "vona_swapped_fallback",
            });
        }

        if let Some(raw_summit) = vona.vch_summit.filter(|s| s.is_finite() && *s > 0.0) {
            if elevation == 0.0 && raw_summit > raw_asl {
                return Some(ResolvedAshHeight {
                    above_summit_m: raw_asl,
                    asl_m: raw_summit + 2.0 * raw_asl,
                    source: "vona_swapped_fallback",
                });
            }

            let consistent = if elevation > 0.0 {
                raw_asl >= raw_summit && ((raw_summit + elevation) - raw_asl).abs() <= 50.0
            } else {
                raw_asl >= raw_summit
            };
            if consistent {
                return Some(ResolvedAshHeight {
                    above_summit_m: raw_summit,
                    asl_m: raw_asl,
                    source: "vona_raw_fields",
                });
            }
        }
    }

    None
}

pub fn parse_vona_ash_plume(
    vona: &VonaItem,
    cap_alert: Option<&CapAlertDetail>,
    var_wind_desc: Option<&str>,
) -> Option<ParsedAshPlume> {
    let active_color = is_plume_color(&vona.cu_code)
        || cap_alert
            .and_then(|alert| alert.aviation_color_code.as_deref())
            .is_some_and(is_plume_color);
    if !active_color {
        return None;
    }

    let (direction_label, bearing_deg) = resolve_plume_direction(vona, cap_alert, var_wind_desc)?;
    let cap_height = cap_alert.and_then(|alert| alert.ash_height_m);
    let ash_height = resolve_vona_ash_height(vona, cap_height);

    let reach_km = match &ash_height {
        Some(height) if height.above_summit_m > 0.0 => ((height.above_summit_m / 100.0) * 1.2)
            .clamp(MIN_OBSERVED_PLUME_REACH_KM, MAX_OBSERVED_PLUME_REACH_KM),
        _ => DEFAULT_PLUME_REACH_KM,
    };

    Some(ParsedAshPlume {
        direction_label,
        bearing_deg,
        half_angle_deg: ASH_PLUME_HALF_ANGLE_DEG,
        reach_km,
        ash_height,
    })
}

// CF-06: distinguish relocation-site feasibility studies from active landslides before blocking roads.
pub fn classify_ground_movement(item: &GroundMovementItem) -> GroundMovementClass {
    let title = html_to_plain_text(&item.judul).to_lowercase();
    if TITLE_RELOCATION_KEYWORDS
        .iter()
        .any(|keyword| title.contains(keyword))
    {
        return GroundMovementClass::RelocationSurvey;
    }

    if ACTIVE_LANDSLIDE_TITLE_MARKERS
        .iter()
        .any(|marker| title.contains(marker))
    {
        return GroundMovementClass::ActiveLandslide;
    }

    let description = item
        .deskripsi
        .as_deref()
        .map(html_to_plain_text)
        .unwrap_or_default()
        .to_lowercase();

    if DESC_RELOCATION_PHRASES
        .iter()
        .any(|phrase| description.contains(phrase))
    {
        GroundMovementClass::RelocationSurvey
    } else {
        GroundMovementClass::ActiveLandslide
    }
}

fn parse_positive_f64(raw: &str) -> Option<f64> {
    raw.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn is_plume_color(code: &str) -> bool {
    matches!(code.trim().to_ascii_uppercase().as_str(), "ORANGE" | "RED")
}

fn extract_max_circular_radius(line: &str) -> Option<f64> {
    let mut max_km: Option<f64> = None;
    for caps in radius_re().captures_iter(line) {
        let Some(full) = caps.get(0) else { continue };
        if following_sector_re().is_match(&line[full.end()..]) {
            continue;
        }
        if let Some(km) = parse_positive_f64(&caps[1]) {
            max_km = Some(max_km.map_or(km, |cur| cur.max(km)));
        }
    }
    max_km
}

fn find_first_circular_radius_start(segment: &str) -> Option<usize> {
    for caps in radius_re().captures_iter(segment) {
        let Some(full) = caps.get(0) else { continue };
        if !following_sector_re().is_match(&segment[full.end()..]) {
            return Some(full.start());
        }
    }
    None
}

fn extract_sectors_from_line(line: &str) -> Vec<ExtractedSector> {
    let anchors: Vec<_> = sector_anchor_re().find_iter(line).collect();
    if anchors.is_empty() {
        return Vec::new();
    }

    let mut extracted = Vec::new();
    for (idx, anchor) in anchors.iter().enumerate() {
        let seg_start = anchor.start();
        let mut seg_end = anchors.get(idx + 1).map_or(line.len(), |next| next.start());

        // Avoid bleeding a trailing distance that actually introduces the next sector clause.
        if idx + 1 < anchors.len()
            && let Some(trailing) = prefix_km_re().find(&line[seg_start..seg_end])
        {
            seg_end = seg_start + trailing.start();
        }

        let mut segment = &line[seg_start..seg_end];
        if let Some(radius_pos) = find_first_circular_radius_start(segment) {
            segment = &segment[..radius_pos];
        }

        let after_anchor = &segment[anchor.len().min(segment.len())..];
        let directions = extract_id_sector_directions(after_anchor);
        if directions.is_empty() {
            continue;
        }

        let radius_km = extract_max_km(after_anchor).or_else(|| {
            let prev_end = if idx == 0 { 0 } else { anchors[idx - 1].end() };
            prefix_km_re()
                .captures(&line[prev_end..seg_start])
                .and_then(|caps| parse_positive_f64(&caps[1]))
        });

        let Some(radius_km) = radius_km else {
            continue;
        };

        for (label, bearing_deg, half_angle_deg) in directions {
            extracted.push(ExtractedSector {
                bearing_deg,
                half_angle_deg,
                radius_km,
                label,
            });
        }
    }

    extracted
}

fn extract_max_km(text: &str) -> Option<f64> {
    km_re()
        .captures_iter(text)
        .filter_map(|caps| parse_positive_f64(&caps[1]))
        .reduce(f64::max)
}

fn merge_sector(sectors: &mut Vec<ExtractedSector>, incoming: ExtractedSector) {
    if let Some(existing) = sectors
        .iter_mut()
        .find(|s| angular_distance_deg(s.bearing_deg, incoming.bearing_deg) < 0.5)
    {
        existing.radius_km = existing.radius_km.max(incoming.radius_km);
        existing.half_angle_deg = existing.half_angle_deg.max(incoming.half_angle_deg);
    } else {
        sectors.push(incoming);
    }
}

fn extract_id_sector_directions(text: &str) -> Vec<(String, f64, f64)> {
    let Some(chain) = id_direction_chain_re().find(text) else {
        return Vec::new();
    };
    let items = extract_id_compass_chain(chain.as_str());
    if items.is_empty() {
        return Vec::new();
    }
    if items.len() == 1 {
        let (label, bearing) = items[0];
        return vec![(label.to_owned(), bearing, SINGLE_SECTOR_HALF_ANGLE_DEG)];
    }

    let bearings: Vec<f64> = items.iter().map(|(_, b)| *b).collect();
    if let Some(arc) = minimal_covering_arc(&bearings)
        && arc.span_deg <= 180.0
        && arc.max_interior_step_deg <= 90.0
    {
        let label = items
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join("-");
        let half_angle =
            (arc.span_deg / 2.0 + SECTOR_WING_MARGIN_DEG).min(MAX_SECTOR_HALF_ANGLE_DEG);
        return vec![(label, arc.center_deg, half_angle)];
    }

    items
        .into_iter()
        .map(|(label, bearing)| (label.to_owned(), bearing, SINGLE_SECTOR_HALF_ANGLE_DEG))
        .collect()
}

fn extract_id_compass_chain(chain: &str) -> Vec<(&'static str, f64)> {
    let mut items: Vec<(&'static str, f64)> = Vec::new();
    for m in id_compass_atom_re().find_iter(chain) {
        if let Some((label, bearing)) = normalize_indonesian_compass(m.as_str())
            && !items
                .iter()
                .any(|(_, existing)| angular_distance_deg(*existing, bearing) < 0.5)
        {
            items.push((label, bearing));
        }
    }
    items
}

fn resolve_plume_direction(
    vona: &VonaItem,
    cap_alert: Option<&CapAlertDetail>,
    var_wind_desc: Option<&str>,
) -> Option<(String, f64)> {
    if let Some(other) = vona.vch_other.as_deref()
        && let Some(dir) =
            parse_english_direction(other, true).or_else(|| parse_indonesian_direction(other, true))
    {
        return Some(dir);
    }

    if let Some(desc) = vona.description.as_deref()
        && let Some(dir) =
            parse_english_direction(desc, false).or_else(|| parse_indonesian_direction(desc, false))
    {
        return Some(dir);
    }

    if let Some(cap_desc) = cap_alert.and_then(|alert| alert.description.as_deref())
        && let Some(dir) = parse_english_direction(cap_desc, false)
            .or_else(|| parse_indonesian_direction(cap_desc, false))
    {
        return Some(dir);
    }

    if let Some(wind_desc) = var_wind_desc {
        let plain = html_to_plain_text(wind_desc);
        if let Some(dir) = parse_indonesian_direction(&plain, true)
            .or_else(|| parse_english_direction(&plain, false))
        {
            return Some(dir);
        }
    }

    None
}

fn parse_english_direction(text: &str, allow_standalone: bool) -> Option<(String, f64)> {
    if let Some(caps) = en_to_direction_re().captures(text) {
        return combine_compass_capture(&caps, normalize_english_compass);
    }
    if let Some(caps) = en_moving_direction_re().captures(text) {
        return combine_compass_capture(&caps, normalize_english_compass);
    }
    if allow_standalone && let Some(caps) = en_standalone_direction_re().captures(text) {
        return combine_compass_capture(&caps, normalize_english_compass);
    }
    None
}

fn parse_indonesian_direction(text: &str, allow_standalone: bool) -> Option<(String, f64)> {
    if let Some(caps) = id_ke_arah_direction_re().captures(text) {
        return combine_indonesian_chain(&caps[1]);
    }
    if allow_standalone && let Some(chain) = id_direction_chain_re().find(text) {
        return combine_indonesian_chain(chain.as_str());
    }
    None
}

fn combine_indonesian_chain(chain: &str) -> Option<(String, f64)> {
    let items = extract_id_compass_chain(chain);
    let &(first_label, first_bearing) = items.first()?;
    if items.len() == 1 {
        return Some((first_label.to_owned(), first_bearing));
    }

    let bearings: Vec<f64> = items.iter().map(|(_, b)| *b).collect();
    if let Some(arc) = minimal_covering_arc(&bearings)
        && arc.span_deg <= 180.0
        && arc.max_interior_step_deg <= 90.0
    {
        let label = items
            .iter()
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join("-");
        Some((label, arc.center_deg))
    } else {
        Some((first_label.to_owned(), first_bearing))
    }
}

fn combine_compass_capture(
    caps: &regex::Captures<'_>,
    normalize: fn(&str) -> Option<(&'static str, f64)>,
) -> Option<(String, f64)> {
    let (label1, bearing1) = normalize(&caps[1])?;
    let Some(second) = caps.get(2) else {
        return Some((label1.to_owned(), bearing1));
    };
    let Some((label2, bearing2)) = normalize(second.as_str()) else {
        return Some((label1.to_owned(), bearing1));
    };
    let (mid, span) = midpoint_bearing_deg(bearing1, bearing2);
    if span < 0.5 || span > 90.0 {
        Some((label1.to_owned(), bearing1))
    } else {
        Some((format!("{label1}-{label2}"), mid))
    }
}

fn normalize_indonesian_compass(raw: &str) -> Option<(&'static str, f64)> {
    let compact: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    match compact.as_str() {
        "utara" => Some(("utara", 0.0)),
        "timurlaut" => Some(("timur laut", 45.0)),
        "timur" => Some(("timur", 90.0)),
        "tenggara" => Some(("tenggara", 135.0)),
        "selatan" => Some(("selatan", 180.0)),
        "baratdaya" => Some(("barat daya", 225.0)),
        "barat" => Some(("barat", 270.0)),
        "baratlaut" => Some(("barat laut", 315.0)),
        _ => None,
    }
}

fn normalize_english_compass(raw: &str) -> Option<(&'static str, f64)> {
    let compact: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    match compact.as_str() {
        "north" => Some(("north", 0.0)),
        "northeast" => Some(("northeast", 45.0)),
        "east" => Some(("east", 90.0)),
        "southeast" => Some(("southeast", 135.0)),
        "south" => Some(("south", 180.0)),
        "southwest" => Some(("southwest", 225.0)),
        "west" => Some(("west", 270.0)),
        "northwest" => Some(("northwest", 315.0)),
        _ => None,
    }
}

struct ArcCoverage {
    center_deg: f64,
    span_deg: f64,
    max_interior_step_deg: f64,
}

fn minimal_covering_arc(bearings: &[f64]) -> Option<ArcCoverage> {
    if bearings.is_empty() {
        return None;
    }
    let mut sorted: Vec<f64> = bearings.iter().map(|b| b.rem_euclid(360.0)).collect();
    sorted.sort_by(f64::total_cmp);
    if sorted.len() == 1 {
        return Some(ArcCoverage {
            center_deg: sorted[0],
            span_deg: 0.0,
            max_interior_step_deg: 0.0,
        });
    }

    let n = sorted.len();
    let mut gaps = Vec::with_capacity(n);
    for i in 0..n - 1 {
        gaps.push(sorted[i + 1] - sorted[i]);
    }
    gaps.push((sorted[0] + 360.0) - sorted[n - 1]);

    let (max_idx, &max_gap) = gaps
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))?;

    let max_interior_step_deg = gaps
        .iter()
        .enumerate()
        .filter(|(idx, _)| *idx != max_idx)
        .map(|(_, &gap)| gap)
        .fold(0.0_f64, f64::max);

    let span_deg = (360.0 - max_gap).clamp(0.0, 360.0);
    let arc_start = sorted[(max_idx + 1) % n];
    let center_deg = (arc_start + span_deg / 2.0).rem_euclid(360.0);

    Some(ArcCoverage {
        center_deg,
        span_deg,
        max_interior_step_deg,
    })
}

fn midpoint_bearing_deg(a: f64, b: f64) -> (f64, f64) {
    let diff = (b - a + 540.0).rem_euclid(360.0) - 180.0;
    let mid = (a + diff / 2.0).rem_euclid(360.0);
    (mid, diff.abs())
}

fn angular_distance_deg(a: f64, b: f64) -> f64 {
    ((b - a + 540.0).rem_euclid(360.0) - 180.0).abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::magma::VonaVolcanoInfo;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    fn semeru_vona_2026smr2280() -> VonaItem {
        VonaItem {
            uuid: "0f1ce343-6e7d-4901-a279-15d81659b6ea".to_owned(),
            noticenumber: "2026SMR2280".to_owned(),
            code_id: "SMR".to_owned(),
            volcano: "Semeru".to_owned(),
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(2876.0),
            vch_asl: Some(800.0),
            vch_other: Some("Ash cloud moving to south.".to_owned()),
            description: Some(
                "Eruption with volcanic ash cloud at 0159 UTC (0859 local). Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. May be higher than what can be observed clearly. Source of height data: ground observer. Ash cloud moving to south.".to_owned(),
            ),
            volcano_information: Some(VonaVolcanoInfo {
                code: Some("SMR".to_owned()),
                name: Some("Semeru".to_owned()),
                latitude: Some(-8.108),
                longitude: Some(112.92),
                elevation: Some(3676.0),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn status_labels_and_fallback_radii_cover_all_levels() {
        assert_eq!(volcano_status_label(1), "Level I (Normal)");
        assert_eq!(volcano_status_label(2), "Level II (Waspada)");
        assert_eq!(volcano_status_label(3), "Level III (Siaga)");
        assert_eq!(volcano_status_label(4), "Level IV (Awas)");
        assert_eq!(volcano_status_label(0), "Unknown");
        assert_eq!(volcano_status_label(9), "Unknown");

        assert_eq!(fallback_radius_for_status(4), Some(5.0));
        assert_eq!(fallback_radius_for_status(3), Some(3.0));
        assert_eq!(fallback_radius_for_status(2), Some(1.5));
        assert_eq!(fallback_radius_for_status(1), None);
        assert_eq!(fallback_radius_for_status(0), None);
    }

    #[test]
    fn extracts_real_semeru_circular_radius_and_southeast_sector_17km() {
        let texts = vec![
            "1. Tidak melakukan aktivitas apapun di sektor tenggara di sepanjang Besuk Kobokan, sejauh 13 km dari puncak (pusat erupsi). Di luar jarak tersebut, masyarakat tidak melakukan aktivitas pada jarak 500 meter dari tepi sungai (sempadan sungai) di sepanjang Besuk Kobokan karena berpotensi terlanda perluasan awan panas hingga jarak 17 km dari puncak dan aliran lahar.".to_owned(),
            "2. Tidak beraktivitas dalam radius 5 Km dari kawah/puncak Gunung Api Semeru karena rawan terhadap bahaya lontaran batu (pijar).".to_owned(),
        ];

        let zones = extract_volcano_zones(&texts, 3);
        assert_eq!(zones.circular_radius_km, Some(5.0));
        assert_eq!(zones.sectors.len(), 1);
        assert_close(zones.sectors[0].bearing_deg, 135.0);
        assert_close(zones.sectors[0].radius_km, 17.0);
        assert_eq!(zones.sectors[0].label, "tenggara");

        let single_line = vec![
            "sektor tenggara di sepanjang Besuk Kobokan, sejauh 13 km ... hingga jarak 17 km ... radius 5 Km".to_owned(),
        ];
        let compact = extract_volcano_zones(&single_line, 3);
        assert_eq!(compact.circular_radius_km, Some(5.0));
        assert_eq!(compact.sectors.len(), 1);
        assert_close(compact.sectors[0].bearing_deg, 135.0);
        assert_close(compact.sectors[0].radius_km, 17.0);
    }

    #[test]
    fn extracts_real_merapi_compound_and_southeast_sectors() {
        let texts = vec![
            "1. Potensi bahaya saat ini berupa guguran lava dan awanpanas pada sektor selatan-barat daya meliputi Sungai Boyong sejauh maksimal 5 km, Sungai Bedog, Krasak, Bebeng sejauh maksimal 7 km. Pada sektor tenggara meliputi Sungai Woro sejauh maksimal 3 km dan Sungai Gendol 5 km. Sedangkan lontaran material vulkanik bila terjadi letusan eksplosif dapat menjangkau radius 3 km dari puncak.".to_owned(),
        ];

        let zones = extract_volcano_zones(&texts, 3);
        assert_eq!(zones.circular_radius_km, Some(3.0));
        assert_eq!(zones.sectors.len(), 2);

        let ssw = &zones.sectors[0];
        assert_close(ssw.bearing_deg, 202.5);
        assert_close(ssw.half_angle_deg, 35.0);
        assert_close(ssw.radius_km, 7.0);
        assert_eq!(ssw.label, "selatan-barat daya");

        let se = &zones.sectors[1];
        assert_close(se.bearing_deg, 135.0);
        assert_close(se.radius_km, 5.0);
        assert_eq!(se.label, "tenggara");
    }

    #[test]
    fn extracts_real_ibu_sectoral_extension_north() {
        let texts = vec![
            "1. Masyarakat di sekitar G. Ibu dan pengunjung/wisatawan agar tidak beraktivitas di dalam radius 2 km dan perluasan sektoral berjarak 3.5 km ke arah bukaan kawah di bagian utara dari kawah aktif G. Ibu.".to_owned(),
        ];

        let zones = extract_volcano_zones(&texts, 2);
        assert_eq!(zones.circular_radius_km, Some(2.0));
        assert_eq!(zones.sectors.len(), 1);
        assert_close(zones.sectors[0].bearing_deg, 0.0);
        assert_close(zones.sectors[0].radius_km, 3.5);
        assert_eq!(zones.sectors[0].label, "utara");
    }

    #[test]
    fn extracts_prefix_distance_wraparound_and_fallback_radii() {
        let lewotolok = vec![
            "1. Masyarakat agar tidak beraktivitas di dalam wilayah radius 2 km dan 3 km sektor selatan dan tenggara dari pusat aktivitas G. Ili Lewotolok.".to_owned(),
        ];
        let lew_zones = extract_volcano_zones(&lewotolok, 2);
        assert_eq!(lew_zones.circular_radius_km, Some(2.0));
        assert_eq!(lew_zones.sectors.len(), 1);
        assert_close(lew_zones.sectors[0].bearing_deg, 157.5);
        assert_close(lew_zones.sectors[0].radius_km, 3.0);

        let dempo = vec![
            "tidak mendekati kawah dalam radius 1 km, serta arah bukaan kawah sejauh 2.5 km ke sektor barat laut - utara".to_owned(),
        ];
        let dem_zones = extract_volcano_zones(&dempo, 2);
        assert_eq!(dem_zones.circular_radius_km, Some(1.0));
        assert_eq!(dem_zones.sectors.len(), 1);
        assert_close(dem_zones.sectors[0].bearing_deg, 337.5);
        assert_close(dem_zones.sectors[0].radius_km, 2.5);

        let fallback = extract_volcano_zones(&["Masyarakat harap tetap tenang.".to_owned()], 4);
        assert_eq!(fallback.circular_radius_km, Some(5.0));
        assert!(fallback.sectors.is_empty());
    }

    #[test]
    fn resolves_cf02_vona_ash_height_across_all_three_priorities() {
        let vona = semeru_vona_2026smr2280();

        let from_cap = resolve_vona_ash_height(&vona, Some(500.0)).expect("cap height");
        assert_close(from_cap.above_summit_m, 500.0);
        assert_close(from_cap.asl_m, 4176.0);
        assert_eq!(from_cap.source, "cap_ash_height_m");

        let from_desc = resolve_vona_ash_height(&vona, None).expect("description height");
        assert_close(from_desc.above_summit_m, 800.0);
        assert_close(from_desc.asl_m, 4476.0);
        assert_eq!(from_desc.source, "description_regex");

        let mut swapped_only = vona.clone();
        swapped_only.description = None;
        let from_fallback =
            resolve_vona_ash_height(&swapped_only, None).expect("CF-02 swapped fallback");
        assert_close(from_fallback.above_summit_m, 800.0);
        assert_close(from_fallback.asl_m, 4476.0);
        assert_eq!(from_fallback.source, "vona_swapped_fallback");

        let mut summit_only_desc = swapped_only.clone();
        summit_only_desc.description =
            Some("Ash cloud top observed (950 M) above summit.".to_owned());
        let from_single =
            resolve_vona_ash_height(&summit_only_desc, None).expect("summit-only regex");
        assert_close(from_single.above_summit_m, 950.0);
        assert_close(from_single.asl_m, 4626.0);
        assert_eq!(from_single.source, "description_regex");

        let unobserved = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(0.0),
            vch_asl: Some(0.0),
            description: Some("Eruption at 0539 UTC. Ash-cloud is not observed.".to_owned()),
            volcano_information: vona.volcano_information,
            ..Default::default()
        };
        assert_eq!(resolve_vona_ash_height(&unobserved, None), None);
    }

    #[test]
    fn parses_vona_ash_plume_reach_and_destination_direction() {
        let vona = semeru_vona_2026smr2280();
        let plume = parse_vona_ash_plume(&vona, None, None).expect("Semeru plume");
        assert_eq!(plume.direction_label, "south");
        assert_close(plume.bearing_deg, 180.0);
        assert_close(plume.half_angle_deg, 30.0);
        assert_close(plume.reach_km, 9.6);
        assert_close(plume.ash_height.expect("height").above_summit_m, 800.0);

        let mut from_ne_to_east = vona.clone();
        from_ne_to_east.vch_other = Some("Ash cloud moving from northeast to east.".to_owned());
        from_ne_to_east.description = Some(
            "Best estimate of ash-cloud top is around 15923 FT (4976 M) above sea level or 4160 FT (1300 M) above summit. Ash cloud moving from northeast to east.".to_owned(),
        );
        let east_plume =
            parse_vona_ash_plume(&from_ne_to_east, None, None).expect("eastward plume");
        assert_eq!(east_plume.direction_label, "east");
        assert_close(east_plume.bearing_deg, 90.0);
        assert_close(east_plume.reach_km, 15.6);

        let mut tall_plume_vona = vona.clone();
        tall_plume_vona.description = Some("Ash top (2000 M) above summit.".to_owned());
        let tall = parse_vona_ash_plume(&tall_plume_vona, None, None).expect("clamped plume");
        assert_close(tall.reach_km, 20.0);

        let unobserved_orange = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(0.0),
            vch_asl: Some(0.0),
            vch_other: Some(String::new()),
            description: Some("Ash-cloud is not observed.".to_owned()),
            volcano_information: vona.volcano_information.clone(),
            ..Default::default()
        };
        let fallback_wind = parse_vona_ash_plume(
            &unobserved_orange,
            None,
            Some("Cuaca cerah hingga berawan, angin lemah ke arah selatan dan barat daya."),
        )
        .expect("fallback wind plume");
        assert_close(fallback_wind.bearing_deg, 202.5);
        assert_close(fallback_wind.reach_km, 5.0);
        assert_eq!(fallback_wind.ash_height, None);

        let mut green_vona = vona.clone();
        green_vona.cu_code = "GREEN".to_owned();
        assert_eq!(parse_vona_ash_plume(&green_vona, None, None), None);

        let mut cap_red_vona = vona;
        cap_red_vona.cu_code = String::new();
        let cap_alert = CapAlertDetail {
            aviation_color_code: Some("RED".to_owned()),
            ash_height_m: Some(1500.0),
            ..Default::default()
        };
        let red_plume =
            parse_vona_ash_plume(&cap_red_vona, Some(&cap_alert), None).expect("CAP RED plume");
        assert_close(red_plume.reach_km, 18.0);
        assert_eq!(
            red_plume.ash_height.expect("CAP height").source,
            "cap_ash_height_m"
        );
    }

    #[test]
    fn classifies_batahan_relocation_survey_vs_active_landslide() {
        let batahan = GroundMovementItem {
            id: "65e862d6-9f63-4bca-9e76-f2088a01c3dc".to_owned(),
            judul: "Laporan Pemeriksaan Lahan Relokasi di Kecamatan Batahan, Kabupaten Mandailing Natal, Provinsi Sumatera Utara".to_owned(),
            deskripsi: Some(
                "<p class=\"MsoNormal\">Bersama ini kami sampaikan laporan hasil penyelidikan calon lahan relokasi/huntap di Kecamatan Batahan.</p>".to_owned(),
            ),
            ..Default::default()
        };
        assert_eq!(
            classify_ground_movement(&batahan),
            GroundMovementClass::RelocationSurvey
        );

        let talaga = GroundMovementItem {
            id: "fa0de4c1-f277-4a9f-9d0f-722688429466".to_owned(),
            judul: "Laporan Penyelidikan Gerakan Tanah di Kecamatan Talaga, Kabupaten Majalengka"
                .to_owned(),
            deskripsi: Some(
                "Telah terjadi bencana gerakan tanah tipe longsoran bahan rombakan yang menutup akses jalan antar desa.".to_owned(),
            ),
            ..Default::default()
        };
        assert_eq!(
            classify_ground_movement(&talaga),
            GroundMovementClass::ActiveLandslide
        );
    }

    #[test]
    fn resolves_cf02_swapped_vona_without_elevation_and_rejects_impossible_raw_fields() {
        let swapped_no_elev = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(2876.0),
            vch_asl: Some(800.0),
            volcano_information: None,
            ..Default::default()
        };
        let resolved =
            resolve_vona_ash_height(&swapped_no_elev, None).expect("swapped fallback without elev");
        assert_close(resolved.above_summit_m, 800.0);
        assert_close(resolved.asl_m, 4476.0);
        assert_eq!(resolved.source, "vona_swapped_fallback");

        let negative_summit_no_elev = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(-343.0),
            vch_asl: Some(500.0),
            volcano_information: None,
            ..Default::default()
        };
        let neg_resolved = resolve_vona_ash_height(&negative_summit_no_elev, None)
            .expect("negative summit fallback without elev");
        assert_close(neg_resolved.above_summit_m, 500.0);
        assert_close(neg_resolved.asl_m, 657.0);
        assert_eq!(neg_resolved.source, "vona_swapped_fallback");

        let valid_raw_no_elev = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(800.0),
            vch_asl: Some(4476.0),
            volcano_information: None,
            ..Default::default()
        };
        let raw_resolved =
            resolve_vona_ash_height(&valid_raw_no_elev, None).expect("consistent raw fields");
        assert_close(raw_resolved.above_summit_m, 800.0);
        assert_close(raw_resolved.asl_m, 4476.0);
        assert_eq!(raw_resolved.source, "vona_raw_fields");
    }

    #[test]
    fn active_landslide_mentioning_direlokasi_or_relocation_plan_stays_active_landslide() {
        let direlokasi = GroundMovementItem {
            judul: "Laporan Penyelidikan Gerakan Tanah di Kecamatan Talaga".to_owned(),
            deskripsi: Some(
                "Longsor memutus badan jalan kabupaten dan warga perlu segera direlokasi ke tempat aman.".to_owned(),
            ),
            ..Default::default()
        };
        assert_eq!(
            classify_ground_movement(&direlokasi),
            GroundMovementClass::ActiveLandslide
        );

        let active_title_with_huntap_desc = GroundMovementItem {
            judul: "Laporan Kejadian Gerakan Tanah dan Longsor di Desa Sumbermujur".to_owned(),
            deskripsi: Some(
                "BPBD sedang menyiapkan lokasi relokasi dan huntap bagi warga terdampak."
                    .to_owned(),
            ),
            ..Default::default()
        };
        assert_eq!(
            classify_ground_movement(&active_title_with_huntap_desc),
            GroundMovementClass::ActiveLandslide
        );

        let neutral_title_survey = GroundMovementItem {
            judul: "Laporan Penyelidikan Lapangan di Kecamatan Singajaya".to_owned(),
            deskripsi: Some(
                "Pemeriksaan kelayakan lahan dan calon lahan relokasi untuk warga.".to_owned(),
            ),
            ..Default::default()
        };
        assert_eq!(
            classify_ground_movement(&neutral_title_survey),
            GroundMovementClass::RelocationSurvey
        );
    }

    #[test]
    fn parses_indonesian_wind_destination_without_arah_keyword() {
        let vona = VonaItem {
            cu_code: "ORANGE".to_owned(),
            vch_summit: Some(0.0),
            vch_asl: Some(0.0),
            vch_other: Some(String::new()),
            description: Some("Ash-cloud is not observed.".to_owned()),
            ..Default::default()
        };

        let plume = parse_vona_ash_plume(
            &vona,
            None,
            Some("Angin bertiup lemah dari timur laut ke timur."),
        )
        .expect("destination east wind plume");
        assert_eq!(plume.direction_label, "timur");
        assert_close(plume.bearing_deg, 90.0);
        assert_close(plume.reach_km, 5.0);
    }

    #[test]
    fn sector_scoped_radius_does_not_leak_into_circular_radius() {
        let texts = vec![
            "Masyarakat agar tidak beraktivitas dalam radius 5 km pada sektor tenggara dari puncak.".to_owned(),
        ];
        let zones = extract_volcano_zones(&texts, 2);
        assert_eq!(zones.circular_radius_km, Some(1.5));
        assert_eq!(zones.sectors.len(), 1);
        assert_close(zones.sectors[0].bearing_deg, 135.0);
        assert_close(zones.sectors[0].radius_km, 5.0);
        assert_eq!(zones.sectors[0].label, "tenggara");

        let ibu = vec![
            "Masyarakat agar tidak beraktivitas di dalam radius 2 km dan perluasan sektoral berjarak 3.5 km ke arah bukaan kawah di bagian utara.".to_owned(),
        ];
        let ibu_zones = extract_volcano_zones(&ibu, 2);
        assert_eq!(ibu_zones.circular_radius_km, Some(2.0));
        assert_eq!(ibu_zones.sectors.len(), 1);
        assert_close(ibu_zones.sectors[0].bearing_deg, 0.0);
        assert_close(ibu_zones.sectors[0].radius_km, 3.5);
    }

    #[test]
    fn extracts_three_or_more_chained_compass_directions_covering_full_arc() {
        let texts = vec![
            "Masyarakat tidak beraktivitas pada sektor utara, timur laut, dan timur sejauh 4 km."
                .to_owned(),
        ];
        let zones = extract_volcano_zones(&texts, 2);
        assert_eq!(zones.sectors.len(), 1);
        assert_close(zones.sectors[0].bearing_deg, 45.0);
        assert_close(zones.sectors[0].half_angle_deg, 57.5);
        assert_close(zones.sectors[0].radius_km, 4.0);
        assert_eq!(zones.sectors[0].label, "utara-timur laut-timur");

        let wraparound = vec![
            "Potensi bahaya pada sektor barat laut, utara, dan timur laut sejauh 3 km.".to_owned(),
        ];
        let wrap_zones = extract_volcano_zones(&wraparound, 2);
        assert_eq!(wrap_zones.sectors.len(), 1);
        assert_close(wrap_zones.sectors[0].bearing_deg, 0.0);
        assert_close(wrap_zones.sectors[0].half_angle_deg, 57.5);
        assert_close(wrap_zones.sectors[0].radius_km, 3.0);
    }
}
