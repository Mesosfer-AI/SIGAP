use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    response::IntoResponse,
    routing::{get, post},
};
use http::{
    StatusCode,
    header::{CONTENT_TYPE, HeaderValue},
};
use serde_json::{Value, json};
use tokio::task::JoinHandle;

use crate::config::AppConfig;

pub(crate) const TRANSPARENT_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0x00, 0x02, 0x00,
    0x00, 0x05, 0x00, 0x01, 0x7A, 0x5E, 0xAB, 0x3F, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
    0xAE, 0x42, 0x60, 0x82,
];

pub(crate) struct MockMagmaServer {
    handle: JoinHandle<()>,
}

impl Drop for MockMagmaServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

pub(crate) async fn spawn_mock_magma() -> (MockMagmaServer, AppConfig) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock MAGMA listener");
    let addr = listener.local_addr().expect("mock MAGMA local addr");
    let base_url = format!("http://{addr}");
    let app = mock_router(Arc::new(base_url.clone()));

    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut cfg = AppConfig::default_for_tests();
    cfg.magma_base_url = base_url;
    cfg.magma_app_id = Some("test-app".to_owned());
    cfg.magma_secret_key = Some("test-secret".to_owned());

    (MockMagmaServer { handle }, cfg)
}

fn mock_router(base_url: Arc<String>) -> Router {
    Router::new()
        .route("/api/login/stakeholder", post(login_handler))
        .route("/api/v2/volcano/list", get(volcano_list_handler))
        .route("/api/v2/volcano/var", get(var_list_handler))
        .route("/api/v2/volcano/ven", get(ven_list_handler))
        .route("/api/v2/volcano/vona", get(vona_list_handler))
        .route("/api/v2/ground-movement", get(ground_movement_handler))
        .route("/api/v2/volcano/visual", get(visual_handler))
        .route("/api/v2/press-release", get(press_release_handler))
        .route("/api/v2/area/provinces", get(provinces_handler))
        .route(
            "/api/v2/area/provinces/{province_id}/cities",
            get(cities_handler),
        )
        .route("/api/public/cap/feed", get(cap_feed_handler))
        .route("/api/public/cap/vona/{notice}", get(cap_vona_handler))
        .route("/api/public/cap/ven/{uuid}", get(cap_ven_handler))
        .route(
            "/api/public/geohazard/my-location",
            get(my_location_handler),
        )
        .route("/api/public/geohazard/map-layer/wms", get(wms_handler))
        .with_state(base_url)
}

async fn login_handler() -> (StatusCode, Json<Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "token": "mock-jwt-token",
            "type": "Bearer",
            "days_remaining": 300,
            "expired_at": "2028-04-09 00:00:00"
        })),
    )
}

async fn volcano_list_handler() -> Json<Value> {
    Json(json!([
        {
            "ga_code": "MER",
            "smithsonian_id": 263250,
            "ga_nama_gapi": "Merapi",
            "ga_kab_gapi": "Boyolali",
            "ga_prov_gapi": "Daerah Istimewa Yogyakarta dan Jawa Tengah",
            "ga_elev_gapi": 2968.0,
            "ga_lon_gapi": 110.442,
            "ga_lat_gapi": -7.542,
            "ga_status": 3,
            "has_vona": false
        },
        {
            "ga_code": "SMR",
            "smithsonian_id": 263300,
            "ga_nama_gapi": "Semeru",
            "ga_kab_gapi": "Malang, Lumajang, Probolinggo, Pasuruan",
            "ga_prov_gapi": "Jawa Timur",
            "ga_elev_gapi": 3676.0,
            "ga_lon_gapi": 112.92,
            "ga_lat_gapi": -8.108,
            "ga_status": 3,
            "has_vona": true
        }
    ]))
}

