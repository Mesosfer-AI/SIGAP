use axum::{
    Json,
    extract::{Path, Query, State},
    response::{IntoResponse, Response},
};
use http::{HeaderMap, StatusCode, header::CACHE_CONTROL};
use uuid::Uuid;

use crate::{
    core::{
        error::{AppError, AppResult},
        state::AppState,
    },
    hazard::snapshot::find_region_in_dir,
    models::site::SiteProposal,
};

use super::reports::{ReportsQuery, authorize_admin};

pub async fn public_sites(
    State(state): State<AppState>,
    Query(query): Query<ReportsQuery>,
) -> AppResult<Response> {
    list_sites(&state, query, false).await
}

pub async fn review_queue(
    State(state): State<AppState>,
    Query(query): Query<ReportsQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    authorize_admin(&state, &headers)?;
    list_sites(&state, query, true).await
}

async fn list_sites(state: &AppState, query: ReportsQuery, review: bool) -> AppResult<Response> {
    let region = query
        .region
        .as_deref()
        .and_then(|id| find_region_in_dir(id, &state.config.pack_dir))
        .ok_or_else(|| AppError::BadRequest("a supported region is required".to_owned()))?;
    require_storage(state)?;
    Ok((
        [(CACHE_CONTROL, "no-store")],
        Json(state.pg.list_sites(&region.region_id, review).await?),
    )
        .into_response())
}

pub async fn propose_site(
    State(state): State<AppState>,
    Json(mut proposal): Json<SiteProposal>,
) -> AppResult<(StatusCode, Json<serde_json::Value>)> {
    require_storage(&state)?;
    validate_proposal(&mut proposal, &state.config.pack_dir)?;
    state.pg.propose_site(proposal).await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({"accepted": true})),
    ))
}

pub async fn verify_site(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    review_site(&state, &headers, id, true).await
}

pub async fn revoke_site(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> AppResult<Json<serde_json::Value>> {
    review_site(&state, &headers, id, false).await
}

async fn review_site(
    state: &AppState,
    headers: &HeaderMap,
    id: Uuid,
    verify: bool,
) -> AppResult<Json<serde_json::Value>> {
    authorize_admin(state, headers)?;
    require_storage(state)?;
    if !state.pg.review_site(id, verify).await? {
        return Err(AppError::NotFound(
            "site is unavailable for review".to_owned(),
        ));
    }
    Ok(Json(serde_json::json!({"updated": true})))
}

fn require_storage(state: &AppState) -> AppResult<()> {
    if state.config.production && !state.pg.is_postgres_connected() {
        return Err(AppError::ServiceUnavailable(
            "evacuation sites require PostgreSQL".to_owned(),
        ));
    }
    Ok(())
}

fn validate_proposal(proposal: &mut SiteProposal, pack_dir: &std::path::Path) -> AppResult<()> {
    let region = find_region_in_dir(&proposal.region_id, pack_dir)
        .ok_or_else(|| AppError::BadRequest("Wilayah pos tidak didukung.".to_owned()))?;
    let [west, south, east, north] = region.bbox;
    if !(west..=east).contains(&proposal.lng) || !(south..=north).contains(&proposal.lat) {
        return Err(AppError::BadRequest(
            "Pilih pin di dalam wilayah pos.".to_owned(),
        ));
    }
    proposal.name = proposal.name.trim().to_owned();
    if proposal.name.is_empty()
        || proposal.name.chars().count() > 100
        || proposal.name.chars().any(char::is_control)
    {
        return Err(AppError::BadRequest(
            "Nama pos harus berisi 1 sampai 100 karakter.".to_owned(),
        ));
    }
    if proposal.id.is_nil()
        || proposal
            .capacity
            .is_some_and(|capacity| !(1..=100_000).contains(&capacity))
    {
        return Err(AppError::BadRequest(
            "ID atau kapasitas pos tidak valid.".to_owned(),
        ));
    }
    proposal.region_id = region.region_id;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::postgres::PgStore;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use tower::ServiceExt;

    #[tokio::test]
    async fn site_http_flow_requires_an_operator_before_publication() {
        let mut config = crate::config::AppConfig::default_for_tests();
        config.report_admin_token = Some("test-operator".to_owned());
        let app = super::super::router(AppState::for_tests(config).unwrap());
        let id = Uuid::new_v4();
        let submission = Request::post("/bff/v1/sites")
            .header("Content-Type", "application/json")
            .body(Body::from(
                serde_json::json!({
                    "id": id, "region_id": "merapi", "name": "Balai Desa",
                    "lat": -7.65, "lng": 110.44, "capacity": 60,
                    "status": "verified"
                })
                .to_string(),
            ))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(submission).await.unwrap().status(),
            StatusCode::ACCEPTED
        );

        let public_list = || {
            Request::get("/bff/v1/sites?region=merapi")
                .body(Body::empty())
                .unwrap()
        };
        let body = app
            .clone()
            .oneshot(public_list())
            .await
            .unwrap()
            .into_body();
        assert_eq!(to_bytes(body, 4096).await.unwrap().as_ref(), b"[]");

        let verify_path = format!("/bff/v1/sites/{id}/verify");
        let unauthenticated = Request::post(verify_path.as_str())
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(unauthenticated).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let verify = Request::post(verify_path.as_str())
            .header("X-Admin-Token", "test-operator")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(verify).await.unwrap().status(),
            StatusCode::OK
        );
        let body = app.oneshot(public_list()).await.unwrap().into_body();
        let sites =
            serde_json::from_slice::<serde_json::Value>(&to_bytes(body, 4096).await.unwrap())
                .unwrap();
        assert_eq!(sites[0]["id"], id.to_string());
        assert_eq!(sites[0]["status"], "verified");
    }

    #[tokio::test]
    async fn only_currently_verified_sites_are_public() {
        let store = PgStore::new_in_memory();
        let mut proposal = SiteProposal {
            id: Uuid::new_v4(),
            region_id: "Merapi".to_owned(),
            name: " Balai Desa ".to_owned(),
            lat: -7.65,
            lng: 110.44,
            capacity: Some(60),
        };
        validate_proposal(&mut proposal, std::path::Path::new(".")).expect("valid proposal");
        store.propose_site(proposal.clone()).await.unwrap();
        store.propose_site(proposal.clone()).await.unwrap();
        assert_eq!(store.list_sites("merapi", true).await.unwrap().len(), 1);
        assert!(store.list_sites("merapi", false).await.unwrap().is_empty());
        assert!(store.review_site(proposal.id, true).await.unwrap());
        assert_eq!(
            store.list_sites("merapi", false).await.unwrap()[0]
                .proposal
                .name,
            "Balai Desa"
        );
        assert!(store.list_sites("semeru", false).await.unwrap().is_empty());
        assert!(store.review_site(proposal.id, false).await.unwrap());
        assert!(!store.review_site(proposal.id, true).await.unwrap());
        assert!(store.list_sites("merapi", false).await.unwrap().is_empty());
        proposal.lat = -6.1;
        assert!(validate_proposal(&mut proposal, std::path::Path::new(".")).is_err());
    }
}
