use std::{fs, io, path::Path};

use geojson::{FeatureCollection, Value as GeometryValue};
use serde_json::{Value, json};

use crate::hazard::geometry::is_in_indonesia_bbox;
use crate::hazard::snapshot::find_region_in_dir;
use crate::models::region::RegionDefinition;
use crate::models::snapshot::RoutingAction;

pub(crate) const CATALOG_KRB: &[(&str, &str, &str)] = include!("krb_data/catalog/index.rs");

pub fn official_krb_zones(region_id: &str, pack_dir: &Path) -> Option<Value> {
    let (volcano, minimum_edition, bundled) = match region_id {
        "merapi" => ("Merapi", 2010, include_str!("krb_data/merapi.geojson")),
        "semeru" => ("Semeru", 2021, include_str!("krb_data/semeru.geojson")),
        _ => {
            let region = find_region_in_dir(region_id, pack_dir)?;
            return additional_region_krb(&region, pack_dir);
        }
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

pub(crate) fn additional_region_krb(region: &RegionDefinition, pack_dir: &Path) -> Option<Value> {
    let raw =
        fs::read_to_string(pack_dir.join(format!("{}.krb.geojson", region.region_id))).ok()?;
    let zones = normalize_portal_krb(&raw, &region.region_id, &region.volcano_code, &region.name)?;
    let [west, south, east, north] = region.bbox;
    fn within(value: &Value, west: f64, south: f64, east: f64, north: f64) -> bool {
        let Some(items) = value.as_array() else {
            return false;
        };
        if let (Some(lng), Some(lat)) = (
            items.first().and_then(Value::as_f64),
            items.get(1).and_then(Value::as_f64),
        ) {
            return (west..east).contains(&lng)
                && (south..north).contains(&lat)
                && lng > west
                && lat > south;
        }
        !items.is_empty()
            && items
                .iter()
                .all(|item| within(item, west, south, east, north))
    }
    zones["features"]
        .as_array()?
        .iter()
        .all(|feature| {
            within(
                &feature["geometry"]["coordinates"],
                west,
                south,
                east,
                north,
            )
        })
        .then_some(zones)
}

pub(crate) fn catalog_krb_zones(
    code: &str,
    magma_name: Option<&str>,
    pack_dir: &Path,
) -> Option<Value> {
    let pilot = match code {
        "MER" => Some(("merapi", "Merapi")),
        "SMR" => Some(("semeru", "Semeru")),
        _ => None,
    };
    if let Some((region_id, official_name)) = pilot {
        if magma_name.is_some_and(|name| !name.eq_ignore_ascii_case(official_name)) {
            return None;
        }
        return official_krb_zones(region_id, pack_dir);
    }

    let bundled = CATALOG_KRB
        .iter()
        .find(|(bundle_code, _, _)| *bundle_code == code);
    let name = magma_name.or_else(|| bundled.map(|(_, name, _)| *name))?;
    let region_id = code.to_ascii_lowercase();
    let bundled_zones =
        bundled.and_then(|(_, _, raw)| normalize_portal_krb(raw, &region_id, code, name));
    let local_zones = fs::read_to_string(pack_dir.join(format!("{region_id}.krb.geojson")))
        .ok()
        .and_then(|raw| normalize_portal_krb(&raw, &region_id, code, name));
    [bundled_zones, local_zones]
        .into_iter()
        .flatten()
        .max_by_key(|zones| zones["edition"].as_u64())
}

fn normalize_portal_krb(raw: &str, region_id: &str, code: &str, name: &str) -> Option<Value> {
    let zones = normalize_krb_zones(raw, region_id, name, 1900)?;
    let expected_source =
        format!("https://vsi.esdm.go.id/portalmbg/api/download-asset/ga/krb/vector/{code}");
    (zones["source"].as_str()? == expected_source).then_some(zones)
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