async fn var_list_handler() -> Json<Value> {
    Json(json!({
        "data": [
            {
                "gunung_api": {
                    "code": "MER",
                    "nama": "Merapi",
                    "status": 3,
                    "koordinat": {
                        "latitude": -7.542,
                        "longitude": 110.442
                    },
                    "elevation": 2968.0
                },
                "laporan_terakhir": {
                    "noticenumber": "202612050600",
                    "tanggal": "2026-12-05",
                    "klimatologi": {
                        "deskripsi": "Cuaca cerah hingga berawan, angin tenang ke arah timur. Suhu udara sekitar 23.9-27.4&deg;C."
                    },
                    "rekomendasi": [
                        "1. Potensi bahaya saat ini berupa guguran lava dan awanpanas pada sektor selatan-barat daya meliputi Sungai Boyong sejauh maksimal 5 km, Sungai Bedog, Krasak, Bebeng sejauh maksimal 7 km. Pada sektor tenggara meliputi Sungai Woro sejauh maksimal 3 km dan Sungai Gendol 5 km. Sedangkan lontaran material vulkanik bila terjadi letusan eksplosif dapat menjangkau radius 3 km dari puncak.",
                        "2. Masyarakat agar tidak melakukan kegiatan apapun di daerah potensi bahaya.",
                        "3. Masyarakat agar mewaspadai bahaya lahar dan awanpanas guguran terutama saat terjadi hujan di seputar Gunung Merapi."
                    ]
                }
            },
            {
                "gunung_api": {
                    "code": "SMR",
                    "nama": "Semeru",
                    "status": 3,
                    "koordinat": {
                        "latitude": -8.108,
                        "longitude": 112.92
                    },
                    "elevation": 3676.0
                },
                "laporan_terakhir": {
                    "noticenumber": "202612050600",
                    "tanggal": "2026-12-05",
                    "klimatologi": {
                        "deskripsi": "Cuaca cerah hingga berawan, angin lemah ke arah selatan dan barat daya. Suhu udara sekitar 22.0-28.0&deg;C."
                    },
                    "rekomendasi": [
                        "1. Tidak melakukan aktivitas apapun di sektor tenggara di sepanjang Besuk Kobokan, sejauh 13 km dari puncak (pusat erupsi). Di luar jarak tersebut, masyarakat tidak melakukan aktivitas pada jarak 500 meter dari tepi sungai di sepanjang Besuk Kobokan karena berpotensi terlanda perluasan awan panas hingga jarak 17 km dari puncak dan aliran lahar.",
                        "2. Tidak beraktivitas dalam radius 5 Km dari kawah/puncak Gunung Api Semeru karena rawan terhadap bahaya lontaran batu (pijar)."
                    ]
                }
            }
        ]
    }))
}

async fn ven_list_handler() -> Json<Value> {
    Json(json!({
        "data": [
            {
                "id": "1ab9e0cb-575f-490c-b082-2aa1954d4554",
                "code_ga": "SMR",
                "nama_gunung_api": "Semeru",
                "latitude": -8.108,
                "longitude": 112.92,
                "elevation": 3676.0,
                "tingkat_aktivitas": "Level III (Siaga)",
                "rekomendasi": "1. Tidak melakukan aktivitas apapun di sektor tenggara di sepanjang Besuk Kobokan, sejauh 13 km dari puncak (pusat erupsi), serta perluasan awan panas hingga jarak 17 km dari puncak. 2. Tidak beraktivitas dalam radius 5 km dari kawah/puncak Gunung Api Semeru.",
                "iso_datetime": "2026-12-05T05:39:00Z"
            }
        ],
        "links": {},
        "meta": {
            "current_page": 1,
            "last_page": 1,
            "per_page": 15,
            "total": 1
        }
    }))
}

// Preserves the CF-02 upstream VONA inversion (`vch_summit` = elevation - height, `vch_asl` = height).
async fn vona_list_handler() -> Json<Value> {
    Json(json!({
        "data": [
            {
                "uuid": "5933b9be-e715-40af-bf28-88d474ad7d0e",
                "noticenumber": "2026SMR2280",
                "issued_utc": "2026-12-05T01:59:00Z",
                "code_id": "SMR",
                "smithsonian_id": 263300,
                "volcano": "Semeru",
                "cu_code": "ORANGE",
                "prev_code": "ORANGE",
                "vch_summit": 2876.0,
                "vch_asl": 800.0,
                "vch_other": "Ash cloud moving to south.",
                "description": "Eruption with volcanic ash cloud at 0159 UTC (0859 local). Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. Ash cloud moving to south.",
                "volcano_information": {
                    "code": "SMR",
                    "name": "Semeru",
                    "latitude": -8.108,
                    "longitude": 112.92,
                    "elevation": 3676.0
                }
            }
        ]
    }))
}

