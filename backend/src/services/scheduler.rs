use std::time::Duration;

use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use crate::core::state::{AppState, is_newer_cap_timestamp, newest_cap_updated};

// Headroom above MagmaClient's cache TTL so fixed-phase ticks land after expiry rather than ~RTT early.
const CACHE_TTL_HEADROOM_SECS: u64 = 5;
const HEADROOM_MIN_POLL_SECS: u64 = 10;

pub fn spawn_background_poller(state: AppState) -> JoinHandle<()> {
    let cap_secs = effective_poll_secs(state.config.cap_poll_secs);
    let fast_secs = effective_poll_secs(state.config.fast_poll_secs);

    tokio::spawn(async move {
        tracing::info!(
            cap_poll_secs = cap_secs,
            fast_poll_secs = fast_secs,
            "background hazard poller started"
        );

        run_full_sync(&state, "startup").await;

        let mut cap_interval = tokio::time::interval(Duration::from_secs(cap_secs));
        cap_interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

        let mut full_sync_interval = tokio::time::interval(Duration::from_secs(fast_secs));
        full_sync_interval.set_missed_tick_behavior(MissedTickBehavior::Skip);

        // Consume Tokio's immediate t=0 ticks so startup warmup is not duplicated.
        cap_interval.tick().await;
        full_sync_interval.tick().await;

        loop {
            tokio::select! {
                _ = cap_interval.tick() => {
                    poll_cap_and_sync_if_changed(&state).await;
                }
                _ = full_sync_interval.tick() => {
                    run_full_sync(&state, "scheduled").await;
                }
            }
        }
    })
}

fn effective_poll_secs(configured_secs: u64) -> u64 {
    let base = configured_secs.max(3);
    if base >= HEADROOM_MIN_POLL_SECS {
        base.saturating_add(CACHE_TTL_HEADROOM_SECS)
    } else {
        base
    }
}

// CF-01: trigger /api/v2 refreshes from CAP polling only when a newer CAP timestamp appears.
async fn poll_cap_and_sync_if_changed(state: &AppState) {
    let entries = match state.magma.fetch_cap_feed().await {
        Ok(entries) => entries,
        Err(err) => {
            tracing::warn!(error = %err, "background CAP feed poll failed");
            return;
        }
    };

    let Some(latest_updated) = newest_cap_updated(&entries) else {
        tracing::debug!("background CAP feed poll returned no timestamped entries");
        return;
    };

    let has_newer = {
        let current = state.last_cap_updated.read().await;
        is_newer_cap_timestamp(&latest_updated, current.as_deref())
    };

    if !has_newer {
        tracing::debug!(
            latest_updated = %latest_updated,
            "CAP feed has no newer alert timestamp; skipping /api/v2 sync"
        );
        return;
    }

    tracing::info!(
        latest_updated = %latest_updated,
        "new CAP alert timestamp detected; triggering region sync"
    );
    if run_full_sync(state, "cap_change").await {
        state.advance_last_cap_updated(latest_updated).await;
    }
}

