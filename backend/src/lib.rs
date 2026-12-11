pub mod config;
pub mod core;
pub mod hazard;
pub mod magma;
pub mod models;
pub mod routes;
pub mod services;
pub mod storage;

use axum::Router;

use crate::core::state::AppState;

pub fn build_app(state: AppState) -> Router {
    routes::router(state)
}