async fn ground_movement_handler() -> Json<Value> {
    Json(json!({
        "data": [
            {
                "id": "fa0de4c1-f277-4a9f-9d0f-722688429466",
                "judul": "Laporan Tanggapan Kejadian Gerakan Tanah di Lereng Barat Daya Merapi",
                "latitude": -7.585,
                "longitude": 110.398,
                "iso_datetime": "2026-12-04T08:15:00+07:00",
                "provinsi": "JAWA TENGAH",
                "kabupaten_kota": "KABUPATEN MAGELANG",
                "kecamatan": "SRUMBUNG",
                "deskripsi": "Kejadian longsor menutup sebagian akses jalan evakuasi lokal pasca hujan intensitas tinggi.",
                "kerentanan": "Tinggi",
                "rekomendasi": "Hindari melintasi ruas jalan terdampak longsor dan gunakan jalur evakuasi alternatif."
            },
            {
                "id": "65e862d6-9f63-4bca-9e76-f2088a01c3dc",
                "judul": "Laporan Pemeriksaan Lahan Relokasi di Kabupaten Lumajang",
                "latitude": -8.165,
                "longitude": 113.08,
                "iso_datetime": "2026-11-25T12:21:00+07:00",
                "provinsi": "JAWA TIMUR",
                "kabupaten_kota": "KABUPATEN LUMAJANG",
                "kecamatan": "CANDIPURO",
                "deskripsi": "Pemeriksaan kelayakan calon lahan relokasi hunian tetap oleh tim lapangan PVMBG.",
                "kerentanan": null,
                "rekomendasi": null
            }
        ]
    }))
}

async fn visual_handler(Query(params): Query<HashMap<String, String>>) -> Json<Value> {
    let cameras = vec![json!({
        "id": "SMR:PSMR:CCTV:0",
        "volcano_code": "SMR",
        "volcano_name": "Semeru",
        "station": "PSMR",
        "sensor": "CCTV",
        "captured_at": "2026-12-05T05:30:00Z",
        "urls": [
            "https://vsi.esdm.go.id/outpost-hub/visual-images/render/semeru-sample.jpg"
        ]
    })];

    let filter = params
        .get("volcano_code")
        .map(String::as_str)
        .map(str::trim)
        .filter(|code| !code.is_empty());

    let filtered: Vec<Value> = match filter {
        Some(code) => cameras
            .into_iter()
            .filter(|cam| {
                cam.get("volcano_code")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.eq_ignore_ascii_case(code))
            })
            .collect(),
        None => cameras,
    };

    let total = filtered.len();
    Json(json!({
        "success": true,
        "data": {
            "total": total,
            "offset": 0,
            "limit": 20,
            "data": filtered
        }
    }))
}

async fn press_release_handler() -> Json<Value> {
    Json(json!({
        "data": [
            {
                "id": "38479f1c-a8ca-4716-9b48-42881c558061",
                "title": "PERKEMBANGAN AKTIVITAS GUNUNG API MERAPI DAN SEMERU",
                "route": "perkembangan-aktivitas-gunung-api-merapi-dan-semeru",
                "letter_number": "1159.Lap/GL.03/BGL/2026",
                "date": "2026-12-05T06:00:00Z",
                "author": "PVMBG",
                "volcano": {
                    "code": "MER",
                    "name": "Merapi"
                },
                "thumbnail": null,
                "detail_url": "https://vsi.esdm.go.id/press-release/perkembangan-aktivitas-gunung-api-merapi-dan-semeru",
                "content": "<p class=\"MsoNormal\">&emsp;Masyarakat diharapkan selalu mengikuti rekomendasi resmi &ndash; <strong>Badan Geologi/PVMBG</strong>.</p>"
            }
        ]
    }))
}

async fn provinces_handler() -> Json<Value> {
    Json(json!({
        "data": [
            { "id": "33", "name": "JAWA TENGAH" },
            { "id": "34", "name": "DI YOGYAKARTA" },
            { "id": "35", "name": "JAWA TIMUR" }
        ]
    }))
}

