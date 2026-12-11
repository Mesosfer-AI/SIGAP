use geojson::{Geometry, Value};

pub const EARTH_RADIUS_KM: f64 = 6371.0088;

const INDONESIA_BBOX: [f64; 4] = [94.5, -11.5, 141.5, 6.5];
const MIN_CIRCLE_STEPS: usize = 8;
const MIN_SECTOR_STEPS: usize = 4;
const MIN_RADIUS: f64 = 0.01;
const MIN_HALF_ANGLE_DEG: f64 = 0.1;
const MAX_HALF_ANGLE_DEG: f64 = 180.0;

fn normalize_lng(lng: f64) -> f64 {
    if !lng.is_finite() {
        return 0.0;
    }
    if (-180.0..=180.0).contains(&lng) {
        return lng;
    }
    let wrapped = lng.rem_euclid(360.0);
    let normalized = if wrapped > 180.0 {
        wrapped - 360.0
    } else {
        wrapped
    };
    normalized.clamp(-180.0, 180.0)
}

fn sanitize_lat(lat: f64) -> f64 {
    if lat.is_finite() {
        lat.clamp(-90.0, 90.0)
    } else {
        0.0
    }
}

fn sanitize_min(value: f64, min: f64) -> f64 {
    if value.is_finite() {
        value.max(min)
    } else {
        min
    }
}

/// Computes the great-circle destination `(lat, lng)` in degrees from a start point,
/// clockwise bearing from true north in degrees, and distance in kilometers.
pub fn destination_point(lat: f64, lng: f64, bearing_deg: f64, distance_km: f64) -> (f64, f64) {
    let lat1 = sanitize_lat(lat).to_radians();
    let lng1 = normalize_lng(lng).to_radians();
    let bearing = if bearing_deg.is_finite() {
        bearing_deg.rem_euclid(360.0).to_radians()
    } else {
        0.0
    };
    let distance = sanitize_min(distance_km, 0.0);

    let angular_dist = distance / EARTH_RADIUS_KM;
    let sin_lat1 = lat1.sin();
    let cos_lat1 = lat1.cos();
    let sin_d = angular_dist.sin();
    let cos_d = angular_dist.cos();

    let sin_lat2 = (sin_lat1 * cos_d + cos_lat1 * sin_d * bearing.cos()).clamp(-1.0, 1.0);
    let lat2 = sin_lat2.asin();

    let y = bearing.sin() * sin_d * cos_lat1;
    let x = cos_d - sin_lat1 * sin_lat2;
    let lng2 = lng1 + y.atan2(x);

    (
        lat2.to_degrees().clamp(-90.0, 90.0),
        normalize_lng(lng2.to_degrees()),
    )
}

fn build_circle_polygon(lat: f64, lng: f64, radius_km: f64, steps: usize) -> Geometry {
    let center_lat = sanitize_lat(lat);
    let center_lng = normalize_lng(lng);
    let steps = steps.max(MIN_CIRCLE_STEPS);

    // Decreasing bearings trace the exterior ring counter-clockwise in [lng, lat] space (RFC 7946).
    let mut ring = Vec::with_capacity(steps + 1);
    for i in 0..steps {
        let bearing = if i == 0 {
            0.0
        } else {
            360.0 - 360.0 * (i as f64) / (steps as f64)
        };
        let (pt_lat, pt_lng) = destination_point(center_lat, center_lng, bearing, radius_km);
        ring.push(vec![pt_lng, pt_lat]);
    }
    ring.push(ring[0].clone());

    Geometry::new(Value::Polygon(vec![ring]))
}

pub fn circle_polygon(lat: f64, lng: f64, radius_km: f64, steps: usize) -> Geometry {
    let radius_km = sanitize_min(radius_km, MIN_RADIUS);
    build_circle_polygon(lat, lng, radius_km, steps)
}

