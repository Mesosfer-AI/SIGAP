use std::fmt;

use chrono::{DateTime, Utc};
use serde::de::{self, Deserializer, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

// MAGMA VAR payloads may send `rekomendasi` as a newline-delimited string, an array of strings, or null.
pub fn deserialize_string_or_vec<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct StringOrVecVisitor;

    impl<'de> Visitor<'de> for StringOrVecVisitor {
        type Value = Vec<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a string, an array of strings, or null")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Vec::new())
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(Vec::new())
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            Ok(value
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect())
        }

        fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
        where
            A: SeqAccess<'de>,
        {
            let mut items = Vec::new();
            while let Some(entry) = seq.next_element::<Option<String>>()? {
                if let Some(text) = entry {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        items.push(trimmed.to_owned());
                    }
                }
            }
            Ok(items)
        }
    }

    deserializer.deserialize_any(StringOrVecVisitor)
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LoginResponse {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub token: String,
    #[serde(rename = "type", deserialize_with = "deserialize_null_default")]
    pub token_type: String,
    pub days_remaining: Option<i64>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub expired_at: String,
}

impl fmt::Debug for LoginResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginResponse")
            .field("token", &"[REDACTED]")
            .field("token_type", &self.token_type)
            .field("days_remaining", &self.days_remaining)
            .field("expired_at", &self.expired_at)
            .finish()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredToken {
    pub app_id: String,
    pub token: String,
    pub token_type: String,
    pub expired_at: DateTime<Utc>,
    #[serde(default)]
    pub backoff_until: Option<DateTime<Utc>>,
}