async fn cities_handler(Path(_province_id): Path<String>) -> Json<Value> {
    Json(json!({
        "data": [
            { "id": "3308", "name": "KABUPATEN MAGELANG" },
            { "id": "3404", "name": "KABUPATEN SLEMAN" },
            { "id": "3508", "name": "KABUPATEN LUMAJANG" }
        ]
    }))
}

async fn cap_feed_handler(State(base_url): State<Arc<String>>) -> impl IntoResponse {
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <id>urn:magma:cap:feed</id>
  <title>MAGMA Indonesia - Volcano Alerts (CAP)</title>
  <updated>2026-12-05T08:59:00+07:00</updated>
  <entry>
    <id>urn:magma:vona:2026SMR2280</id>
    <title>Semeru - Volcanic Ash - ORANGE</title>
    <updated>2026-12-05T08:59:00+07:00</updated>
    <link rel="alternate" type="application/xml" href="{base_url}/api/public/cap/vona/2026SMR2280"/>
    <summary>Volcanic ash cloud estimated at 800 m above summit moving south.</summary>
  </entry>
</feed>"#
    );
    (
        StatusCode::OK,
        [(
            CONTENT_TYPE,
            HeaderValue::from_static("application/atom+xml; charset=utf-8"),
        )],
        xml,
    )
}

async fn cap_vona_handler(Path(notice): Path<String>) -> impl IntoResponse {
    if notice != "2026SMR2280" {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }

    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>2026SMR2280</identifier>
  <sender>magma.esdm.go.id</sender>
  <sent>2026-12-05T08:59:00+07:00</sent>
  <status>Actual</status>
  <msgType>Alert</msgType>
  <scope>Public</scope>
  <info>
    <language>en-US</language>
    <category>Geo</category>
    <event>Volcanic Ash</event>
    <severity>Severe</severity>
    <expires>2026-12-05T14:59:00+07:00</expires>
    <headline>Semeru - Volcanic Ash - ORANGE</headline>
    <description>Best estimate of ash-cloud top is around 4476 M above sea level or 800 M above summit. Ash cloud moving to south.</description>
    <parameter>
      <valueName>aviation_color_code</valueName>
      <value>ORANGE</value>
    </parameter>
    <parameter>
      <valueName>ash_height_m</valueName>
      <value>800</value>
    </parameter>
    <area>
      <areaDesc>Semeru (Lumajang, Malang, Jawa Timur)</areaDesc>
      <circle>-8.108,112.92 10</circle>
    </area>
  </info>
</alert>"#;

    (
        StatusCode::OK,
        [(
            CONTENT_TYPE,
            HeaderValue::from_static("application/xml; charset=utf-8"),
        )],
        xml,
    )
        .into_response()
}

async fn cap_ven_handler(Path(uuid): Path<String>) -> impl IntoResponse {
    if uuid != "1ab9e0cb-575f-490c-b082-2aa1954d4554" {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }

    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<alert xmlns="urn:oasis:names:tc:emergency:cap:1.2">
  <identifier>1ab9e0cb-575f-490c-b082-2aa1954d4554</identifier>
  <sender>magma.esdm.go.id</sender>
  <sent>2026-12-05T12:39:00+07:00</sent>
  <status>Actual</status>
  <msgType>Alert</msgType>
  <scope>Public</scope>
  <info>
    <language>id-ID</language>
    <category>Geo</category>
    <event>Volcanic Eruption</event>
    <severity>Severe</severity>
    <expires>2026-12-05T18:39:00+07:00</expires>
    <headline>Semeru - Volcanic Eruption - Level III (Siaga)</headline>
    <description>Eruption observed at Semeru volcano.</description>
    <instruction>Tidak beraktivitas dalam radius 5 km dari puncak Gunung Api Semeru.</instruction>
    <area>
      <areaDesc>Semeru (Lumajang, Malang, Jawa Timur)</areaDesc>
      <circle>-8.108,112.92 5.0</circle>
    </area>
  </info>
</alert>"#;

    (
        StatusCode::OK,
        [(
            CONTENT_TYPE,
            HeaderValue::from_static("application/xml; charset=utf-8"),
        )],
        xml,
    )
        .into_response()
}

