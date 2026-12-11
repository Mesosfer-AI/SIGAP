use std::{fs, io, path::Path};

use geojson::{FeatureCollection, Value as GeometryValue};
use serde_json::{Value, json};

use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::models::snapshot::RoutingAction;

pub fn official_krb_zones(region_id: &str, pack_dir: &Path) -> Option<Value> {
    let (volcano, minimum_edition, bundled) = match region_id {
        "merapi" => ("Merapi", 2010, include_str!("krb_data/merapi.geojson")),
        "semeru" => ("Semeru", 2021, include_str!("krb_data/semeru.geojson")),
        _ => return None,
    };
    let path = pack_dir.join(format!("{region_id}.krb.geojson"));
    match fs::read_to_string(&path) {
        Ok(raw) => {
            if let Some(zones) = normalize_krb_zones(&raw, region_id, volcano, minimum_edition) {
                return Some(zones);
            }
            tracing::warn!(
                region_id,
                "KRB export is invalid, outdated or missing levels II/III"
            );
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => {
            tracing::warn!(region_id, error = %err, "cannot read official KRB zones");
        }
    }
    normalize_krb_zones(bundled, region_id, volcano, minimum_edition)
}

fn normalize_krb_zones(
    raw: &str,
    region_id: &str,
    volcano: &str,
    minimum_edition: u64,
) -> Option<Value> {
    let collection: FeatureCollection = raw.parse().ok()?;
    let metadata = collection.foreign_members.as_ref()?;
    let source = metadata.get("source")?.as_str()?;
    let edition = metadata.get("edition")?.as_u64()?;
    if !source.starts_with("https://") || edition < minimum_edition {
        return None;
    }

    let mut levels = [false; 3];
    let mut features = Vec::with_capacity(collection.features.len());
    for (index, feature) in collection.features.into_iter().enumerate() {
        let attrs = feature.properties.as_ref()?;
        let name = attrs.get("namobj")?.as_str()?;
        if !name.eq_ignore_ascii_case(volcano) {
            return None;
        }
        let level = attrs.get("indga")?.as_u64()?;
        let (label, action, multiplier) = match level {
            1 => ("I", RoutingAction::InfoOnly, None),
            2 => ("II", RoutingAction::SoftPenalty, Some(5.0)),
            3 => ("III", RoutingAction::HardBlock, None),
            _ => return None,
        };
        let geometry = feature.geometry?;
        match &geometry.value {
            GeometryValue::Polygon(rings) if valid_polygon(rings) => {}
            GeometryValue::MultiPolygon(polygons)
                if !polygons.is_empty() && polygons.iter().all(|rings| valid_polygon(rings)) => {}
            _ => return None,
        }
        levels[level as usize - 1] = true;
        features.push(json!({
            "type": "Feature",
            "id": format!("pvmbg-krb-{region_id}-{index}"),
            "geometry": geometry,
            "properties": {
                "hazard_type": "OFFICIAL_VOLCANO_KRB",
                "routing_action": action,
                "penalty_multiplier": multiplier,
                "title": format!("KRB {label} Gunung {volcano}"),
                "krb_level": level,
                "volcano_name": volcano,
                "source_endpoint": source,
                "is_simulated": false
            }
        }));
    }

    (levels[1] && levels[2]).then(|| {
        json!({
            "type": "FeatureCollection",
            "source": source,
            "edition": edition,
            "features": features
        })
    })
}

fn valid_polygon(rings: &[Vec<Vec<f64>>]) -> bool {
    !rings.is_empty()
        && rings.iter().all(|ring| {
            ring.len() >= 4
                && ring.first() == ring.last()
                && ring
                    .iter()
                    .all(|point| point.len() >= 2 && is_in_indonesia_bbox(point[1], point[0]))
                && ring
                    .windows(2)
                    .map(|pair| pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1])
                    .sum::<f64>()
                    .abs()
                    > 1e-12
        })
}
