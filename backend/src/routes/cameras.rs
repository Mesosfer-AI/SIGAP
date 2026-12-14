use crate::core::{
    error::{AppError, AppResult},
    state::AppState,
};
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use http::header::{CACHE_CONTROL, CONTENT_TYPE};
use std::time::Duration;

const PREFIX: &str = "https://vsi.esdm.go.id/outpost-hub/visual-images/render/";

fn allowed_image(url: &str) -> bool {
    url.strip_prefix(PREFIX).is_some_and(|path| {
        !path.is_empty()
            && !path.contains("..")
            && path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
    })
}

fn unavailable() -> AppError {
    AppError::ServiceUnavailable("Camera image unavailable".into())
}

pub async fn image(
    State(state): State<AppState>,
    Path((region, id)): Path<(String, String)>,
) -> AppResult<impl IntoResponse> {
    // Only use a URL already supplied by a synced snapshot, never a client URL.
    let url = state
        .snapshots
        .read()
        .await
        .get(&region)
        .and_then(|s| {
            s.advisories_and_press
                .visual_cameras
                .iter()
                .find(|cam| cam.id == id && cam.captured_at.is_some())
        })
        .and_then(|cam| cam.image_url.clone())
        .filter(|s| allowed_image(s))
        .ok_or_else(|| AppError::NotFound("Unknown camera frame".into()))?;
    let key = format!("sigap:camera:{url}");
    let bytes = if let Some(bytes) = state.cache.get_bytes(&key).await? {
        bytes
    } else {
        static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _guard = LOCK.lock().await;
        if let Some(bytes) = state.cache.get_bytes(&key).await? {
            bytes
        } else {
            state.cache.set_bytes_ex(&key, &[], 30).await?;
            let mut resp = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(8))
                .build()
                .map_err(|_| unavailable())?
                .get(url)
                .send()
                .await
                .map_err(|_| unavailable())?;
            if resp.status() != http::StatusCode::OK {
                return Err(unavailable());
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = resp.chunk().await.map_err(|_| unavailable())? {
                if bytes.len() + chunk.len() > 5 * 1024 * 1024 {
                    return Err(unavailable());
                }
                bytes.extend_from_slice(&chunk);
            }
            if !bytes.starts_with(&[255, 216, 255]) {
                return Err(unavailable());
            }
            state.cache.set_bytes_ex(&key, &bytes, 300).await?;
            bytes
        }
    };
    if bytes.is_empty() {
        return Err(unavailable());
    }
    Ok((
        [
            (CONTENT_TYPE, "image/jpeg"),
            (CACHE_CONTROL, "public, max-age=60"),
        ],
        bytes,
    ))
}

#[test]
fn camera_only_accepts_published_image_paths() {
    assert!(allowed_image(&format!("{PREFIX}station/frame.jpg")));
    assert!(!allowed_image(&format!("{PREFIX}../api/login")));
    assert!(!allowed_image(&format!("{PREFIX}frame.jpg?secret_key=abc")));
    assert!(!allowed_image("https://example.org/frame.jpg"));
}
