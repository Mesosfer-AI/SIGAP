use jiff::{SignedDuration as Duration, Timestamp};
use serde_json::{Value, json};

use crate::hazard::geometry::{point_buffer_polygon, polyline_intersects_polygon};
use crate::models::region::{BlockingHazard, EdgeBlock};
use crate::models::report::VolunteerReport;
use crate::models::snapshot::RoutingAction;

const DEFAULT_SOFT_PENALTY: f64 = 5.0;
const GRID_DIM: usize = 64;
pub const VERIFIED_REPORT_BUFFER_M: f64 = 100.0;
// A verified block stops blocking after this many days so a never-cleared report cannot
// pin a road shut forever; the report keeps status "verified", only its blocking effect expires.
pub const VOLUNTEER_BLOCK_MAX_AGE_DAYS: i64 = 7;

/// Classifies road graph edges against hazard polygon features (FR-03).
/// HARD_BLOCK wins over SOFT_PENALTY; INFO_ONLY hazards are ignored.
pub fn classify_edges(graph: &Value, hazard_polygons: &Value) -> Vec<EdgeBlock> {
    let hazards = active_hazards(hazard_polygons);
    let index = HazardSpatialIndex::build(&hazards);
    let Some(edges) = graph["edges"].as_array() else {
        return Vec::new();
    };

    edges
        .iter()
        .map(|edge| classify_edge(edge, &hazards, index.as_ref()))
        .collect()
}

