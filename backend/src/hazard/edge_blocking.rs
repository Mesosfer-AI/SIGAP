use chrono::{Duration, Utc};
use serde_json::{Value, json};

use crate::hazard::geometry::{point_buffer_polygon, polyline_intersects_polygon};
use crate::models::region::{BlockingHazard, EdgeBlock};
use crate::models::report::VolunteerReport;
use crate::models::snapshot::RoutingAction;

const DEFAULT_SOFT_PENALTY: f64 = 5.0;
pub const VERIFIED_REPORT_BUFFER_M: f64 = 100.0;
// A verified block stops blocking after this many days so a never-cleared report cannot
// pin a road shut forever; the report keeps status "verified", only its blocking effect expires.
pub const VOLUNTEER_BLOCK_MAX_AGE_DAYS: i64 = 7;

// ponytail: O(edges x hazards) scan without spatial index; fine for the pilot
// road graphs (~dozens of edges). Add an R-tree if real OSM graphs (15k+ edges) land.
/// Classifies road graph edges against hazard polygon features (FR-03).
/// HARD_BLOCK wins over SOFT_PENALTY; INFO_ONLY hazards are ignored.
pub fn classify_edges(graph: &Value, hazard_polygons: &Value) -> Vec<EdgeBlock> {
    let hazards = active_hazards(hazard_polygons);
    let Some(edges) = graph["edges"].as_array() else {
        return Vec::new();
    };

    edges
        .iter()
        .map(|edge| classify_edge(edge, &hazards))
        .collect()
}

/// Converts operator-verified volunteer reports into HARD_BLOCK hazard features (FR-03).
/// Unverified reports are ignored so they stay non-blocking, and verified reports older than
/// [`VOLUNTEER_BLOCK_MAX_AGE_DAYS`] stop contributing a blocking feature.
pub fn verified_report_features(reports: &[VolunteerReport]) -> Value {
    let blocking_since = Utc::now() - Duration::days(VOLUNTEER_BLOCK_MAX_AGE_DAYS);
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

struct ActiveHazard {
    id: String,
    hazard_type: String,
    action: RoutingAction,
    penalty_multiplier: Option<f64>,
    // One entry per polygon; each polygon is its rings (outer + holes).
    polygons: Vec<Vec<Vec<[f64; 2]>>>,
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
        let Some(polygons) = geometry_polygons(&feature["geometry"]) else {
            // Fail-open is unsafe for blocking hazards: surface the data defect instead of hiding it.
            tracing::warn!(
                hazard_id,
                "skipping hazard with unparseable polygon geometry"
            );
            continue;
        };
        hazards.push(ActiveHazard {
            id: feature["id"].as_str().unwrap_or_default().to_owned(),
            hazard_type: props["hazard_type"].as_str().unwrap_or_default().to_owned(),
            action,
            penalty_multiplier: props["penalty_multiplier"].as_f64(),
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

fn classify_edge(edge: &Value, hazards: &[ActiveHazard]) -> EdgeBlock {
    let edge_id = edge["id"].as_str().unwrap_or_default();
    let coords = edge["coordinates"].as_array();
    let points: Vec<(f64, f64)> = coords
        .map(|coords| {
            coords
                .iter()
                .filter_map(|p| {
                    let pair = p.as_array()?;
                    let lng = pair.first()?.as_f64()?;
                    let lat = pair.get(1)?.as_f64()?;
                    Some((lat, lng))
                })
                .collect()
        })
        .unwrap_or_default();
    // A dropped or missing coordinate could hide a real crossing, so surface the data defect.
    if coords.is_none_or(|coords| coords.len() != points.len()) {
        tracing::warn!(
            edge_id,
            "edge has missing/unparseable coordinates; classification may under-report"
        );
    }

    let mut blocking: Vec<BlockingHazard> = Vec::new();
    let mut action = RoutingAction::InfoOnly;
    let mut multiplier: Option<f64> = None;

    for hazard in hazards {
        let hit = hazard
            .polygons
            .iter()
            .any(|polygon| polyline_intersects_polygon(&points, polygon));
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
                    multiplier = Some(multiplier.map_or(value, |current| current.max(value)));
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
            reported_at: Utc::now() - Duration::days(age_days),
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
}
