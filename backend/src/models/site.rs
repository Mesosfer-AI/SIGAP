use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SiteProposal {
    pub id: Uuid,
    pub region_id: String,
    pub name: String,
    pub lat: f64,
    pub lng: f64,
    pub capacity: Option<i32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EvacuationSite {
    #[serde(flatten)]
    pub proposal: SiteProposal,
    pub status: String,
    pub valid_until: Option<DateTime<Utc>>,
}
