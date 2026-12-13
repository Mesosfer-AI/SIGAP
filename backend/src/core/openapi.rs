use utoipa::OpenApi;

/// Compile-time OpenAPI 3.1 specification aggregator for the SIGAP-Rute BFF API.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "SIGAP-Rute BFF API",
        version = "0.1.0",
        description = "Offline-first dynamic disaster evacuation BFF aggregating real-time MAGMA Indonesia Open API v2 (PVMBG) geohazard signals with strict rate-limit protection, GeoJSON hazard synthesis, and volunteer field reports."
    ),
    paths(
        crate::routes::health::health_handler,
        crate::routes::hazards::get_snapshot,
        crate::routes::hazards::get_edge_blocks,
        crate::routes::hazards::check_location,
        crate::routes::volcanoes::list_volcanoes,
        crate::routes::volcanoes::zone_index,
        crate::routes::volcanoes::get_catalog_hazards,
        crate::routes::roads::get_roads,
        crate::routes::regions::list_regions,
        crate::routes::regions::get_region_pack,
        crate::routes::regions::serve_pack_asset,
        crate::routes::regions::list_provinces,
        crate::routes::regions::list_cities,
        crate::routes::reports::create_report,
        crate::routes::reports::list_reports,
        crate::routes::reports::verify_report,
        crate::routes::reports::revoke_report,
        crate::routes::wms_proxy::proxy_wms
    ),
    components(schemas(
        crate::core::error::ErrorResponse,
        crate::magma::auth::TokenStatus,
        crate::models::magma::AreaItem,
        crate::models::magma::VolcanoKrb,
        crate::models::magma::VolcanoAdvisory,
        crate::models::magma::GroundMovementZone,
        crate::routes::volcanoes::VolcanoCatalogItem,
        crate::routes::volcanoes::VolcanoCatalog,
        crate::routes::volcanoes::VolcanoCatalogHazards,
        crate::routes::volcanoes::RecommendationStatus,
        crate::routes::roads::RoadGraph,
        crate::routes::roads::RoadNode,
        crate::routes::roads::RoadEdge,
        crate::models::region::RegionDefinition,
        crate::models::region::ShelterItem,
        crate::models::region::RegionPackManifest,
        crate::models::region::BlockingHazard,
        crate::models::region::EdgeBlock,
        crate::models::region::EdgeBlockSummary,
        crate::models::region::EdgeBlockResponse,
        crate::models::report::ReportCategory,
        crate::models::report::CreateReportRequest,
        crate::models::report::CreateReportResponse,
        crate::models::report::VolunteerReport,
        crate::models::snapshot::HazardType,
        crate::models::snapshot::RoutingAction,
        crate::models::snapshot::VolcanoSummary,
        crate::models::snapshot::PressReleaseSummary,
        crate::models::snapshot::VisualCameraSummary,
        crate::models::snapshot::AdvisoriesAndPress,
        crate::models::snapshot::UnifiedHazardSnapshot,
        crate::models::snapshot::ProvisionalAdvisoryNotice,
        crate::models::snapshot::LocationCheckResponse,
        crate::routes::health::StorageStatus,
        crate::routes::health::HealthResponse
    )),
    tags(
        (
            name = "System & Health",
            description = "BFF liveness, MAGMA stakeholder token state, upstream daily quota usage, and backing storage connectivity."
        ),
        (
            name = "Geohazards & Location",
            description = "Unified volcanic and ground-movement hazard snapshots and point-in-polygon multi-hazard coordinate checks."
        ),
        (
            name = "Offline Region Packs",
            description = "Supported volcanic evacuation pilot regions and downloadable offline pack manifests containing shelters, road graphs, and PMTiles availability."
        ),
        (
            name = "Administrative Areas",
            description = "Indonesian province and regency/city lookup lists sourced from MAGMA."
        ),
        (
            name = "Volunteer Field Reports",
            description = "Idempotent submission, retrieval, operator verification, and operator revocation of volunteer roadblock reports kept strictly separate from official PVMBG hazard data."
        ),
        (
            name = "WMS Map Tiles",
            description = "GeoWebCache-aligned PVMBG GeoServer WMS 1.1.1 PNG raster tile proxy."
        )
    )
)]
pub struct ApiDoc;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn openapi_spec_contains_metadata_paths_tags_and_schemas() {
        let raw_json = ApiDoc::openapi()
            .to_json()
            .expect("OpenAPI document should serialize to JSON");
        let spec: Value = serde_json::from_str(&raw_json).expect("OpenAPI JSON should parse");

