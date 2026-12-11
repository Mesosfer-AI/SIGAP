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

pub mod hazards;
pub mod health;
pub mod regions;
pub mod reports;
pub mod swagger;
pub mod volcanoes;
pub mod wms_proxy;

pub fn router(state: AppState) -> Router {
    let compression = CompressionLayer::new().compress_when(
        DefaultPredicate::new().and(NotForContentType::const_new("application/vnd.pmtiles")),
    );

    Router::new()
        .route("/bff/v1/health", get(health::health_handler))
        .route("/bff/v1/hazards/snapshot", get(hazards::get_snapshot))
        .route("/bff/v1/hazards/edge-blocks", get(hazards::get_edge_blocks))
        .route("/bff/v1/hazards/simulations", get(hazards::get_simulations))
        .route("/bff/v1/location/check", get(hazards::check_location))
        .route("/bff/v1/volcanoes", get(volcanoes::list_volcanoes))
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