/// Converts operator-verified volunteer reports into HARD_BLOCK hazard features (FR-03).
/// Unverified reports are ignored so they stay non-blocking, and verified reports older than
/// [`VOLUNTEER_BLOCK_MAX_AGE_DAYS`] stop contributing a blocking feature.
pub fn verified_report_features(reports: &[VolunteerReport]) -> Value {
    let blocking_since = Timestamp::now() - Duration::from_hours(24 * VOLUNTEER_BLOCK_MAX_AGE_DAYS);
    let features: Vec<Value> = reports
        .iter()
        .filter(|report| report.status == "verified" && report.reported_at >= blocking_since)
        .map(|report| {
            json!({
                "type": "Feature",
                "id": format!("vr-{}", report.report_id),
                "geometry": point_buffer_polygon(report.lat, report.lng, VERIFIED_REPORT_BUFFER_M, 24),
                "properties": {
                    "hazard_type": "VOLUNTEER_VERIFIED_BLOCK",
                    "routing_action": "HARD_BLOCK",
                    "penalty_multiplier": null,
                    "title": report.category.as_str(),
                    "source_endpoint": "volunteer_reports",
                    "is_simulated": false
                }
            })
        })
        .collect();

    json!({ "type": "FeatureCollection", "features": features })
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Aabb {
    min_lng: f64,
    min_lat: f64,
    max_lng: f64,
    max_lat: f64,
}

impl Aabb {
    fn from_ring(ring: &[[f64; 2]]) -> Option<Self> {
        let mut iter = ring.iter();
        let &[first_lng, first_lat] = iter.next()?;
        if !first_lng.is_finite() || !first_lat.is_finite() {
            return None;
        }
        let mut aabb = Self {
            min_lng: first_lng,
            min_lat: first_lat,
            max_lng: first_lng,
            max_lat: first_lat,
        };
        for &[lng, lat] in iter {
            if !lng.is_finite() || !lat.is_finite() {
                return None;
            }
            aabb.min_lng = aabb.min_lng.min(lng);
            aabb.min_lat = aabb.min_lat.min(lat);
            aabb.max_lng = aabb.max_lng.max(lng);
            aabb.max_lat = aabb.max_lat.max(lat);
        }
        Some(aabb)
    }

    fn from_points(points: &[(f64, f64)]) -> Option<Self> {
        let mut iter = points.iter();
        let &(first_lat, first_lng) = iter.next()?;
        if !first_lat.is_finite() || !first_lng.is_finite() {
            return None;
        }
        let mut aabb = Self {
            min_lng: first_lng,
            min_lat: first_lat,
            max_lng: first_lng,
            max_lat: first_lat,
        };
        for &(lat, lng) in iter {
            if !lat.is_finite() || !lng.is_finite() {
                return None;
            }
            aabb.min_lng = aabb.min_lng.min(lng);
            aabb.min_lat = aabb.min_lat.min(lat);
            aabb.max_lng = aabb.max_lng.max(lng);
            aabb.max_lat = aabb.max_lat.max(lat);
        }
        Some(aabb)
    }

    fn union(self, other: Self) -> Self {
        Self {
            min_lng: self.min_lng.min(other.min_lng),
            min_lat: self.min_lat.min(other.min_lat),
            max_lng: self.max_lng.max(other.max_lng),
            max_lat: self.max_lat.max(other.max_lat),
        }
    }

    fn intersects(&self, other: &Self) -> bool {
        self.min_lng <= other.max_lng
            && self.max_lng >= other.min_lng
            && self.min_lat <= other.max_lat
            && self.max_lat >= other.min_lat
    }
}

struct ActiveHazard {
    id: String,
    hazard_type: String,
    action: RoutingAction,
    penalty_multiplier: Option<f64>,
    envelope: Aabb,
    // One entry per polygon: its bounding box and rings (outer + holes).
    polygons: Vec<(Aabb, Vec<Vec<[f64; 2]>>)>,
}

struct HazardSpatialIndex {
    bounds: Aabb,
    cells: Vec<Vec<usize>>,
}

impl HazardSpatialIndex {
    fn build(hazards: &[ActiveHazard]) -> Option<Self> {
        let mut iter = hazards.iter();
        let first = iter.next()?;
        let bounds = iter.fold(first.envelope, |acc, hazard| acc.union(hazard.envelope));
        let mut cells = vec![Vec::new(); GRID_DIM * GRID_DIM];

        for (hazard_idx, hazard) in hazards.iter().enumerate() {
            for (poly_aabb, _) in &hazard.polygons {
                let (x0, x1, y0, y1) = Self::cell_range_for(bounds, poly_aabb);
                for cy in y0..=y1 {
                    let row = cy * GRID_DIM;
                    for cx in x0..=x1 {
                        let cell = &mut cells[row + cx];
                        if cell.last() != Some(&hazard_idx) {
                            cell.push(hazard_idx);
                        }
                    }
                }
            }
        }

        Some(Self { bounds, cells })
    }

    fn cell_range(&self, aabb: &Aabb) -> (usize, usize, usize, usize) {
        Self::cell_range_for(self.bounds, aabb)
    }

    fn cell_range_for(bounds: Aabb, aabb: &Aabb) -> (usize, usize, usize, usize) {
        let span_lng = bounds.max_lng - bounds.min_lng;
        let span_lat = bounds.max_lat - bounds.min_lat;
        let x0 = cell_coord(aabb.min_lng, bounds.min_lng, span_lng);
        let x1 = cell_coord(aabb.max_lng, bounds.min_lng, span_lng);
        let y0 = cell_coord(aabb.min_lat, bounds.min_lat, span_lat);
        let y1 = cell_coord(aabb.max_lat, bounds.min_lat, span_lat);
        (x0, x1, y0, y1)
    }
}

fn cell_coord(value: f64, min: f64, span: f64) -> usize {
    if span <= 0.0 || !span.is_finite() {
        return 0;
    }
    let scaled = ((value - min) / span) * (GRID_DIM as f64);
    if !scaled.is_finite() || scaled <= 0.0 {
        0
    } else {
        (scaled.floor() as usize).min(GRID_DIM - 1)
    }
}

fn polygon_aabb(rings: &[Vec<[f64; 2]>]) -> Option<Aabb> {
    let mut bounds: Option<Aabb> = None;
    for ring in rings {
        if ring.is_empty() {
            continue;
        }
        let ring_aabb = Aabb::from_ring(ring)?;
        bounds = Some(match bounds {
            Some(existing) => existing.union(ring_aabb),
            None => ring_aabb,
        });
    }
    bounds
}

fn active_hazards(hazard_polygons: &Value) -> Vec<ActiveHazard> {
    let mut hazards = Vec::new();
    let Some(features) = hazard_polygons["features"].as_array() else {
        return hazards;
    };

    for feature in features {
        let props = &feature["properties"];
        let hazard_id = feature["id"].as_str().unwrap_or_default();
        let action = match props["routing_action"].as_str() {
            Some("HARD_BLOCK") => RoutingAction::HardBlock,
            Some("SOFT_PENALTY") => RoutingAction::SoftPenalty,
            // INFO_ONLY hazards legitimately never affect routing.
            Some("INFO_ONLY") => continue,
            other => {
                tracing::warn!(
                    hazard_id,
                    routing_action = other.unwrap_or("<missing>"),
                    "skipping hazard with unknown routing_action"
                );
                continue;
            }
        };
        let Some(raw_polygons) = geometry_polygons(&feature["geometry"]) else {
            // Fail-open is unsafe for blocking hazards: surface the data defect instead of hiding it.
            tracing::warn!(
                hazard_id,
                "skipping hazard with unparseable polygon geometry"
            );
            continue;
        };
        let polygons: Vec<(Aabb, Vec<Vec<[f64; 2]>>)> = raw_polygons
            .into_iter()
            .filter_map(|rings| Some((polygon_aabb(&rings)?, rings)))
            .collect();
        let Some(envelope) = polygons.iter().map(|(aabb, _)| *aabb).reduce(Aabb::union) else {
            tracing::warn!(
                hazard_id,
                "skipping hazard with non-finite polygon coordinates"
            );
            continue;
        };
        hazards.push(ActiveHazard {
            id: feature["id"].as_str().unwrap_or_default().to_owned(),
            hazard_type: props["hazard_type"].as_str().unwrap_or_default().to_owned(),
            action,
            penalty_multiplier: props["penalty_multiplier"].as_f64(),
            envelope,
            polygons,
        });
    }
    hazards
}

// Expands Polygon and MultiPolygon geometries into per-polygon `[lng, lat]` ring lists.
fn geometry_polygons(geometry: &Value) -> Option<Vec<Vec<Vec<[f64; 2]>>>> {
    fn parse_rings(coords: &Value) -> Option<Vec<Vec<[f64; 2]>>> {
        coords
            .as_array()?
            .iter()
            .map(|ring| {
                ring.as_array()?
                    .iter()
                    .map(|p| {
                        let pair = p.as_array()?;
                        Some([pair.first()?.as_f64()?, pair.get(1)?.as_f64()?])
                    })
                    .collect::<Option<Vec<[f64; 2]>>>()
            })
            .collect()
    }

    // A polygon whose outer ring has fewer than 3 points can never match; treat it as
    // unparseable so the caller warns instead of silently never blocking.
    fn usable(rings: Vec<Vec<[f64; 2]>>) -> Option<Vec<Vec<[f64; 2]>>> {
        match rings.first() {
            Some(outer) if outer.len() >= 3 => Some(rings),
            _ => None,
        }
    }

    match geometry["type"].as_str()? {
        "Polygon" => Some(vec![usable(parse_rings(&geometry["coordinates"])?)?]),
        "MultiPolygon" => {
            // Drop only the degenerate sub-polygons; their valid siblings must keep blocking.
            let polygons: Vec<Vec<Vec<[f64; 2]>>> = geometry["coordinates"]
                .as_array()?
                .iter()
                .filter_map(|polygon| {
                    let usable_polygon = parse_rings(polygon).and_then(usable);
                    if usable_polygon.is_none() {
                        tracing::warn!("dropping degenerate sub-polygon from MultiPolygon hazard");
                    }
                    usable_polygon
                })
                .collect();
            (!polygons.is_empty()).then_some(polygons)
        }
        _ => None,
    }
}

fn classify_edge(
    edge: &Value,
    hazards: &[ActiveHazard],
    index: Option<&HazardSpatialIndex>,
) -> EdgeBlock {
    let edge_id = edge["id"].as_str().unwrap_or_default();
    let coords = edge["coordinates"].as_array();
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(coords.map_or(0, Vec::len));
    if let Some(coords) = coords {
        for p in coords {
            if let Some(pair) = p.as_array()
                && let (Some(lng), Some(lat)) = (
                    pair.first().and_then(Value::as_f64),
                    pair.get(1).and_then(Value::as_f64),
                )
            {
                points.push((lat, lng));
            }
        }
    }
    // A dropped or missing coordinate could hide a real crossing, so surface the data defect.
    if coords.is_none_or(|coords| coords.len() != points.len()) {
        tracing::warn!(
            edge_id,
            "edge has missing/unparseable coordinates; classification may under-report"
        );
    }

    let edge_aabb = Aabb::from_points(&points);

    let mut blocking: Vec<BlockingHazard> = Vec::new();
    let mut action = RoutingAction::InfoOnly;
    let mut multiplier: Option<f64> = None;

    if let (Some(index), Some(edge_aabb)) = (index, edge_aabb)
        && !hazards.is_empty()
        && edge_aabb.intersects(&index.bounds)
    {
        let mut apply_candidate = |hazard_idx: usize| {
            let hazard = &hazards[hazard_idx];
            if !edge_aabb.intersects(&hazard.envelope) {
                return;
            }
            let hit = hazard.polygons.iter().any(|(poly_aabb, polygon)| {
                edge_aabb.intersects(poly_aabb) && polyline_intersects_polygon(&points, polygon)
            });
            if !hit {
                return;
            }

            blocking.push(BlockingHazard {
                hazard_id: hazard.id.clone(),
                hazard_type: hazard.hazard_type.clone(),
                routing_action: hazard.action,
            });

            match hazard.action {
                RoutingAction::HardBlock => {
                    action = RoutingAction::HardBlock;
                    multiplier = None;
                }
                RoutingAction::SoftPenalty => {
                    if action != RoutingAction::HardBlock {
                        action = RoutingAction::SoftPenalty;
                        let value = hazard
                            .penalty_multiplier
                            .filter(|m| m.is_finite() && *m > 0.0)
                            .unwrap_or(DEFAULT_SOFT_PENALTY);
                        multiplier = Some(multiplier.map_or(value, |current| current.max(value)));
                    }
                }
                RoutingAction::InfoOnly => {}
            }
        };

        let (x0, x1, y0, y1) = index.cell_range(&edge_aabb);
        if x0 == x1 && y0 == y1 {
            for &hazard_idx in &index.cells[y0 * GRID_DIM + x0] {
                apply_candidate(hazard_idx);
            }
        } else if hazards.len() <= u64::BITS as usize {
            let mut mask = 0u64;
            for cy in y0..=y1 {
                let row = cy * GRID_DIM;
                for cx in x0..=x1 {
                    for &hazard_idx in &index.cells[row + cx] {
                        mask |= 1u64 << hazard_idx;
                    }
                }
            }
            while mask != 0 {
                let hazard_idx = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                apply_candidate(hazard_idx);
            }
        } else {
            let mut seen = vec![false; hazards.len()];
            let mut candidates = Vec::new();
            for cy in y0..=y1 {
                let row = cy * GRID_DIM;
                for cx in x0..=x1 {
                    for &hazard_idx in &index.cells[row + cx] {
                        if !seen[hazard_idx] {
                            seen[hazard_idx] = true;
                            candidates.push(hazard_idx);
                        }
                    }
                }
            }
            candidates.sort_unstable();
            for hazard_idx in candidates {
                apply_candidate(hazard_idx);
            }
        }
    }

    let is_clear = blocking.is_empty();
    EdgeBlock {
        edge_id: edge["id"].as_str().unwrap_or_default().to_owned(),
        from: edge["from"].as_u64().unwrap_or_default(),
        to: edge["to"].as_u64().unwrap_or_default(),
        name: edge["name"].as_str().unwrap_or_default().to_owned(),
        highway_type: edge["highway_type"].as_str().unwrap_or_default().to_owned(),
        length_m: edge["length_m"].as_f64().unwrap_or_default(),
        speed_mps: edge["speed_mps"].as_f64().unwrap_or_default(),
        routing_action: if is_clear {
            RoutingAction::InfoOnly
        } else {
            action
        },
        penalty_multiplier: if is_clear { None } else { multiplier },
        blocking_hazards: blocking,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // Square polygon around (lng 0..1, lat 0..1).
    fn square_hazard(id: &str, action: &str, penalty: Option<f64>) -> Value {
        json!({
            "type": "Feature",
            "id": id,
            "properties": {
                "hazard_type": "TEST",
                "routing_action": action,
                "penalty_multiplier": penalty,
            },
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]
                ]]
            }
        })
    }

    fn graph(edges: &[(&str, u64, u64, f64, f64, f64, f64)]) -> Value {
        json!({
            "edges": edges.iter().map(|(id, from, to, lat1, lng1, lat2, lng2)| json!({
                "id": id, "from": from, "to": to, "name": id, "highway_type": "primary",
                "length_m": 100.0, "speed_mps": 13.9,
                "coordinates": [[lng1, lat1], [lng2, lat2]]
            })).collect::<Vec<_>>()
        })
    }

    fn features(list: Vec<Value>) -> Value {
        json!({ "type": "FeatureCollection", "features": list })
    }

    #[test]
    fn hard_block_soft_penalty_and_clear_edges() {
        let g = graph(&[
            ("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8), // inside square -> blocked
            ("e-outside", 3, 4, 2.0, 2.0, 2.0, 2.5), // outside -> clear
        ]);
        let h = features(vec![square_hazard("hz-hard", "HARD_BLOCK", None)]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified.len(), 2);

        let cross = &classified[0];
        assert_eq!(cross.edge_id, "e-cross");
        assert_eq!(cross.routing_action, RoutingAction::HardBlock);
        assert_eq!(cross.penalty_multiplier, None);
        assert_eq!(cross.blocking_hazards.len(), 1);
        assert_eq!(cross.blocking_hazards[0].hazard_id, "hz-hard");

        let outside = &classified[1];
        assert_eq!(outside.edge_id, "e-outside");
        assert!(outside.blocking_hazards.is_empty());
    }

    #[test]
    fn soft_penalty_uses_feature_multiplier_or_default() {
        let g = graph(&[("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8)]);

        let with_multiplier = features(vec![square_hazard("hz-soft", "SOFT_PENALTY", Some(7.5))]);
        let classified = classify_edges(&g, &with_multiplier);
        assert_eq!(classified[0].routing_action, RoutingAction::SoftPenalty);
        assert_eq!(classified[0].penalty_multiplier, Some(7.5));

        let without_multiplier = features(vec![square_hazard("hz-soft", "SOFT_PENALTY", None)]);
        let classified = classify_edges(&g, &without_multiplier);
        assert_eq!(classified[0].penalty_multiplier, Some(5.0));
    }

    #[test]
    fn overlapping_soft_penalties_use_worst_multiplier() {
        let g = graph(&[("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8)]);
        let h = features(vec![
            square_hazard("hz-a", "SOFT_PENALTY", Some(8.0)),
            square_hazard("hz-b", "SOFT_PENALTY", Some(3.0)),
        ]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].penalty_multiplier, Some(8.0));
    }

    #[test]
    fn unknown_routing_action_and_degenerate_edge_are_treated_as_clear() {
        let h = features(vec![square_hazard("hz-maybe", "MAYBE", None)]);
        let g = graph(&[
            ("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8),
            ("e-point", 3, 4, 0.5, 0.5, 0.5, 0.5),
        ]);

        let classified = classify_edges(&g, &h);
        assert!(classified[0].blocking_hazards.is_empty());
        assert!(classified[1].blocking_hazards.is_empty());
    }

    #[test]
    fn hard_block_wins_over_soft_penalty_and_info_only_skipped() {
        let g = graph(&[("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8)]);
        let h = features(vec![
            square_hazard("hz-soft", "SOFT_PENALTY", Some(3.0)),
            square_hazard("hz-hard", "HARD_BLOCK", None),
            square_hazard("hz-info", "INFO_ONLY", None),
        ]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
        assert_eq!(classified[0].penalty_multiplier, None);
        // INFO_ONLY never enters blocking hazards.
        assert_eq!(classified[0].blocking_hazards.len(), 2);
    }

    #[test]
    fn soft_penalty_after_hard_block_keeps_hard_outcome() {
        let g = graph(&[("e-cross", 1, 2, 0.2, 0.2, 0.2, 0.8)]);
        let h = features(vec![
            square_hazard("hz-hard", "HARD_BLOCK", None),
            square_hazard("hz-soft", "SOFT_PENALTY", Some(6.0)),
        ]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
        assert_eq!(classified[0].penalty_multiplier, None);
    }

    #[test]
    fn degenerate_sub_polygon_does_not_discard_valid_sibling() {
        let h = features(vec![json!({
            "type": "Feature",
            "id": "hz-mixed",
            "properties": { "hazard_type": "TEST", "routing_action": "HARD_BLOCK" },
            "geometry": {
                "type": "MultiPolygon",
                "coordinates": [
                    [[[0.0, 0.0], [1.0, 0.0]]],
                    [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]]
                ]
            }
        })]);
        let g = graph(&[("e-valid", 1, 2, 0.2, 0.2, 0.2, 0.8)]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
    }

    #[test]
    fn degenerate_polygon_geometry_is_reported_as_unusable() {
        let empty = json!({ "type": "MultiPolygon", "coordinates": [] });
        assert!(geometry_polygons(&empty).is_none());

        let short_ring = json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [1.0, 1.0]]]
        });
        assert!(geometry_polygons(&short_ring).is_none());
    }

    #[test]
    fn multipolygon_second_polygon_is_not_treated_as_hole() {
        // Two disjoint squares; edge sits in the second one only.
        let h = features(vec![json!({
            "type": "Feature",
            "id": "hz-multi",
            "properties": { "hazard_type": "TEST", "routing_action": "HARD_BLOCK" },
            "geometry": {
                "type": "MultiPolygon",
                "coordinates": [
                    [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]]],
                    [[[5.0, 5.0], [6.0, 5.0], [6.0, 6.0], [5.0, 6.0], [5.0, 5.0]]]
                ]
            }
        })]);
        let g = graph(&[("e-second", 1, 2, 5.2, 5.2, 5.2, 5.8)]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
    }

    #[test]
    fn hole_in_polygon_does_not_block_edge_inside_it() {
        let h = features(vec![json!({
            "type": "Feature",
            "id": "hz-hole",
            "properties": { "hazard_type": "TEST", "routing_action": "HARD_BLOCK" },
            "geometry": {
                "type": "Polygon",
                "coordinates": [
                    [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0], [0.0, 0.0]],
                    [[1.0, 1.0], [3.0, 1.0], [3.0, 3.0], [1.0, 3.0], [1.0, 1.0]]
                ]
            }
        })]);
        let g = graph(&[
            ("e-in-hole", 1, 2, 2.0, 2.0, 2.0, 2.5),
            ("e-in-ring", 3, 4, 0.5, 0.5, 0.5, 0.9),
        ]);

        let classified = classify_edges(&g, &h);
        assert!(classified[0].blocking_hazards.is_empty());
        assert_eq!(classified[1].routing_action, RoutingAction::HardBlock);
    }

    #[test]
    fn verified_report_features_emit_hard_block_buffer_polygon() {
        let report = report_at("11111111-1111-4111-8111-111111111111", 0.5, 0.5, "verified");
        let unverified = report_at(
            "22222222-2222-4222-8222-222222222222",
            0.5,
            0.5,
            "unverified_volunteer",
        );

        let collection = verified_report_features(&[report, unverified]);
        let features = collection["features"].as_array().expect("features array");

        // Unverified reports must stay non-blocking.
        assert_eq!(features.len(), 1);
        let feature = &features[0];
        assert_eq!(feature["id"], "vr-11111111-1111-4111-8111-111111111111");
        assert_eq!(
            feature["properties"]["hazard_type"],
            "VOLUNTEER_VERIFIED_BLOCK"
        );
        assert_eq!(feature["properties"]["routing_action"], "HARD_BLOCK");
        assert!(feature["properties"]["penalty_multiplier"].is_null());
        assert_eq!(
            feature["properties"]["source_endpoint"],
            "volunteer_reports"
        );
        assert_eq!(feature["properties"]["is_simulated"], false);
        assert_eq!(feature["geometry"]["type"], "Polygon");

        // The buffer polygon must sit on the report coordinate with a closed ring.
        let ring = feature["geometry"]["coordinates"][0]
            .as_array()
            .expect("exterior ring");
        assert_eq!(ring.first(), ring.last());
        assert!(ring.len() >= 4);
        let (lng, lat) = (ring[0][0].as_f64().unwrap(), ring[0][1].as_f64().unwrap());
        let dist_m = crate::hazard::geometry::haversine_distance_km(0.5, 0.5, lat, lng) * 1000.0;
        assert!(
            (dist_m - VERIFIED_REPORT_BUFFER_M).abs() < 5.0,
            "buffer radius {dist_m} m"
        );
    }

    #[test]
    fn classify_edges_blocks_edge_crossing_verified_report() {
        let report = report_at("33333333-3333-4333-8333-333333333333", 0.5, 0.5, "verified");
        let h = verified_report_features(&[report]);
        let g = graph(&[
            ("e-cross", 1, 2, 0.5, 0.4, 0.5, 0.6),
            ("e-far", 3, 4, 2.0, 2.0, 2.0, 2.5),
        ]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
        assert_eq!(
            classified[0].blocking_hazards[0].hazard_id,
            "vr-33333333-3333-4333-8333-333333333333"
        );
        assert!(classified[1].blocking_hazards.is_empty());
    }

    fn report_at(report_id: &str, lat: f64, lng: f64, status: &str) -> VolunteerReport {
        report_aged(report_id, lat, lng, status, 0)
    }

    // Fresh by default so the tests never age out of VOLUNTEER_BLOCK_MAX_AGE_DAYS.
    fn report_aged(
        report_id: &str,
        lat: f64,
        lng: f64,
        status: &str,
        age_days: i64,
    ) -> VolunteerReport {
        VolunteerReport {
            report_id: report_id.parse().expect("uuid"),
            local_id: format!("local-{report_id}"),
            region_id: "merapi".to_owned(),
            lat,
            lng,
            category: crate::models::report::ReportCategory::Longsor,
            note: String::new(),
            status: status.to_owned(),
            source_badge: String::new(),
            reported_at: Timestamp::now() - Duration::from_hours(24 * age_days),
        }
    }

    #[test]
    fn aged_out_verified_report_stops_blocking() {
        let fresh = report_aged(
            "44444444-4444-4444-8444-444444444444",
            0.5,
            0.5,
            "verified",
            0,
        );
        let stale = report_aged(
            "55555555-5555-4555-8555-555555555555",
            0.5,
            0.5,
            "verified",
            10,
        );

        let fresh_and_stale = verified_report_features(&[fresh.clone(), stale.clone()]);
        let features = fresh_and_stale["features"]
            .as_array()
            .expect("features array");
        assert_eq!(
            features.len(),
            1,
            "only the fresh verified report may block"
        );
        assert_eq!(features[0]["id"], format!("vr-{}", fresh.report_id));

        // Status stays "verified"; only the blocking effect expires.
        assert_eq!(stale.status, "verified");
        assert!(
            verified_report_features(&[stale])["features"]
                .as_array()
                .is_some_and(Vec::is_empty)
        );
    }

    #[test]
    fn crossing_without_inside_point_is_detected() {
        // Polyline passes through the square without any vertex inside.
        let g = graph(&[("e-through", 1, 2, 0.5, -1.0, 0.5, 2.0)]);
        let h = features(vec![square_hazard("hz-hard", "HARD_BLOCK", None)]);

        let classified = classify_edges(&g, &h);
        assert_eq!(classified[0].routing_action, RoutingAction::HardBlock);
    }

    fn brute_force_classify_edges(graph: &Value, hazard_polygons: &Value) -> Vec<EdgeBlock> {
        let hazards = active_hazards(hazard_polygons);
        let Some(edges) = graph["edges"].as_array() else {
            return Vec::new();
        };

        edges
            .iter()
            .map(|edge| {
                let points: Vec<(f64, f64)> = edge["coordinates"]
                    .as_array()
                    .map(|coords| {
                        coords
                            .iter()
                            .filter_map(|p| {
                                let pair = p.as_array()?;
                                Some((pair.get(1)?.as_f64()?, pair.first()?.as_f64()?))
                            })
                            .collect()
                    })
                    .unwrap_or_default();

                let mut blocking = Vec::new();
                let mut action = RoutingAction::InfoOnly;
                let mut multiplier: Option<f64> = None;

                for hazard in &hazards {
                    let hit = hazard
                        .polygons
                        .iter()
                        .any(|(_, polygon)| polyline_intersects_polygon(&points, polygon));
                    if !hit {
                        continue;
                    }
                    blocking.push(BlockingHazard {
                        hazard_id: hazard.id.clone(),
                        hazard_type: hazard.hazard_type.clone(),
                        routing_action: hazard.action,
                    });
                    match hazard.action {
                        RoutingAction::HardBlock => {
                            action = RoutingAction::HardBlock;
                            multiplier = None;
                        }
                        RoutingAction::SoftPenalty => {
                            if action != RoutingAction::HardBlock {
                                action = RoutingAction::SoftPenalty;
                                let value = hazard
                                    .penalty_multiplier
                                    .filter(|m| m.is_finite() && *m > 0.0)
                                    .unwrap_or(DEFAULT_SOFT_PENALTY);
                                multiplier =
                                    Some(multiplier.map_or(value, |current| current.max(value)));
                            }
                        }
                        RoutingAction::InfoOnly => {}
                    }
                }

                let is_clear = blocking.is_empty();
                EdgeBlock {
                    edge_id: edge["id"].as_str().unwrap_or_default().to_owned(),
                    from: edge["from"].as_u64().unwrap_or_default(),
                    to: edge["to"].as_u64().unwrap_or_default(),
                    name: edge["name"].as_str().unwrap_or_default().to_owned(),
                    highway_type: edge["highway_type"].as_str().unwrap_or_default().to_owned(),
                    length_m: edge["length_m"].as_f64().unwrap_or_default(),
                    speed_mps: edge["speed_mps"].as_f64().unwrap_or_default(),
                    routing_action: if is_clear {
                        RoutingAction::InfoOnly
                    } else {
                        action
                    },
                    penalty_multiplier: if is_clear { None } else { multiplier },
                    blocking_hazards: blocking,
                }
            })
            .collect()
    }

    fn box_feature(
        id: &str,
        action: &str,
        penalty: Option<f64>,
        min_lng: f64,
        min_lat: f64,
        max_lng: f64,
        max_lat: f64,
    ) -> Value {
        json!({
            "type": "Feature",
            "id": id,
            "properties": {
                "hazard_type": "TEST",
                "routing_action": action,
                "penalty_multiplier": penalty,
            },
            "geometry": {
                "type": "Polygon",
                "coordinates": [[
                    [min_lng, min_lat],
                    [max_lng, min_lat],
                    [max_lng, max_lat],
                    [min_lng, max_lat],
                    [min_lng, min_lat]
                ]]
            }
        })
    }

    #[test]
    fn spatial_index_matches_brute_force_across_complex_geometries_and_over_64_hazards() {
        let mut hazard_list = vec![
            box_feature(
                "hz-poly-hard",
                "HARD_BLOCK",
                None,
                110.20,
                -7.70,
                110.30,
                -7.60,
            ),
            box_feature(
                "hz-poly-soft",
                "SOFT_PENALTY",
                Some(4.5),
                110.25,
                -7.68,
                110.38,
                -7.58,
            ),
            json!({
                "type": "Feature",
                "id": "hz-multipoly",
                "properties": {
                    "hazard_type": "SECTOR",
                    "routing_action": "SOFT_PENALTY",
                    "penalty_multiplier": 6.5,
                },
                "geometry": {
                    "type": "MultiPolygon",
                    "coordinates": [
                        [[[110.12, -7.82], [110.18, -7.82], [110.18, -7.76], [110.12, -7.76], [110.12, -7.82]]],
                        [[[110.60, -7.40], [110.68, -7.40], [110.68, -7.32], [110.60, -7.32], [110.60, -7.40]]]
                    ]
                }
            }),
            json!({
                "type": "Feature",
                "id": "hz-donut",
                "properties": {
                    "hazard_type": "DONUT",
                    "routing_action": "HARD_BLOCK",
                    "penalty_multiplier": null,
                },
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [
                        [[110.40, -7.60], [110.56, -7.60], [110.56, -7.44], [110.40, -7.44], [110.40, -7.60]],
                        [[110.44, -7.56], [110.52, -7.56], [110.52, -7.48], [110.44, -7.48], [110.44, -7.56]]
                    ]
                }
            }),
        ];

        // Add 66 small hazards to exceed the 64-hazard bitmask threshold and test Vec<bool> dedupe.
        for i in 0..66 {
            let lng = 110.15 + (i % 11) as f64 * 0.05;
            let lat = -7.80 + (i / 11) as f64 * 0.08;
            let action = if i % 2 == 0 {
                "SOFT_PENALTY"
            } else {
                "HARD_BLOCK"
            };
            let penalty = (action == "SOFT_PENALTY").then_some(2.0 + (i % 5) as f64);
            hazard_list.push(box_feature(
                &format!("hz-grid-{i:02}"),
                action,
                penalty,
                lng,
                lat,
                lng + 0.025,
                lat + 0.025,
            ));
        }

        let g = graph(&[
            ("e-inside-hard", 1, 2, -7.65, 110.22, -7.64, 110.24),
            ("e-overlap-both", 3, 4, -7.64, 110.26, -7.62, 110.29),
            ("e-vertex-free-cross", 5, 6, -7.65, 110.10, -7.65, 110.45),
            ("e-multi-first", 7, 8, -7.79, 110.13, -7.79, 110.17),
            ("e-multi-second", 9, 10, -7.36, 110.61, -7.36, 110.67),
            ("e-multi-gap", 11, 12, -7.72, 110.35, -7.72, 110.38),
            ("e-in-donut-hole", 13, 14, -7.52, 110.46, -7.52, 110.50),
            ("e-in-donut-ring", 15, 16, -7.58, 110.42, -7.58, 110.54),
            ("e-cross-donut-hole", 17, 18, -7.52, 110.35, -7.52, 110.60),
            ("e-outside-west", 19, 20, -7.50, 109.90, -7.50, 110.00),
            ("e-outside-north", 21, 22, -7.10, 110.30, -7.05, 110.40),
            ("e-long-diagonal", 23, 24, -7.84, 110.11, -7.28, 110.70),
        ]);

        // Test both <= 64 (bitmask) and > 64 (Vec<bool>) paths against brute force.
        for subset_len in [4usize, hazard_list.len()] {
            let h = features(hazard_list[..subset_len].to_vec());
            let indexed = classify_edges(&g, &h);
            let brute = brute_force_classify_edges(&g, &h);

            assert_eq!(indexed.len(), brute.len());
            for (got, expected) in indexed.iter().zip(brute.iter()) {
                assert_eq!(got.edge_id, expected.edge_id);
                assert_eq!(
                    got.routing_action, expected.routing_action,
                    "action mismatch on {} (hazards={subset_len})",
                    got.edge_id
                );
                assert_eq!(
                    got.penalty_multiplier, expected.penalty_multiplier,
                    "penalty mismatch on {} (hazards={subset_len})",
                    got.edge_id
                );
                let got_ids: Vec<&str> = got
                    .blocking_hazards
                    .iter()
                    .map(|b| b.hazard_id.as_str())
                    .collect();
                let exp_ids: Vec<&str> = expected
                    .blocking_hazards
                    .iter()
                    .map(|b| b.hazard_id.as_str())
                    .collect();
                assert_eq!(
                    got_ids, exp_ids,
                    "blocking hazard order/set mismatch on {} (hazards={subset_len})",
                    got.edge_id
                );
            }
        }
    }

    #[test]
    fn spatial_index_classifies_20000_edges_against_15_hazards_under_500ms() {
        // Construct 15 non-overlapping square hazards across the Merapi bbox:
        // 5 HARD_BLOCK, 5 SOFT_PENALTY, 5 extra HARD_BLOCK.
        let mut hazard_features = Vec::with_capacity(15);
        for i in 0..15 {
            let col = (i % 5) as f64;
            let row = (i / 5) as f64;
            let min_lng = 110.12 + col * 0.12;
            let min_lat = -7.82 + row * 0.18;
            let (action, penalty) = if row as usize == 1 {
                ("SOFT_PENALTY", Some(5.0))
            } else {
                ("HARD_BLOCK", None)
            };
            hazard_features.push(box_feature(
                &format!("perf-hz-{i:02}"),
                action,
                penalty,
                min_lng,
                min_lat,
                min_lng + 0.04,
                min_lat + 0.04,
            ));
        }
        let h = features(hazard_features);

        // 20,000 deterministic edges:
        // - 2,000 strictly inside the 10 HARD_BLOCK squares
        // - 1,000 strictly inside the 5 SOFT_PENALTY squares
        // - 17,000 strictly outside all squares
        let mut edge_values = Vec::with_capacity(20_000);
        for i in 0..20_000usize {
            let (lat1, lng1, lat2, lng2) = if i < 2_000 {
                let hz = if i < 1_000 { i % 5 } else { 10 + (i % 5) };
                let col = (hz % 5) as f64;
                let row = (hz / 5) as f64;
                let base_lng = 110.12 + col * 0.12 + 0.01;
                let base_lat = -7.82 + row * 0.18 + 0.01;
                (base_lat, base_lng, base_lat + 0.005, base_lng + 0.005)
            } else if i < 3_000 {
                let hz = 5 + (i % 5);
                let col = (hz % 5) as f64;
                let row = (hz / 5) as f64;
                let base_lng = 110.12 + col * 0.12 + 0.01;
                let base_lat = -7.82 + row * 0.18 + 0.01;
                (base_lat, base_lng, base_lat + 0.005, base_lng + 0.005)
            } else {
                let clear_idx = i - 3_000;
                let col = (clear_idx % 5) as f64;
                let row = ((clear_idx / 5) % 3) as f64;
                let base_lng = 110.12 + col * 0.12 + 0.07;
                let base_lat = -7.82 + row * 0.18 + 0.09;
                (base_lat, base_lng, base_lat + 0.004, base_lng + 0.004)
            };

            edge_values.push(json!({
                "id": format!("e-{i}"),
                "from": i as u64,
                "to": (i + 1) as u64,
                "name": "Synthetic Road",
                "highway_type": "secondary",
                "length_m": 400.0,
                "speed_mps": 11.1,
                "coordinates": [[lng1, lat1], [lng2, lat2]]
            }));
        }
        let g = json!({ "edges": edge_values });

        let started = std::time::Instant::now();
        let classified = classify_edges(&g, &h);
        let elapsed = started.elapsed();

        let hard = classified
            .iter()
            .filter(|e| e.routing_action == RoutingAction::HardBlock)
            .count();
        let soft = classified
            .iter()
            .filter(|e| e.routing_action == RoutingAction::SoftPenalty)
            .count();
        let clear = classified
            .iter()
            .filter(|e| e.routing_action == RoutingAction::InfoOnly)
            .count();

        assert_eq!(classified.len(), 20_000);
        assert_eq!(hard, 2_000);
        assert_eq!(soft, 1_000);
        assert_eq!(clear, 17_000);
        assert!(
            elapsed.as_millis() < 500,
            "classifying 20,000 edges against 15 hazards took {} ms (limit < 500 ms)",
            elapsed.as_millis()
        );
    }
}