        let version = spec["openapi"]
            .as_str()
            .expect("openapi version string should exist");
        assert!(
            version.starts_with("3.1"),
            "expected OpenAPI 3.1.x, got {version}"
        );
        assert_eq!(spec["info"]["title"], "SIGAP-Rute BFF API");
        assert_eq!(spec["info"]["version"], "0.1.0");

        let paths = spec["paths"]
            .as_object()
            .expect("paths object should exist");
        let expected_operations = [
            ("/bff/v1/health", "get"),
            ("/bff/v1/hazards/snapshot", "get"),
            ("/bff/v1/hazards/edge-blocks", "get"),
            ("/bff/v1/location/check", "get"),
            ("/bff/v1/volcanoes", "get"),
            ("/bff/v1/volcanoes/zone-index", "get"),
            ("/bff/v1/volcanoes/{code}/hazards", "get"),
            ("/bff/v1/volcanoes/{code}/roads", "get"),
            ("/bff/v1/regions", "get"),
            ("/bff/v1/regions/{id}/pack", "get"),
            ("/packs/{file}", "get"),
            ("/bff/v1/areas/provinces", "get"),
            ("/bff/v1/areas/provinces/{province_id}/cities", "get"),
            ("/bff/v1/reports", "get"),
            ("/bff/v1/reports", "post"),
            ("/bff/v1/reports/{report_id}/verify", "post"),
            ("/bff/v1/reports/{report_id}/revoke", "post"),
            ("/bff/v1/wms", "get"),
        ];
        let unique_paths: std::collections::HashSet<_> =
            expected_operations.iter().map(|(path, _)| *path).collect();
        assert_eq!(paths.len(), unique_paths.len());
        for (path, method) in expected_operations {
            let item = paths
                .get(path)
                .unwrap_or_else(|| panic!("missing OpenAPI path {path}"));
            assert!(
                item.get(method).and_then(Value::as_object).is_some(),
                "missing operation {method} on {path}"
            );
        }

        let tags: Vec<&str> = spec["tags"]
            .as_array()
            .expect("tags array should exist")
            .iter()
            .filter_map(|tag| tag["name"].as_str())
            .collect();
        for expected_tag in [
            "System & Health",
            "Geohazards & Location",
            "Offline Region Packs",
            "Administrative Areas",
            "Volunteer Field Reports",
            "WMS Map Tiles",
        ] {
            assert!(
                tags.contains(&expected_tag),
                "missing OpenAPI tag {expected_tag}"
            );
        }

        let schemas = spec["components"]["schemas"]
            .as_object()
            .expect("components.schemas object should exist");
        for expected_schema in [
            "ErrorResponse",
            "TokenStatus",
            "AreaItem",
            "VolcanoKrb",
            "VolcanoAdvisory",
            "GroundMovementZone",
            "RegionDefinition",
            "ShelterItem",
            "RegionPackManifest",
            "BlockingHazard",
            "EdgeBlock",
            "EdgeBlockSummary",
            "EdgeBlockResponse",
            "ReportCategory",
            "CreateReportRequest",
            "CreateReportResponse",
            "VolunteerReport",
            "HazardType",
            "RoutingAction",
            "VolcanoSummary",
            "PressReleaseSummary",
            "VisualCameraSummary",
            "AdvisoriesAndPress",
            "UnifiedHazardSnapshot",
            "ProvisionalAdvisoryNotice",
            "LocationCheckResponse",
            "StorageStatus",
            "HealthResponse",
        ] {
            assert!(
                schemas.contains_key(expected_schema),
                "missing schema {expected_schema}"
            );
        }
    }
}