pub fn sector_wedge_polygon(
    lat: f64,
    lng: f64,
    center_bearing_deg: f64,
    half_angle_deg: f64,
    radius_km: f64,
    steps: usize,
) -> Geometry {
    let apex_lat = sanitize_lat(lat);
    let apex_lng = normalize_lng(lng);
    let radius_km = sanitize_min(radius_km, MIN_RADIUS);
    if half_angle_deg.is_finite() && half_angle_deg >= MAX_HALF_ANGLE_DEG {
        return circle_polygon(apex_lat, apex_lng, radius_km, steps.max(MIN_CIRCLE_STEPS));
    }

    let center = if center_bearing_deg.is_finite() {
        center_bearing_deg.rem_euclid(360.0)
    } else {
        0.0
    };
    let half_angle = if half_angle_deg.is_finite() {
        half_angle_deg.max(MIN_HALF_ANGLE_DEG)
    } else {
        1.0
    };
    let steps = steps.max(MIN_SECTOR_STEPS);

    // Sweeping from center + half_angle down to center - half_angle keeps the exterior ring CCW.
    let start_bearing = center + half_angle;
    let total_sweep = 2.0 * half_angle;
    let apex = vec![apex_lng, apex_lat];

    let mut ring = Vec::with_capacity(steps + 3);
    ring.push(apex.clone());
    for i in 0..=steps {
        let bearing = start_bearing - total_sweep * (i as f64) / (steps as f64);
        let (pt_lat, pt_lng) = destination_point(apex_lat, apex_lng, bearing, radius_km);
        ring.push(vec![pt_lng, pt_lat]);
    }
    ring.push(apex);

    Geometry::new(Value::Polygon(vec![ring]))
}

pub fn point_buffer_polygon(lat: f64, lng: f64, radius_m: f64, steps: usize) -> Geometry {
    let radius_m = sanitize_min(radius_m, MIN_RADIUS);
    build_circle_polygon(lat, lng, radius_m / 1000.0, steps)
}

pub fn haversine_distance_km(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    if !lat1.is_finite() || !lng1.is_finite() || !lat2.is_finite() || !lng2.is_finite() {
        return f64::NAN;
    }

    let lat1 = sanitize_lat(lat1);
    let lng1 = normalize_lng(lng1);
    let lat2 = sanitize_lat(lat2);
    let lng2 = normalize_lng(lng2);

    let phi1 = lat1.to_radians();
    let phi2 = lat2.to_radians();
    let d_phi = (lat2 - lat1).to_radians();
    let d_lambda = (lng2 - lng1).to_radians();

    let sin_d_phi = (d_phi * 0.5).sin();
    let sin_d_lambda = (d_lambda * 0.5).sin();

    let a = (sin_d_phi * sin_d_phi + phi1.cos() * phi2.cos() * sin_d_lambda * sin_d_lambda)
        .clamp(0.0, 1.0);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());

    EARTH_RADIUS_KM * c
}

/// Checks whether `(lat, lng)` lies within `bbox = [min_lng, min_lat, max_lng, max_lat]`.
pub fn is_in_bbox(lat: f64, lng: f64, bbox: [f64; 4]) -> bool {
    if !lat.is_finite() || !lng.is_finite() || bbox.iter().any(|v| !v.is_finite()) {
        return false;
    }
    let [min_lng, min_lat, max_lng, max_lat] = bbox;
    (min_lat..=max_lat).contains(&lat) && (min_lng..=max_lng).contains(&lng)
}

/// Checks whether `(lat, lng)` lies within Indonesia's bounding box (CF-10).
pub fn is_in_indonesia_bbox(lat: f64, lng: f64) -> bool {
    is_in_bbox(lat, lng, INDONESIA_BBOX)
}

