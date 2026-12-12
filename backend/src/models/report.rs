use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

pub const VOLUNTEER_SOURCE_BADGE: &str = "Laporan Relawan (Belum Terverifikasi PVMBG)";
pub const VERIFIED_SOURCE_BADGE: &str = "Laporan Relawan (Terverifikasi Operator)";

/// Maps a stored report status to its client-facing source badge.
pub fn source_badge_for_status(status: &str) -> &'static str {
    if status == "verified" {
        VERIFIED_SOURCE_BADGE
    } else {
        VOLUNTEER_SOURCE_BADGE
    }
}

/// Hazard category for a volunteer field report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ReportCategory {
    #[serde(alias = "Longsor")]
    Longsor,
    #[serde(alias = "Aliran Lahar", alias = "Banjir Lahar")]
    AliranLahar,
    #[serde(alias = "Jembatan Putus")]
    JembatanPutus,
    #[serde(alias = "Pohon Tumbang/Abu Tebal", alias = "Abu Tebal")]
    PohonTumbangAbuTebal,
}

impl ReportCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Longsor => "longsor",
            Self::AliranLahar => "aliran_lahar",
            Self::JembatanPutus => "jembatan_putus",
            Self::PohonTumbangAbuTebal => "pohon_tumbang_abu_tebal",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "longsor" => Self::Longsor,
            "aliran_lahar" | "aliran lahar" | "banjir lahar" => Self::AliranLahar,
            "jembatan_putus" | "jembatan putus" => Self::JembatanPutus,
            "pohon_tumbang_abu_tebal" | "pohon tumbang/abu tebal" | "abu tebal" => {
                Self::PohonTumbangAbuTebal
            }
            _ => Self::Longsor,
        }
    }
}

/// Request payload to submit an unverified volunteer field report.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateReportRequest {
    /// Client-generated idempotency key (max 128 characters, no control characters).
    #[schema(example = "report-merapi-001")]
    pub local_id: String,
    /// Target volcanic region identifier (for example, `merapi` or `semeru`).
    #[schema(example = "merapi")]
    pub region_id: String,
    /// Latitude in decimal degrees within the Indonesia bounding box (CF-10).
    #[schema(example = -7.6142)]
    pub lat: f64,
    /// Longitude in decimal degrees within the Indonesia bounding box (CF-10).
    #[schema(example = 110.4218)]
    pub lng: f64,
    /// Reported field hazard category.
    pub category: ReportCategory,
    /// Optional short field observation note (max 500 characters).
    #[serde(default)]
    #[schema(example = "Bridge blocked by landslide debris")]
    pub note: String,
    /// UTC timestamp when the volunteer captured the observation.
    #[schema(example = "2026-12-10T08:30:00Z")]
    #[schema(value_type = String, format = DateTime)]
    pub reported_at: Timestamp,
}

/// Response returned after accepting or deduplicating a volunteer report.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreateReportResponse {
    pub accepted: bool,
    pub report_id: Uuid,
    pub status: String,
}

/// Stored volunteer field report returned by report listing endpoints.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VolunteerReport {
    pub report_id: Uuid,
    pub local_id: String,
    pub region_id: String,
    pub lat: f64,
    pub lng: f64,
    pub category: ReportCategory,
    pub note: String,
    pub status: String,
    pub source_badge: String,
    #[schema(value_type = String, format = DateTime)]
    pub reported_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_category_roundtrip_and_aliases() {
        let cases = [
            (ReportCategory::Longsor, "\"longsor\"", "\"Longsor\""),
            (
                ReportCategory::AliranLahar,
                "\"aliran_lahar\"",
                "\"Banjir Lahar\"",
            ),
            (
                ReportCategory::JembatanPutus,
                "\"jembatan_putus\"",
                "\"Jembatan Putus\"",
            ),
            (
                ReportCategory::PohonTumbangAbuTebal,
                "\"pohon_tumbang_abu_tebal\"",
                "\"Abu Tebal\"",
            ),
        ];

        for (variant, canonical_json, alias_json) in cases {
            let serialized = serde_json::to_string(&variant).unwrap();
            assert_eq!(serialized, canonical_json);

            let from_alias: ReportCategory = serde_json::from_str(alias_json).unwrap();
            assert_eq!(from_alias, variant);

            assert_eq!(ReportCategory::from_db_str(variant.as_str()), variant);
        }
    }
}