async fn run_full_sync(state: &AppState, trigger: &'static str) -> bool {
    match state.sync_all_regions().await {
        Ok(synced_regions) => {
            tracing::info!(
                trigger,
                synced_regions,
                "background hazard snapshot sync completed"
            );
            true
        }
        Err(err) => {
            tracing::warn!(
                trigger,
                error = %err,
                "background hazard snapshot sync failed"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::{SignedDuration as Duration, Timestamp};

    use super::*;
    use crate::config::AppConfig;
    use crate::models::magma::CapFeedEntry;

    #[test]
    fn effective_poll_secs_adds_headroom_only_for_production_intervals() {
        assert_eq!(effective_poll_secs(0), 3);
        assert_eq!(effective_poll_secs(1), 3);
        assert_eq!(effective_poll_secs(2), 3);
        assert_eq!(effective_poll_secs(9), 9);
        assert_eq!(effective_poll_secs(10), 15);
        assert_eq!(effective_poll_secs(90), 95);
        assert_eq!(effective_poll_secs(300), 305);
    }

    #[tokio::test]
    async fn scheduled_sync_replaces_saved_catalog_after_outage() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let state = AppState::for_tests(cfg).unwrap();
        let old = Timestamp::UNIX_EPOCH;
        state
            .pg
            .save_catalog(
                old,
                &[crate::models::magma::VolcanoItem {
                    ga_code: "MER".into(),
                    ga_nama_gapi: "Merapi".into(),
                    ..Default::default()
                }],
            )
            .await
            .unwrap();
        state
            .cache
            .set_backoff_until("v2", Timestamp::now() + Duration::from_secs(300))
            .await
            .unwrap();
        assert!(!run_full_sync(&state, "scheduled").await);
        assert_eq!(state.pg.load_catalog().await.unwrap().unwrap().0, old);
        state.cache.set_backoff_until("v2", old).await.unwrap();
        assert!(run_full_sync(&state, "scheduled").await);
        let (at, rows) = state.pg.load_catalog().await.unwrap().unwrap();
        assert!(at > old);
        assert!(rows.iter().any(|v| v.ga_code == "SMR"));
    }

    #[tokio::test]
    async fn cap_poll_syncs_only_when_cap_updated_is_strictly_newer_in_utc() {
        let (_mock, cfg) = crate::magma::test_mock::spawn_mock_magma().await;
        let state = AppState::for_tests(cfg).expect("AppState::for_tests should succeed");

        poll_cap_and_sync_if_changed(&state).await;

        let first_cap = state
            .last_cap_updated
            .read()
            .await
            .clone()
            .expect("first CAP poll should set watermark");
        let first_sync = *state.last_sync_at.read().await;
        assert!(first_sync.is_some());
        assert!(state.snapshots.read().await.contains_key("merapi"));
        assert!(state.snapshots.read().await.contains_key("semeru"));

        // Repeating the poll with identical feed must skip sync.
        poll_cap_and_sync_if_changed(&state).await;
        assert_eq!(
            state.last_cap_updated.read().await.as_deref(),
            Some(first_cap.as_str())
        );
        assert_eq!(*state.last_sync_at.read().await, first_sync);

        // Equivalent UTC instant formatted with Z offset must not trigger a redundant sync.
        let equiv_utc = first_cap
            .parse::<Timestamp>()
            .expect("mock CAP timestamp should be valid RFC3339")
            .to_string();
        *state.last_cap_updated.write().await = Some(equiv_utc.clone());

        poll_cap_and_sync_if_changed(&state).await;
        assert_eq!(
            state.last_cap_updated.read().await.as_deref(),
            Some(equiv_utc.as_str())
        );
        assert_eq!(*state.last_sync_at.read().await, first_sync);
    }

    #[tokio::test]
    async fn cap_poll_does_not_advance_watermark_when_sync_fails() {
        let mut cfg = AppConfig::default_for_tests();
        cfg.magma_app_id = Some("test-app".to_owned());
        cfg.magma_secret_key = Some("test-secret".to_owned());
        let state = AppState::for_tests(cfg).expect("AppState::for_tests should succeed");

        let previous_watermark = "2026-07-15T08:00:00+07:00".to_owned();
        *state.last_cap_updated.write().await = Some(previous_watermark.clone());

        // Seed cached CAP feed and active v2 backoff so sync fails deterministically without network I/O.
        let newer_feed = vec![CapFeedEntry {
            id: "urn:magma:vona:2026SMR9999".to_owned(),
            title: "Semeru — Volcanic Ash — ORANGE".to_owned(),
            updated: "2026-07-15T12:00:00+07:00".to_owned(),
            link: Some("https://vsi.esdm.go.id/data/api/public/cap/vona/2026SMR9999".to_owned()),
            summary: None,
        }];
        state
            .cache
            .set_json_ex("magma:public:cap:feed", &newer_feed, 600)
            .await
            .expect("seed cached CAP feed");
        state
            .cache
            .set_backoff_until("v2", Timestamp::now() + Duration::from_secs(300))
            .await
            .expect("seed v2 backoff");

        poll_cap_and_sync_if_changed(&state).await;

        assert_eq!(
            state.last_cap_updated.read().await.as_deref(),
            Some(previous_watermark.as_str())
        );
        assert!(state.last_sync_at.read().await.is_none());
        assert!(!run_full_sync(&state, "scheduled").await);
    }

    #[tokio::test]
    async fn spawn_background_poller_skips_immediate_tick_and_aborts_cleanly() {
        let state = AppState::for_tests(AppConfig::default_for_tests())
            .expect("AppState::for_tests should succeed");

        let handle = spawn_background_poller(state.clone());
        tokio::task::yield_now().await;

        assert!(!handle.is_finished());
        assert!(state.last_sync_at.read().await.is_none());

        handle.abort();
        let _ = handle.await;
    }
}