/// Ray-casting point-in-polygon test. `ring` holds `[lng, lat]` pairs (RFC 7946 order).
pub fn point_in_polygon(lat: f64, lng: f64, ring: &[[f64; 2]]) -> bool {
    if !lat.is_finite() || !lng.is_finite() || ring.len() < 3 {
        return false;
    }
    let (x, y) = (lng, lat);
    let mut inside = false;
    let mut j = ring.len() - 1;
    for (i, point) in ring.iter().enumerate() {
        let [xi, yi] = *point;
        let [xj, yj] = ring[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn cross(ox: f64, oy: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    (ax - ox) * (by - oy) - (ay - oy) * (bx - ox)
}

// Segments properly cross, or touch collinearly-overlapping, treating shared endpoints as crossing.
fn segments_cross(a1: (f64, f64), a2: (f64, f64), b1: (f64, f64), b2: (f64, f64)) -> bool {
    let d1 = cross(b1.0, b1.1, b2.0, b2.1, a1.0, a1.1);
    let d2 = cross(b1.0, b1.1, b2.0, b2.1, a2.0, a2.1);
    let d3 = cross(a1.0, a1.1, a2.0, a2.1, b1.0, b1.1);
    let d4 = cross(a1.0, a1.1, a2.0, a2.1, b2.0, b2.1);

    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    // Collinear overlap: endpoints of one segment lying on the other (zero-length safe: a point on a segment counts).
    // Cross products scale with coordinate magnitude (~110 degrees), so use a tolerance relative
    // to the segment lengths rather than f64::EPSILON, which is only ~2.2e-16.
    let scale = (a2.0 - a1.0)
        .abs()
        .max((a2.1 - a1.1).abs())
        .max((b2.0 - b1.0).abs())
        .max((b2.1 - b1.1).abs())
        .max(1.0);
    let tolerance = 1e-12 * scale * scale;
    // The bbox slack is in degrees, so derive it from the cross-product tolerance above.
    let degree_slack = tolerance.sqrt();
    let on_segment = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| {
        p.0 >= q.0.min(r.0) - degree_slack
            && p.0 <= q.0.max(r.0) + degree_slack
            && p.1 >= q.1.min(r.1) - degree_slack
            && p.1 <= q.1.max(r.1) + degree_slack
    };
    d1.abs() <= tolerance && on_segment(a1, b1, b2)
        || d2.abs() <= tolerance && on_segment(a2, b1, b2)
        || d3.abs() <= tolerance && on_segment(b1, a1, a2)
        || d4.abs() <= tolerance && on_segment(b2, a1, a2)
}

/// Tests a polyline against a GeoJSON Polygon. `points` are `(lat, lng)` pairs,
/// `rings` is the RFC 7946 coordinate array (outer ring + optional holes), each ring
/// holding `[lng, lat]` pairs. True when a point falls inside the polygon (respecting
/// holes) or any segment crosses a ring.
pub fn polyline_intersects_polygon(points: &[(f64, f64)], rings: &[Vec<[f64; 2]>]) -> bool {
    if points.is_empty()
        || rings.is_empty()
        || points.iter().any(|p| !p.0.is_finite() || !p.1.is_finite())
    {
        return false;
    }

    let inside_polygon = |lat: f64, lng: f64| -> bool {
        // Rings beyond the first are holes: inside outer AND outside every hole.
        rings.iter().enumerate().all(|(i, ring)| {
            let contained = point_in_polygon(lat, lng, ring);
            if i == 0 { contained } else { !contained }
        })
    };

    if points.iter().any(|&(lat, lng)| inside_polygon(lat, lng)) {
        return true;
    }

    let segments = points.windows(2).map(|w| {
        // Convert (lat, lng) to (x=lng, y=lat) for ring math.
        ((w[0].1, w[0].0), (w[1].1, w[1].0))
    });
    for (a1, a2) in segments {
        if a1 == a2 {
            continue;
        }
        for ring in rings {
            for pair in ring.windows(2) {
                let b1 = (pair[0][0], pair[0][1]);
                let b2 = (pair[1][0], pair[1][1]);
                if segments_cross(a1, a2, b1, b2) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract_exterior_ring(geom: &Geometry) -> &[Vec<f64>] {
        match &geom.value {
            Value::Polygon(rings) => {
                assert_eq!(rings.len(), 1, "expected a single exterior ring");
                &rings[0]
            }
            other => panic!("expected Polygon geometry, got {other:?}"),
        }
    }

    fn signed_ring_area(ring: &[Vec<f64>]) -> f64 {
        let origin_x = ring[0][0];
        let origin_y = ring[0][1];
        ring.windows(2)
            .map(|w| {
                let x1 = w[0][0] - origin_x;
                let y1 = w[0][1] - origin_y;
                let x2 = w[1][0] - origin_x;
                let y2 = w[1][1] - origin_y;
                x1 * y2 - x2 * y1
            })
            .sum::<f64>()
            * 0.5
    }

    #[test]
    fn destination_point_cardinal_bearings_accuracy() {
        let origin_lat = -7.542;
        let origin_lng = 110.446;
        let distance_km = 10.0;

        let (n_lat, n_lng) = destination_point(origin_lat, origin_lng, 0.0, distance_km);
        let (e_lat, e_lng) = destination_point(origin_lat, origin_lng, 90.0, distance_km);
        let (s_lat, s_lng) = destination_point(origin_lat, origin_lng, 180.0, distance_km);
        let (w_lat, w_lng) = destination_point(origin_lat, origin_lng, 270.0, distance_km);

        assert!(n_lat > origin_lat);
        assert!(s_lat < origin_lat);
        assert!(e_lng > origin_lng);
        assert!(w_lng < origin_lng);

        for (lat, lng) in [
            (n_lat, n_lng),
            (e_lat, e_lng),
            (s_lat, s_lng),
            (w_lat, w_lng),
        ] {
            let err = (haversine_distance_km(origin_lat, origin_lng, lat, lng) - distance_km).abs();
            assert!(err < 0.05, "distance error {err} km exceeded 0.05 km");
        }
    }

    #[test]
    fn destination_point_normalizes_antimeridian_longitude() {
        let (e_lat, e_lng) = destination_point(0.0, 179.9, 90.0, 50.0);
        assert!((-180.0..=180.0).contains(&e_lng));
        assert!(e_lng < 0.0);
        assert!((haversine_distance_km(0.0, 179.9, e_lat, e_lng) - 50.0).abs() < 0.05);

        let (w_lat, w_lng) = destination_point(0.0, -179.9, 270.0, 50.0);
        assert!((-180.0..=180.0).contains(&w_lng));
        assert!(w_lng > 0.0);
        assert!((haversine_distance_km(0.0, -179.9, w_lat, w_lng) - 50.0).abs() < 0.05);
    }

    #[test]
    fn circle_polygon_is_closed_ccw_and_lng_lat_ordered() {
        let lat = -7.542;
        let lng = 110.446;
        let radius_km = 5.0;
        let steps = 32;

        let geom = circle_polygon(lat, lng, radius_km, steps);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), steps + 1);
        assert_eq!(ring.first(), ring.last());
        assert!(
            signed_ring_area(ring) > 0.0,
            "exterior ring must be counter-clockwise"
        );

        for coord in ring {
            assert_eq!(coord.len(), 2);
            let (pt_lng, pt_lat) = (coord[0], coord[1]);
            assert!((109.0..=112.0).contains(&pt_lng));
            assert!((-9.0..=-6.0).contains(&pt_lat));
            let err = (haversine_distance_km(lat, lng, pt_lat, pt_lng) - radius_km).abs();
            assert!(err < 0.05);
        }
    }

    #[test]
    fn circle_polygon_clamps_invalid_steps_and_radius() {
        let geom = circle_polygon(-7.542, 110.446, -5.0, 2);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), MIN_CIRCLE_STEPS + 1);
        assert_eq!(ring.first(), ring.last());
        assert!(signed_ring_area(ring) > 0.0);

        let d = haversine_distance_km(-7.542, 110.446, ring[0][1], ring[0][0]);
        assert!((d - MIN_RADIUS).abs() < 0.005);
    }

    #[test]
    fn sector_wedge_polygon_is_closed_ccw_and_starts_at_apex() {
        let lat = -8.108;
        let lng = 112.92;
        let radius_km = 8.0;
        let steps = 12;

        let geom = sector_wedge_polygon(lat, lng, 135.0, 30.0, radius_km, steps);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), steps + 3);
        assert_eq!(ring.first(), Some(&vec![lng, lat]));
        assert_eq!(ring.last(), Some(&vec![lng, lat]));
        assert!(
            signed_ring_area(ring) > 0.0,
            "sector exterior ring must be counter-clockwise"
        );

        for coord in &ring[1..ring.len() - 1] {
            let err = (haversine_distance_km(lat, lng, coord[1], coord[0]) - radius_km).abs();
            assert!(err < 0.05);
        }
    }

    #[test]
    fn sector_wedge_polygon_clamps_invalid_inputs() {
        let geom = sector_wedge_polygon(-8.108, 112.92, 90.0, -15.0, 0.0, 1);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), MIN_SECTOR_STEPS + 3);
        assert_eq!(ring.first(), ring.last());
        assert!(signed_ring_area(ring) > 0.0);
    }

    #[test]
    fn point_buffer_polygon_converts_meters_and_clamps() {
        let geom = point_buffer_polygon(-6.2, 106.8, 500.0, 16);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), 17);
        assert_eq!(ring.first(), ring.last());
        assert!(signed_ring_area(ring) > 0.0);

        let d = haversine_distance_km(-6.2, 106.8, ring[0][1], ring[0][0]);
        assert!((d - 0.5).abs() < 0.01);

        let clamped = point_buffer_polygon(-6.2, 106.8, -10.0, 3);
        let clamped_ring = extract_exterior_ring(&clamped);
        assert_eq!(clamped_ring.len(), MIN_CIRCLE_STEPS + 1);
        assert_eq!(clamped_ring.first(), clamped_ring.last());
        assert!(signed_ring_area(clamped_ring) > 0.0);
    }

    #[test]
    fn haversine_distance_matches_known_points() {
        assert_eq!(haversine_distance_km(-7.542, 110.446, -7.542, 110.446), 0.0);

        let merapi_to_semeru = haversine_distance_km(-7.542, 110.446, -8.108, 112.92);
        assert!((275.0..=285.0).contains(&merapi_to_semeru));
    }

    #[test]
    fn is_in_indonesia_bbox_and_custom_bbox_validation() {
        assert!(is_in_indonesia_bbox(-7.542, 110.446));
        assert!(is_in_indonesia_bbox(-8.108, 112.92));
        assert!(is_in_indonesia_bbox(-11.5, 94.5));
        assert!(is_in_indonesia_bbox(6.5, 141.5));

        assert!(!is_in_indonesia_bbox(37.77, -122.41));
        assert!(!is_in_indonesia_bbox(f64::NAN, 110.446));
        assert!(!is_in_indonesia_bbox(-7.542, f64::NAN));
        assert!(!is_in_indonesia_bbox(f64::INFINITY, 110.446));
        assert!(!is_in_indonesia_bbox(-7.542, f64::NEG_INFINITY));

        let java_bbox = [105.0, -9.0, 115.0, -5.5];
        assert!(is_in_bbox(-7.542, 110.446, java_bbox));
        assert!(!is_in_bbox(3.595, 98.672, java_bbox));
        assert!(!is_in_bbox(-7.542, 110.446, [f64::NAN, -9.0, 115.0, -5.5]));
    }

    #[test]
    fn polyline_touching_ring_vertex_is_detected() {
        // Square ring [lng, lat]; polyline ends exactly on the ring's (0,0) vertex.
        let ring = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0], [0.0, 0.0]];
        let polygon = vec![ring];

        // Outside -> vertex touch (collinear branch).
        assert!(polyline_intersects_polygon(
            &[(-0.5, -0.5), (0.0, 0.0)],
            &polygon
        ));
        // Both endpoints ray-cast outside (they sit on the horizontal boundary), so only the
        // collinear branch can report the block: run along the top edge from outside to outside.
        assert!(polyline_intersects_polygon(
            &[(1.0, -0.5), (1.0, 0.5)],
            &polygon
        ));
        // Clearly outside -> no touch.
        assert!(!polyline_intersects_polygon(
            &[(-0.5, -0.5), (-0.4, -0.4)],
            &polygon
        ));
    }

    #[test]
    fn sector_wedge_polygon_delegates_to_circle_for_full_sweep() {
        let lat = -8.108;
        let lng = 112.92;
        let radius_km = 6.0;

        let full = sector_wedge_polygon(lat, lng, 45.0, 180.0, radius_km, 12);
        let expected = circle_polygon(lat, lng, radius_km, 12);
        assert_eq!(full, expected);

        let full_ring = extract_exterior_ring(&full);
        assert_eq!(full_ring.len(), 13);
        assert_eq!(full_ring.first(), full_ring.last());
        assert!(signed_ring_area(full_ring) > 0.0);
        assert!(
            full_ring
                .iter()
                .all(|pt| pt.as_slice() != [lng, lat].as_slice())
        );

        let over_full = sector_wedge_polygon(lat, lng, 45.0, 270.0, radius_km, 4);
        assert_eq!(
            over_full,
            circle_polygon(lat, lng, radius_km, MIN_CIRCLE_STEPS)
        );
    }

    #[test]
    fn sector_wedge_polygon_normalizes_extreme_center_bearing() {
        let lat = -8.108;
        let lng = 112.92;
        let geom = sector_wedge_polygon(lat, lng, 1e17, 30.0, 8.0, 12);
        let ring = extract_exterior_ring(&geom);

        assert_eq!(ring.len(), 15);
        assert_eq!(ring.first(), ring.last());
        assert_ne!(ring[1], ring[ring.len() - 2]);
        assert!(signed_ring_area(ring) > 0.0);
        for coord in &ring[1..ring.len() - 1] {
            let err = (haversine_distance_km(lat, lng, coord[1], coord[0]) - 8.0).abs();
            assert!(err < 0.05);
        }
    }

    #[test]
    fn haversine_distance_handles_extreme_and_non_finite_inputs() {
        let extreme_lng = haversine_distance_km(0.0, 1e308, 0.0, -1e308);
        assert!(extreme_lng.is_finite() && extreme_lng >= 0.0);

        let poles = haversine_distance_km(1e308, 0.0, -1e308, 0.0);
        let expected_half_circumference = std::f64::consts::PI * EARTH_RADIUS_KM;
        assert!((poles - expected_half_circumference).abs() < 0.05);

        assert!(haversine_distance_km(f64::NAN, 0.0, 0.0, 0.0).is_nan());
        assert!(haversine_distance_km(0.0, f64::INFINITY, 0.0, 0.0).is_nan());
        assert!(haversine_distance_km(0.0, 0.0, f64::NEG_INFINITY, 0.0).is_nan());
        assert!(haversine_distance_km(0.0, 0.0, 0.0, f64::NAN).is_nan());
    }

    #[test]
    fn geometry_functions_sanitize_non_finite_inputs() {
        let assert_valid_ring = |geom: &Geometry| {
            let ring = extract_exterior_ring(geom);
            assert!(ring.len() >= 4);
            assert_eq!(ring.first(), ring.last());
            assert!(signed_ring_area(ring) > 0.0);
            for coord in ring {
                assert_eq!(coord.len(), 2);
                assert!(coord[0].is_finite() && (-180.0..=180.0).contains(&coord[0]));
                assert!(coord[1].is_finite() && (-90.0..=90.0).contains(&coord[1]));
            }
        };

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let (lat, lng) = destination_point(bad, bad, bad, bad);
            assert!(lat.is_finite() && (-90.0..=90.0).contains(&lat));
            assert!(lng.is_finite() && (-180.0..=180.0).contains(&lng));

            assert_valid_ring(&circle_polygon(bad, bad, bad, 8));
            assert_valid_ring(&sector_wedge_polygon(bad, bad, bad, bad, bad, 4));
            assert_valid_ring(&point_buffer_polygon(bad, bad, bad, 8));
        }
    }
}
