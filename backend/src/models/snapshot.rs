use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::models::magma::{GroundMovementZone, MyLocationData, VolcanoAdvisory, VolcanoKrb};

pub const PROVISIONAL_ADVISORY_LABEL_WARNING: &str =
    "Provisional modeling only; NOT an official KRB level";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HazardType {
    VolcanoExclusionRadius,
    VolcanoSectorHazard,
    VonaAshPlume,
    GroundMovement,
    GroundMovementRelocationInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RoutingAction {
    HardBlock,
    SoftPenalty,
    InfoOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VolcanoSummary {
    pub ga_code: String,
    pub smithsonian_id: Option<i64>,
    pub name: String,
    /// PVMBG activity level (1–4), or 0 if no level is available.
    pub status_level: i32,
    pub status_label: String,
    pub vona_color: Option<String>,
    /// Identifier of the notice supplying the aviation color, when present.
    pub vona_notice_id: Option<String>,
    pub last_var_noticenumber: Option<String>,
    pub official_recommendations: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PressReleaseSummary {
    pub id: String,
    pub title: String,
    pub route: String,
    pub letter_number: Option<String>,
    pub date: Option<String>,
    pub volcano_code: Option<String>,
    pub volcano_name: Option<String>,
    pub detail_url: Option<String>,
    pub sanitized_summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct VisualCameraSummary {
    pub id: String,
    pub volcano_code: String,
    pub volcano_name: String,
    pub station: String,
    pub sensor: String,
    pub captured_at: Option<String>,
    pub status_label: String,
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
pub struct AdvisoriesAndPress {
    pub press_releases: Vec<PressReleaseSummary>,
    pub visual_cameras: Vec<VisualCameraSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UnifiedHazardSnapshot {
    pub snapshot_id: String,
    pub region_id: String,
    #[schema(value_type = String, format = DateTime)]
    pub generated_at: Timestamp,
    pub source: String,
    #[serde(default)]
    pub uses_reported_inputs: bool,
    pub volcano_summary: VolcanoSummary,
    /// RFC 7946 GeoJSON FeatureCollection of active hazard polygons.
    #[schema(value_type = Object)]
    pub hazard_polygons: serde_json::Value,
    pub advisories_and_press: AdvisoriesAndPress,
}

/// CF-04 provisional volcano modeling advisory notice.
///
/// Kept strictly separate from official KRB hazard zones (`official_krb`).
/// Represents provisional modeling only (`indga: 0`) and is NOT an official KRB level.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ProvisionalAdvisoryNotice {
    /// Provisional modeling overlay name from MAGMA (`namobj`).
    pub name: Option<String>,
    /// Upstream provisional index (always `0`; NOT an official KRB level).
    pub indga: i32,
    /// Verbatim provisional remark from MAGMA; must never be merged into official KRB text.
    pub remark: String,
    /// Always `true`, marking this notice as provisional modeling rather than an official KRB classification.
    pub is_provisional: bool,
    /// Always `true`, indicating clients must display a provisional disclaimer with this notice.
    pub disclaimer_required: bool,
    /// Mandatory warning label stating this overlay is provisional modeling only and NOT an official KRB level.
    pub label_warning: String,
}

impl From<VolcanoAdvisory> for ProvisionalAdvisoryNotice {
    fn from(advisory: VolcanoAdvisory) -> Self {
        Self {
            name: advisory.namobj,
            indga: 0,
            remark: advisory.remark.unwrap_or_default(),
            is_provisional: true,
            disclaimer_required: true,
            label_warning: PROVISIONAL_ADVISORY_LABEL_WARNING.to_owned(),
        }
    }
}

/// Point-in-polygon multi-hazard lookup result for a coordinate.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct LocationCheckResponse {
    pub lat: f64,
    pub lng: f64,
    pub provinsi: Option<String>,
    pub kab_kota: Option<String>,
    /// Official PVMBG KRB zone, kept separate from provisional modeling advisories (CF-04).
    pub official_krb: Option<VolcanoKrb>,
    /// CF-04 provisional modeling advisory notice; NOT an official KRB level.
    pub provisional_advisory: Option<ProvisionalAdvisoryNotice>,
    pub ground_movement: Option<GroundMovementZone>,
    #[schema(value_type = Option<Object>)]
    pub earthquake: Option<serde_json::Value>,
    #[schema(value_type = Option<Object>)]
    pub tsunami: Option<serde_json::Value>,
}

impl LocationCheckResponse {
    pub fn from_magma(lat: f64, lng: f64, data: MyLocationData) -> Self {
        Self {
            lat,
            lng,
            provinsi: data.provinsi,
            kab_kota: data.kab_kota,
            official_krb: data.volcano,
            provisional_advisory: data.volcano_advisory.map(ProvisionalAdvisoryNotice::from),
            ground_movement: data.ground_movement,
            earthquake: data.earthquake,
            tsunami: data.tsunami,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cf04_provisional_advisory_never_merges_into_official_krb() {
        let verbatim_remark =
            "Pemodelan Lahar — survei deliniasi akurat masih berlangsung (bukan KRB resmi).";
        let magma_data = MyLocationData {
            provinsi: Some("JAWA TIMUR".to_owned()),
            kab_kota: Some("LUMAJANG".to_owned()),
            volcano: None,
            volcano_advisory: Some(VolcanoAdvisory {
                namobj: Some("Pemodelan Lahar".to_owned()),
                indga: Some(0),
                remark: Some(verbatim_remark.to_owned()),
            }),
            ground_movement: None,
            earthquake: None,
            tsunami: None,
        };

        let response = LocationCheckResponse::from_magma(-8.108, 112.92, magma_data);

        assert_eq!(response.lat, -8.108);
        assert_eq!(response.lng, 112.92);
        assert!(response.official_krb.is_none());

        let advisory = response
            .provisional_advisory
            .expect("provisional advisory must be populated");
        assert_eq!(advisory.name.as_deref(), Some("Pemodelan Lahar"));
        assert_eq!(advisory.indga, 0);
        assert_eq!(advisory.remark, verbatim_remark);
        assert!(advisory.is_provisional);
        assert!(advisory.disclaimer_required);
        assert!(advisory.label_warning.contains("NOT an official KRB level"));
    }

    #[test]
    fn cf04_keeps_official_krb_and_provisional_advisory_separate() {
        let verbatim_remark = "Prakiraan Rombakan: survei deliniasi akurat masih berlangsung.";
        let magma_data = MyLocationData {
            provinsi: Some("JAWA TENGAH".to_owned()),
            kab_kota: Some("MAGELANG".to_owned()),
            volcano: Some(VolcanoKrb {
                namobj: Some("MERAPI".to_owned()),
                indga: Some(3),
                remark: Some("KRB III".to_owned()),
            }),
            volcano_advisory: Some(VolcanoAdvisory {
                namobj: Some("Prakiraan Rombakan".to_owned()),
                indga: Some(0),
                remark: Some(verbatim_remark.to_owned()),
            }),
            ground_movement: Some(GroundMovementZone {
                unsur: Some("Tinggi".to_owned()),
                keterangan: Some("Kerentanan tinggi".to_owned()),
                wilayah: Some("Jawa Tengah".to_owned()),
                zona: Some("004".to_owned()),
            }),
            earthquake: None,
            tsunami: None,
        };

        let response = LocationCheckResponse::from_magma(-7.542, 110.446, magma_data);

        let krb = response
            .official_krb
            .expect("official KRB must remain intact");
        assert_eq!(krb.namobj.as_deref(), Some("MERAPI"));
        assert_eq!(krb.indga, Some(3));
        assert_eq!(krb.remark.as_deref(), Some("KRB III"));

        let advisory = response
            .provisional_advisory
            .expect("provisional advisory must remain separate");
        assert_eq!(advisory.name.as_deref(), Some("Prakiraan Rombakan"));
        assert_eq!(advisory.indga, 0);
        assert_eq!(advisory.remark, verbatim_remark);
        assert!(advisory.is_provisional);
        assert!(advisory.disclaimer_required);
    }

    #[test]
    fn hazard_type_and_routing_action_serialize_screaming_snake_case() {
        assert_eq!(
            serde_json::to_string(&HazardType::VolcanoExclusionRadius).unwrap(),
            "\"VOLCANO_EXCLUSION_RADIUS\""
        );
        assert_eq!(
            serde_json::to_string(&HazardType::GroundMovementRelocationInfo).unwrap(),
            "\"GROUND_MOVEMENT_RELOCATION_INFO\""
        );
        assert_eq!(
            serde_json::to_string(&RoutingAction::HardBlock).unwrap(),
            "\"HARD_BLOCK\""
        );
        assert_eq!(
            serde_json::to_string(&RoutingAction::SoftPenalty).unwrap(),
            "\"SOFT_PENALTY\""
        );
        assert_eq!(
            serde_json::to_string(&RoutingAction::InfoOnly).unwrap(),
            "\"INFO_ONLY\""
        );
    }
}