async fn my_location_handler() -> Json<Value> {
    Json(json!({
        "data": {
            "provinsi": "JAWA TENGAH",
            "kab_kota": "MAGELANG",
            "volcano": {
                "namobj": "MERAPI",
                "indga": 3,
                "remark": "KRB III"
            },
            "volcano_advisory": {
                "namobj": "Pemodelan Lahar Merapi",
                "indga": 0,
                "remark": "Pemodelan lahar provisional; survei deliniasi akurat masih berlangsung."
            },
            "ground_movement": {
                "unsur": "Tinggi",
                "keterangan": "Kerentanan tinggi",
                "wilayah": "Jawa Tengah",
                "zona": "004"
            }
        }
    }))
}

async fn wms_handler() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(CONTENT_TYPE, HeaderValue::from_static("image/png"))],
        TRANSPARENT_1X1_PNG,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::magma::cap::{parse_cap_alert, parse_cap_feed};
    use crate::magma::normalizer::{
        parse_areas, parse_ground_movements, parse_my_location, parse_press_releases,
        parse_var_list, parse_ven_list, parse_visual_cameras, parse_volcano_list, parse_vona_list,
    };
    use crate::models::magma::LoginResponse;

    #[tokio::test]
    async fn mock_server_serves_all_15_endpoints_matching_real_deserializers() {
        let (_server, cfg) = spawn_mock_magma().await;
        let base = &cfg.magma_base_url;
        let http = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build test client");

        let login: LoginResponse = http
            .post(format!("{base}/api/login/stakeholder"))
            .send()
            .await
            .expect("login request")
            .json()
            .await
            .expect("login json");
        assert_eq!(login.token, "mock-jwt-token");
        assert_eq!(login.token_type, "Bearer");

        let volcanoes = parse_volcano_list(
            http.get(format!("{base}/api/v2/volcano/list"))
                .send()
                .await
                .expect("volcano list")
                .json()
                .await
                .expect("volcano json"),
        )
        .expect("parse volcanoes");
        assert_eq!(volcanoes.len(), 2);

        let vars = parse_var_list(
            http.get(format!("{base}/api/v2/volcano/var"))
                .send()
                .await
                .expect("var list")
                .json()
                .await
                .expect("var json"),
        )
        .expect("parse vars");
        assert_eq!(vars.len(), 2);

        let vens = parse_ven_list(
            http.get(format!("{base}/api/v2/volcano/ven"))
                .send()
                .await
                .expect("ven list")
                .json()
                .await
                .expect("ven json"),
        )
        .expect("parse vens");
        assert_eq!(vens.len(), 1);
        assert_eq!(vens[0].id, "1ab9e0cb-575f-490c-b082-2aa1954d4554");

        let vonas = parse_vona_list(
            http.get(format!("{base}/api/v2/volcano/vona"))
                .send()
                .await
                .expect("vona list")
                .json()
                .await
                .expect("vona json"),
        )
        .expect("parse vonas");
        assert_eq!(vonas.len(), 1);
        assert_eq!(vonas[0].noticenumber, "2026SMR2280");
        assert_eq!(vonas[0].vch_summit, Some(2876.0));
        assert_eq!(vonas[0].vch_asl, Some(800.0));

        let gms = parse_ground_movements(
            http.get(format!("{base}/api/v2/ground-movement"))
                .send()
                .await
                .expect("ground movements")
                .json()
                .await
                .expect("ground movement json"),
        )
        .expect("parse ground movements");
        assert_eq!(gms.len(), 2);

        let all_cams = parse_visual_cameras(
            http.get(format!("{base}/api/v2/volcano/visual"))
                .send()
                .await
                .expect("all visual cameras")
                .json()
                .await
                .expect("visual json"),
        )
        .expect("parse all visual cameras");
        assert_eq!(all_cams.len(), 1);

        let smr_cams = parse_visual_cameras(
            http.get(format!("{base}/api/v2/volcano/visual?volcano_code=smr"))
                .send()
                .await
                .expect("filtered visual cameras")
                .json()
                .await
                .expect("filtered visual json"),
        )
        .expect("parse filtered visual cameras");
        assert_eq!(smr_cams.len(), 1);

        let none_cams = parse_visual_cameras(
            http.get(format!("{base}/api/v2/volcano/visual?volcano_code=ZZZ"))
                .send()
                .await
                .expect("empty visual cameras")
                .json()
                .await
                .expect("empty visual json"),
        )
        .expect("parse empty visual cameras");
        assert!(none_cams.is_empty());

        let press = parse_press_releases(
            http.get(format!("{base}/api/v2/press-release"))
                .send()
                .await
                .expect("press releases")
                .json()
                .await
                .expect("press json"),
        )
        .expect("parse press releases");
        assert_eq!(press.len(), 1);
        assert!(
            press[0]
                .content
                .as_deref()
                .is_some_and(|c| c.contains("MsoNormal") && c.contains("&emsp;"))
        );

        let provinces = parse_areas(
            http.get(format!("{base}/api/v2/area/provinces"))
                .send()
                .await
                .expect("provinces")
                .json()
                .await
                .expect("provinces json"),
        )
        .expect("parse provinces");
        assert!(!provinces.is_empty());

        let cities = parse_areas(
            http.get(format!("{base}/api/v2/area/provinces/34/cities"))
                .send()
                .await
                .expect("cities")
                .json()
                .await
                .expect("cities json"),
        )
        .expect("parse cities");
        assert!(!cities.is_empty());

        let feed_xml = http
            .get(format!("{base}/api/public/cap/feed"))
            .send()
            .await
            .expect("cap feed")
            .text()
            .await
            .expect("cap feed text");
        let entries = parse_cap_feed(&feed_xml).expect("parse cap feed");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "urn:magma:vona:2026SMR2280");
        assert_eq!(
            entries[0].link.as_deref(),
            Some(format!("{base}/api/public/cap/vona/2026SMR2280").as_str())
        );

        let vona_xml = http
            .get(format!("{base}/api/public/cap/vona/2026SMR2280"))
            .send()
            .await
            .expect("cap vona")
            .text()
            .await
            .expect("cap vona text");
        let cap_vona = parse_cap_alert(&vona_xml).expect("parse cap vona");
        assert_eq!(cap_vona.ash_height_m, Some(800.0));
        assert_eq!(cap_vona.aviation_color_code.as_deref(), Some("ORANGE"));
        assert_eq!(cap_vona.circles.len(), 1);

        let missing_vona = http
            .get(format!("{base}/api/public/cap/vona/UNKNOWN"))
            .send()
            .await
            .expect("missing cap vona");
        assert_eq!(missing_vona.status(), reqwest::StatusCode::NOT_FOUND);

        let ven_xml = http
            .get(format!(
                "{base}/api/public/cap/ven/1ab9e0cb-575f-490c-b082-2aa1954d4554"
            ))
            .send()
            .await
            .expect("cap ven")
            .text()
            .await
            .expect("cap ven text");
        let cap_ven = parse_cap_alert(&ven_xml).expect("parse cap ven");
        assert_eq!(cap_ven.identifier, "1ab9e0cb-575f-490c-b082-2aa1954d4554");

        let missing_ven = http
            .get(format!("{base}/api/public/cap/ven/unknown"))
            .send()
            .await
            .expect("missing cap ven");
        assert_eq!(missing_ven.status(), reqwest::StatusCode::NOT_FOUND);

        let loc = parse_my_location(
            http.get(format!("{base}/api/public/geohazard/my-location"))
                .send()
                .await
                .expect("my-location")
                .json()
                .await
                .expect("my-location json"),
        )
        .expect("parse my-location");
        assert_eq!(loc.provinsi.as_deref(), Some("JAWA TENGAH"));
        assert_eq!(loc.volcano.as_ref().and_then(|v| v.indga), Some(3));
        assert_eq!(loc.volcano_advisory.as_ref().and_then(|v| v.indga), Some(0));

        let wms_resp = http
            .get(format!("{base}/api/public/geohazard/map-layer/wms"))
            .send()
            .await
            .expect("wms tile");
        assert_eq!(wms_resp.status(), reqwest::StatusCode::OK);
        assert_eq!(
            wms_resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        let bytes = wms_resp.bytes().await.expect("wms bytes");
        assert_eq!(bytes.as_ref(), TRANSPARENT_1X1_PNG);
        assert_eq!(bytes.len(), 68);
    }
}