impl fmt::Debug for StoredToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoredToken")
            .field("app_id", &self.app_id)
            .field("token", &"[REDACTED]")
            .field("token_type", &self.token_type)
            .field("expired_at", &self.expired_at)
            .field("backoff_until", &self.backoff_until)
            .finish()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VolcanoItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ga_code: String,
    pub smithsonian_id: Option<i64>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ga_nama_gapi: String,
    pub ga_kab_gapi: Option<String>,
    pub ga_prov_gapi: Option<String>,
    pub ga_elev_gapi: Option<f64>,
    pub ga_lon_gapi: Option<f64>,
    pub ga_lat_gapi: Option<f64>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub ga_status: i32,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub has_vona: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VarCoordinates {
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VarVolcano {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub code: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub nama: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub status: i32,
    pub koordinat: Option<VarCoordinates>,
    pub elevation: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VarClimatology {
    pub deskripsi: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VarReport {
    pub noticenumber: Option<String>,
    pub tanggal: Option<String>,
    pub klimatologi: Option<VarClimatology>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub rekomendasi: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VarItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub gunung_api: VarVolcano,
    pub laporan_terakhir: Option<VarReport>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VenItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub code_ga: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub nama_gunung_api: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub elevation: Option<f64>,
    pub tingkat_aktivitas: Option<String>,
    pub rekomendasi: Option<String>,
    pub iso_datetime: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VonaVolcanoInfo {
    pub code: Option<String>,
    pub name: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub elevation: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VonaItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub uuid: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub noticenumber: String,
    pub issued_utc: Option<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub code_id: String,
    pub smithsonian_id: Option<i64>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub volcano: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub cu_code: String,
    pub prev_code: Option<String>,
    // CF-02: upstream JSON populates `vch_asl` with height above summit and `vch_summit` with `elevation - height`;
    // cross-check with CAP `ash_height_m` or `description` before trusting raw numbers.
    pub vch_summit: Option<f64>,
    pub vch_asl: Option<f64>,
    pub vch_other: Option<String>,
    pub description: Option<String>,
    pub volcano_information: Option<VonaVolcanoInfo>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroundMovementItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub judul: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub iso_datetime: Option<String>,
    pub provinsi: Option<String>,
    pub kabupaten_kota: Option<String>,
    pub kecamatan: Option<String>,
    pub deskripsi: Option<String>,
    // CF-06: list/filter responses may truncate text to 300 chars and return null during ongoing field review.
    pub kerentanan: Option<String>,
    pub rekomendasi: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualCameraItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub volcano_code: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub volcano_name: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub station: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub sensor: String,
    pub captured_at: Option<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub urls: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PressVolcanoRef {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub code: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PressReleaseItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub route: String,
    pub letter_number: Option<String>,
    pub date: Option<String>,
    pub author: Option<String>,
    pub volcano: Option<PressVolcanoRef>,
    pub thumbnail: Option<String>,
    pub detail_url: Option<String>,
    pub content: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct AreaItem {
    #[serde(deserialize_with = "deserialize_null_default")]
    #[schema(required = true)]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    #[schema(required = true)]
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct VolcanoKrb {
    pub namobj: Option<String>,
    pub indga: Option<i32>,
    pub remark: Option<String>,
}

// CF-04: provisional modeling overlay (`indga: 0`); display `remark` verbatim and never label as official KRB.
#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct VolcanoAdvisory {
    pub namobj: Option<String>,
    pub indga: Option<i32>,
    pub remark: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, ToSchema)]
#[serde(default)]
pub struct GroundMovementZone {
    pub unsur: Option<String>,
    pub keterangan: Option<String>,
    pub wilayah: Option<String>,
    pub zona: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MyLocationData {
    pub provinsi: Option<String>,
    pub kab_kota: Option<String>,
    pub volcano: Option<VolcanoKrb>,
    pub volcano_advisory: Option<VolcanoAdvisory>,
    pub ground_movement: Option<GroundMovementZone>,
    pub earthquake: Option<serde_json::Value>,
    pub tsunami: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CapFeedEntry {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub id: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub title: String,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub updated: String,
    pub link: Option<String>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CapCircle {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub lat: f64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub lng: f64,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub radius_km: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CapAlertDetail {
    #[serde(deserialize_with = "deserialize_null_default")]
    pub identifier: String,
    pub sent: Option<String>,
    pub expires: Option<String>,
    pub event: Option<String>,
    pub severity: Option<String>,
    pub headline: Option<String>,
    pub description: Option<String>,
    pub instruction: Option<String>,
    pub ash_height_m: Option<f64>,
    pub aviation_color_code: Option<String>,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub circles: Vec<CapCircle>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rekomendasi_deserializes_from_multiline_string() {
        let json = r#"{
            "noticenumber": "202612042400",
            "tanggal": "2026-12-04",
            "rekomendasi": "1. Stay outside 3 km radius.\n\n  2. Wear a mask.  \r\n   \n3. Monitor PVMBG updates."
        }"#;

        let report: VarReport = serde_json::from_str(json).expect("valid VarReport");
        assert_eq!(
            report.rekomendasi,
            vec![
                "1. Stay outside 3 km radius.",
                "2. Wear a mask.",
                "3. Monitor PVMBG updates.",
            ]
        );
    }

    #[test]
    fn rekomendasi_deserializes_from_array_and_skips_empty_or_null() {
        let json = r#"{
            "rekomendasi": ["  First item  ", "", "   ", null, "Second item"]
        }"#;

        let report: VarReport = serde_json::from_str(json).expect("valid VarReport");
        assert_eq!(report.rekomendasi, vec!["First item", "Second item"]);
    }

    #[test]
    fn rekomendasi_deserializes_from_null_or_missing() {
        let with_null: VarReport =
            serde_json::from_str(r#"{"rekomendasi": null}"#).expect("null rekomendasi");
        assert!(with_null.rekomendasi.is_empty());

        let missing: VarReport = serde_json::from_str(r#"{}"#).expect("missing rekomendasi");
        assert!(missing.rekomendasi.is_empty());

        let blank: VarReport =
            serde_json::from_str(r#"{"rekomendasi": "  \n\r\n  "}"#).expect("blank rekomendasi");
        assert!(blank.rekomendasi.is_empty());
    }

    #[test]
    fn login_response_and_stored_token_round_trip() {
        let raw = r#"{
            "token": "issued_token",
            "type": "Bearer",
            "days_remaining": 624,
            "expired_at": "2028-04-09 00:00:00"
        }"#;

        let login: LoginResponse = serde_json::from_str(raw).expect("valid LoginResponse");
        assert_eq!(login.token, "issued_token");
        assert_eq!(login.token_type, "Bearer");
        assert_eq!(login.days_remaining, Some(624));
        assert_eq!(login.expired_at, "2028-04-09 00:00:00");

        let token_json = r#"{
            "app_id": "sigap-rute",
            "token": "issued_token",
            "token_type": "Bearer",
            "expired_at": "2028-04-09T00:00:00Z"
        }"#;
        let stored: StoredToken = serde_json::from_str(token_json).expect("valid StoredToken");
        assert_eq!(stored.app_id, "sigap-rute");
        assert_eq!(stored.backoff_until, None);

        let login_debug = format!("{login:?}");
        assert!(!login_debug.contains("issued_token"));
        assert!(login_debug.contains("[REDACTED]"));

        let stored_debug = format!("{stored:?}");
        assert!(!stored_debug.contains("issued_token"));
        assert!(stored_debug.contains("[REDACTED]"));
    }

    #[test]
    fn volcano_and_var_payloads_tolerate_nulls_and_extra_fields() {
        let volcano_json = r#"{
            "ga_code": "AGU",
            "smithsonian_id": 264020,
            "ga_nama_gapi": "Agung",
            "ga_kab_gapi": null,
            "ga_prov_gapi": "Bali",
            "ga_elev_gapi": 3142,
            "ga_lon_gapi": 115.508,
            "ga_lat_gapi": -8.342,
            "ga_status": 1,
            "has_vona": false,
            "since": { "date": "2026-07-14", "timezone_type": 8 }
        }"#;

        let volcano: VolcanoItem = serde_json::from_str(volcano_json).expect("valid VolcanoItem");
        assert_eq!(volcano.ga_code, "AGU");
        assert_eq!(volcano.ga_kab_gapi, None);
        assert_eq!(volcano.ga_elev_gapi, Some(3142.0));
        assert_eq!(volcano.ga_status, 1);
        assert!(!volcano.has_vona);

        let var_json = r#"{
            "gunung_api": {
                "code": "LEW",
                "nama": "Ili Lewotolok",
                "status": 2,
                "koordinat": { "latitude": -8.272, "longitude": 123.505 },
                "elevation": 1423.0
            },
            "laporan_terakhir": {
                "noticenumber": "202612042400",
                "tanggal": "2026-12-04",
                "klimatologi": { "deskripsi": "Angin lemah ke barat. Suhu 25.0-31.0&deg;C." },
                "rekomendasi": "1. Radius 2 km.\n\n2. Waspada guguran."
            }
        }"#;

        let var: VarItem = serde_json::from_str(var_json).expect("valid VarItem");
        assert_eq!(var.gunung_api.code, "LEW");
        let report = var.laporan_terakhir.expect("present report");
        assert_eq!(report.rekomendasi.len(), 2);
        assert!(
            report
                .klimatologi
                .and_then(|k| k.deskripsi)
                .unwrap_or_default()
                .contains("&deg;C")
        );
    }

    #[test]
    fn vona_ground_movement_visual_and_my_location_handle_real_nulls() {
        let vona_json = r#"{
            "uuid": "0f1ce343-6e7d-4901-a279-15d81659b6ea",
            "noticenumber": "2026SMR2280",
            "issued_utc": "2026-12-05T05:39:00Z",
            "code_id": "SMR",
            "smithsonian_id": 263300,
            "volcano": "Semeru",
            "cu_code": "ORANGE",
            "prev_code": null,
            "vch_summit": 2876.0,
            "vch_asl": 800,
            "vch_other": "",
            "description": "Best estimate of ash-cloud top is around 4476 M above sea level or 800 M above summit.",
            "volcano_information": {
                "code": "SMR",
                "name": "Semeru",
                "latitude": -8.108,
                "longitude": 112.92,
                "elevation": 3676.0
            }
        }"#;
        let vona: VonaItem = serde_json::from_str(vona_json).expect("valid VonaItem");
        assert_eq!(vona.vch_summit, Some(2876.0));
        assert_eq!(vona.vch_asl, Some(800.0));
        assert_eq!(vona.prev_code, None);

        let gm_json = r#"{
            "id": "fa0de4c1-f277-4a9f-9d0f-722688429466",
            "judul": "Laporan Penyelidikan Gerakan Tanah di Kecamatan Talaga",
            "latitude": -7.016005,
            "longitude": 108.281668,
            "iso_datetime": "2026-04-18T03:09:00+07:00",
            "provinsi": "JAWA BARAT",
            "kabupaten_kota": "KABUPATEN MAJALENGKA",
            "kecamatan": "TALAGA",
            "deskripsi": "Ringkasan laporan...",
            "kerentanan": null,
            "rekomendasi": null
        }"#;
        let gm: GroundMovementItem =
            serde_json::from_str(gm_json).expect("valid GroundMovementItem");
        assert_eq!(gm.kerentanan, None);
        assert_eq!(gm.rekomendasi, None);

        let visual_json = r#"{
            "id": "AMB:PAMB:CCTV:0",
            "volcano_code": "AMB",
            "volcano_name": "Ambang",
            "station": "PAMB",
            "sensor": "CCTV",
            "captured_at": null,
            "urls": null
        }"#;
        let cam: VisualCameraItem =
            serde_json::from_str(visual_json).expect("valid VisualCameraItem");
        assert_eq!(cam.captured_at, None);
        assert!(cam.urls.is_empty());

        let loc_json = r#"{
            "provinsi": "JAWA TENGAH",
            "kab_kota": "MAGELANG",
            "volcano": { "namobj": "MERAPI", "indga": 3, "remark": "KRB III" },
            "volcano_advisory": { "namobj": "Pemodelan Lahar", "indga": 0, "remark": "Provisional survey ongoing" },
            "ground_movement": { "unsur": "Tinggi", "keterangan": "Zona tinggi", "wilayah": "Jawa Tengah", "zona": "004" },
            "earthquake": { "kelas": "Rendah" },
            "tsunami": null
        }"#;
        let loc: MyLocationData = serde_json::from_str(loc_json).expect("valid MyLocationData");
        assert_eq!(loc.volcano.as_ref().and_then(|v| v.indga), Some(3));
        assert_eq!(loc.volcano_advisory.as_ref().and_then(|v| v.indga), Some(0));
        assert!(loc.earthquake.is_some());
        assert!(loc.tsunami.is_none());
    }
}
