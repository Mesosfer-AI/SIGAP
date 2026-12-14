use axum::{
    Router,
    routing::{get, post},
};
use tower_http::{
    compression::{
        CompressionLayer,
        predicate::{DefaultPredicate, NotForContentType, Predicate},
    },
    cors::CorsLayer,
    trace::TraceLayer,
};

use crate::core::state::AppState;

mod cameras;
pub mod hazards;
pub mod health;
pub mod regions;
pub mod reports;
pub mod roads;
pub mod sites;
pub mod swagger;
pub mod volcanoes;
pub mod wms_proxy;

pub fn router(state: AppState) -> Router {
    let compression = CompressionLayer::new().compress_when(
        DefaultPredicate::new().and(NotForContentType::const_new("application/vnd.pmtiles")),
    );

    Router::new()
        .route("/bff/v1/cameras/{region}/{id}", get(cameras::image))
        .route("/bff/v1/health", get(health::health_handler))
        .route("/bff/v1/hazards/snapshot", get(hazards::get_snapshot))
        .route("/bff/v1/hazards/edge-blocks", get(hazards::get_edge_blocks))
        .route("/bff/v1/location/check", get(hazards::check_location))
        .route("/bff/v1/volcanoes", get(volcanoes::list_volcanoes))
        .route("/bff/v1/volcanoes/zone-index", get(volcanoes::zone_index))
        .route("/bff/v1/volcanoes/{code}/roads", get(roads::get_roads))
        .route(
            "/bff/v1/volcanoes/{code}/hazards",
            get(volcanoes::get_catalog_hazards),
        )
        .route("/bff/v1/regions", get(regions::list_regions))
        .route("/bff/v1/regions/{id}/pack", get(regions::get_region_pack))
        .route("/packs/{file}", get(regions::serve_pack_asset))
        .route("/bff/v1/areas/provinces", get(regions::list_provinces))
        .route(
            "/bff/v1/areas/provinces/{province_id}/cities",
            get(regions::list_cities),
        )
        .route(
            "/bff/v1/reports",
            get(reports::list_reports).post(reports::create_report),
        )
        .route(
            "/bff/v1/reports/{report_id}/verify",
            post(reports::verify_report),
        )
        .route(
            "/bff/v1/reports/{report_id}/revoke",
            post(reports::revoke_report),
        )
        .route(
            "/bff/v1/sites",
            get(sites::public_sites).post(sites::propose_site),
        )
        .route("/bff/v1/sites/review", get(sites::review_queue))
        .route("/bff/v1/sites/{id}/verify", post(sites::verify_site))
        .route("/bff/v1/sites/{id}/revoke", post(sites::revoke_site))
        .route("/bff/v1/wms", get(wms_proxy::proxy_wms))
        .route("/api-docs/openapi.json", get(swagger::openapi_json))
        .route("/bff/v1/openapi.json", get(swagger::openapi_json))
        .route("/swagger-ui", get(swagger::swagger_ui))
        .route("/docs", get(swagger::swagger_ui))
        .with_state(state)
        .layer(compression)
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
}
