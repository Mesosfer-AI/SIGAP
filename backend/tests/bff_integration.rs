use axum::{
    Json, Router,
    body::Body,
    extract::Path,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use backend::config::AppConfig;
use backend::core::state::AppState;
use backend::models::magma::AreaItem;
use backend::models::region::{EdgeBlockResponse, RegionDefinition, RegionPackManifest};
use backend::models::report::{
    CreateReportResponse, VERIFIED_SOURCE_BADGE, VOLUNTEER_SOURCE_BADGE, VolunteerReport,
};
use backend::models::snapshot::{LocationCheckResponse, UnifiedHazardSnapshot};
use geojson::FeatureCollection;
use http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::ServiceExt;

const MOCK_APP_ID: &str = "sigap-test-app";
const MOCK_SECRET_KEY: &str = "sigap-test-secret";
const MOCK_BEARER_TOKEN: &str = "mock-magma-bearer-token";
const MOCK_AUTH_HEADER: &str = "Bearer mock-magma-bearer-token";

const TRANSPARENT_1X1_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x60, 0x00, 0x02, 0x00,
    0x00, 0x05, 0x00, 0x01, 0x7A, 0x5E, 0xAB, 0x3F, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
    0xAE, 0x42, 0x60, 0x82,
];

const CAP_FEED_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <id>urn:magma:cap:feed</id>
  <title>MAGMA Indonesia - Volcano Alerts (CAP)</title>
  <updated>2026-12-05T12:39:00+07:00</updated>
  <entry>
    <id>urn:magma:vona:2026SMR2280</id>
    <title>Semeru - Volcanic Ash - ORANGE</title>
    <updated>2026-12-05T08:59:00+07:00</updated>
    <link rel="alternate" type="application/xml" href="https://vsi.esdm.go.id/data/api/public/cap/vona/2026SMR2280"/>
    <summary>Volcanic ash cloud estimated at 800 m above summit moving south.</summary>
  </entry>
  <entry>
    <id>urn:magma:ven:1ab9e0cb-575f-490c-b082-2aa1954d4554</id>
    <title>Semeru - Volcanic Eruption - Level III (Siaga)</title>
    <updated>2026-12-05T12:39:00+07:00</updated>
    <link rel="alternate" type="application/xml" href="https://vsi.esdm.go.id/data/api/public/cap/ven/1ab9e0cb-575f-490c-b082-2aa1954d4554"/>
    <summary>Eruption observed at Semeru volcano.</summary>
  </entry>
</feed>"#;

const CAP_VONA_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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
    <description>Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. Ash cloud moving to south.</description>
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
      <circle>-8.108,112.92 10.0</circle>
    </area>
  </info>
</alert>"#;

const CAP_VEN_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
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

struct MockMagmaServer {
    handle: JoinHandle<()>,
    pack_dir: std::path::PathBuf,
}

impl Drop for MockMagmaServer {
    fn drop(&mut self) {
        self.handle.abort();
        let _ = std::fs::remove_file(self.pack_dir.join("merapi.graph.json"));
        let _ = std::fs::remove_dir(&self.pack_dir);
    }
}

fn require_bearer(headers: &HeaderMap) -> Result<(), StatusCode> {
    let authorized = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == MOCK_AUTH_HEADER);
    if authorized {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

async fn mock_login() -> Json<Value> {
    Json(json!({
        "token": MOCK_BEARER_TOKEN,
        "type": "Bearer",
        "days_remaining": 624,
        "expired_at": "2028-04-09 00:00:00"
    }))
}

async fn mock_volcano_list(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!([
        {
            "ga_code": "MER",
            "smithsonian_id": 263250,
            "ga_nama_gapi": "Merapi",
            "ga_kab_gapi": "Boyolali, Klaten, Magelang, Sleman",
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
        },
        {
            "ga_code": "IBU",
            "ga_nama_gapi": "Ibu",
            "ga_prov_gapi": "Maluku Utara",
            "ga_status": 2,
            "ga_lat_gapi": null,
            "ga_lon_gapi": null
        }
    ])))
}

async fn mock_var_list(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!([
        {
            "gunung_api": {
                "code": "MER",
                "nama": "Merapi",
                "status": 3,
                "koordinat": { "latitude": -7.542, "longitude": 110.442 },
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
                "koordinat": { "latitude": -8.108, "longitude": 112.92 },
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
        },
        {
            "gunung_api": {
                "code": "IBU",
                "nama": "Ibu",
                "status": 2,
                "koordinat": { "latitude": 1.488, "longitude": 127.63 }
            },
            "laporan_terakhir": {
                "tanggal": "2026-12-05",
                "rekomendasi": [
                    "Masyarakat agar tidak beraktivitas di dalam radius 2 km dan perluasan sektoral berjarak 3.5 km ke arah bukaan kawah di bagian utara dari kawah aktif G. Ibu."
                ]
            }
        }
    ])))
}

async fn mock_ven_list(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
        "data": [
            {
                "id": "1ab9e0cb-575f-490c-b082-2aa1954d4554",
                "code_ga": "SMR",
                "nama_gunung_api": "Semeru",
                "latitude": -8.108,
                "longitude": 112.92,
                "elevation": 3676.0,
                "tingkat_aktivitas": "Level III (Siaga)",
                "rekomendasi": "1. Tidak melakukan aktivitas apapun di sektor tenggara di sepanjang Besuk Kobokan, sejauh 13 km dari puncak dan berpotensi perluasan awan panas hingga 17 km dari puncak. 2. Tidak beraktivitas dalam radius 5 km dari kawah/puncak Gunung Api Semeru.",
                "iso_datetime": "2026-12-05T05:39:00Z"
            }
        ],
        "links": {},
        "meta": { "current_page": 1, "last_page": 1, "per_page": 15, "total": 1 }
    })))
}

async fn mock_vona_list(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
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
                "description": "Eruption with volcanic ash cloud at 0159 UTC (0859 local). Best estimate of ash-cloud top is around 14323 FT (4476 M) above sea level or 2560 FT (800 M) above summit. May be higher than what can be observed clearly. Source of height data: ground observer. Ash cloud moving to south.",
                "volcano_information": {
                    "code": "SMR",
                    "name": "Semeru",
                    "latitude": -8.108,
                    "longitude": 112.92,
                    "elevation": 3676.0
                }
            }
        ],
        "links": {},
        "meta": { "current_page": 1, "last_page": 1, "per_page": 15, "total": 1 }
    })))
}

async fn mock_ground_movement(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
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
        ],
        "links": {},
        "meta": { "current_page": 1, "last_page": 1, "per_page": 15, "total": 2 }
    })))
}

async fn mock_visual_cameras(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
        "success": true,
        "data": {
            "total": 1,
            "offset": 0,
            "limit": 20,
            "data": [
                {
                    "id": "SMR:PSMR:CCTV:0",
                    "volcano_code": "SMR",
                    "volcano_name": "Semeru",
                    "station": "PSMR",
                    "sensor": "CCTV",
                    "captured_at": "2026-12-05T05:30:00Z",
                    "urls": [
                        "https://vsi.esdm.go.id/outpost-hub/visual-images/render/semeru-sample.jpg"
                    ]
                }
            ]
        }
    })))
}

async fn mock_press_releases(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
        "data": [
            {
                "id": "38479f1c-a8ca-4716-9b48-42881c558061",
                "title": "PERKEMBANGAN AKTIVITAS GUNUNG API MERAPI DAN SEMERU",
                "route": "perkembangan-aktivitas-gunung-api-merapi-dan-semeru",
                "letter_number": "1159.Lap/GL.03/BGL/2026",
                "date": "2026-12-05T06:00:00Z",
                "author": "PVMBG",
                "volcano": { "code": "MER", "name": "Merapi" },
                "thumbnail": null,
                "detail_url": "https://vsi.esdm.go.id/press-release/perkembangan-aktivitas-gunung-api-merapi-dan-semeru",
                "content": "<p class=\"MsoNormal\">&emsp;Masyarakat diharapkan selalu mengikuti rekomendasi resmi &ndash; <strong>Badan Geologi/PVMBG</strong>.</p>"
            }
        ],
        "links": {},
        "meta": { "current_page": 1, "last_page": 1, "per_page": 20, "total": 1 }
    })))
}

async fn mock_provinces(headers: HeaderMap) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    Ok(Json(json!({
        "data": [
            { "id": "11", "name": "ACEH" },
            { "id": "33", "name": "JAWA TENGAH" },
            { "id": "34", "name": "DI YOGYAKARTA" },
            { "id": "35", "name": "JAWA TIMUR" }
        ]
    })))
}

async fn mock_cities(
    headers: HeaderMap,
    Path(province_id): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    require_bearer(&headers)?;
    let cities = match province_id.as_str() {
        "11" => json!([
            { "id": "1101", "name": "KABUPATEN SIMEULUE" },
            { "id": "1171", "name": "KOTA BANDA ACEH" }
        ]),
        _ => json!([
            { "id": "3308", "name": "KABUPATEN MAGELANG" },
            { "id": "3404", "name": "KABUPATEN SLEMAN" },
            { "id": "3508", "name": "KABUPATEN LUMAJANG" }
        ]),
    };
    Ok(Json(json!({ "data": cities })))
}

async fn mock_cap_feed() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/xml")],
        CAP_FEED_XML,
    )
}

async fn mock_cap_vona(Path(notice): Path<String>) -> Response {
    if notice == "2026SMR2280" {
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/xml")],
            CAP_VONA_XML,
        )
            .into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn mock_cap_ven(Path(uuid): Path<String>) -> Response {
    if uuid == "1ab9e0cb-575f-490c-b082-2aa1954d4554" {
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/xml")],
            CAP_VEN_XML,
        )
            .into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn mock_my_location() -> Json<Value> {
    Json(json!({
        "success": true,
        "data": {
            "provinsi": "JAWA TENGAH",
            "kab_kota": "MAGELANG",
            "volcano": {
                "namobj": "MERAPI",
                "indga": 3,
                "remark": "sering terlanda aliran awan panas, aliran lava, guguran batu pijar, gas beracun, dan lontaran batu pijar"
            },
            "volcano_advisory": {
                "namobj": "Pemodelan Lahar Merapi",
                "indga": 0,
                "remark": "Pemodelan lahar provisional; survei deliniasi akurat masih berlangsung."
            },
            "ground_movement": {
                "unsur": "Tinggi",
                "keterangan": "Daerah yang mempunyai tingkat kerentanan tinggi untuk terkena gerakan tanah.",
                "wilayah": "Jawa Tengah",
                "zona": "004"
            },
            "earthquake": null,
            "tsunami": null
        }
    }))
}

async fn mock_wms() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/png")],
        TRANSPARENT_1X1_PNG,
    )
}

fn mock_magma_router() -> Router {
    Router::new()
        .route("/api/login/stakeholder", post(mock_login))
        .route("/api/v2/volcano/list", get(mock_volcano_list))
        .route("/api/v2/volcano/var", get(mock_var_list))
        .route("/api/v2/volcano/ven", get(mock_ven_list))
        .route("/api/v2/volcano/vona", get(mock_vona_list))
        .route("/api/v2/ground-movement", get(mock_ground_movement))
        .route("/api/v2/volcano/visual", get(mock_visual_cameras))
        .route("/api/v2/press-release", get(mock_press_releases))
        .route("/api/v2/area/provinces", get(mock_provinces))
        .route(
            "/api/v2/area/provinces/{province_id}/cities",
            get(mock_cities),
        )
        .route("/api/public/cap/feed", get(mock_cap_feed))
        .route("/api/public/cap/vona/{notice}", get(mock_cap_vona))
        .route("/api/public/cap/ven/{uuid}", get(mock_cap_ven))
        .route("/api/public/geohazard/my-location", get(mock_my_location))
        .route("/api/public/geohazard/map-layer/wms", get(mock_wms))
}

async fn spawn_mock_magma_server() -> (MockMagmaServer, AppConfig) {
    let app = mock_magma_router();
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock MAGMA listener");
    let addr = listener.local_addr().expect("mock MAGMA listener addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let mut config = AppConfig::default_for_tests();
    config.magma_base_url = format!("http://{addr}");
    config.magma_app_id = Some(MOCK_APP_ID.to_owned());
    config.magma_secret_key = Some(MOCK_SECRET_KEY.to_owned());

    let pack_dir = std::env::temp_dir().join(format!("sigap-live-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&pack_dir).expect("create graph fixture directory");
    std::fs::write(pack_dir.join("merapi.graph.json"), serde_json::to_vec(&json!({
        "region_id": "merapi", "version": "test",
        "nodes": [{"id": 1, "lat": -7.542, "lng": 110.446}, {"id": 2, "lat": -7.624, "lng": 110.427}],
        "edges": [{"id": "test-edge", "from": 1, "to": 2, "length_m": 9300, "speed_mps": 10,
            "coordinates": [[110.446, -7.542], [110.427, -7.624]]}]
    })).unwrap()).expect("write graph fixture");
    config.pack_dir = pack_dir.clone();
    (MockMagmaServer { handle, pack_dir }, config)
}

async fn build_test_app_with_state() -> (Router, AppState, MockMagmaServer) {
    let (mock, config) = spawn_mock_magma_server().await;
    let state = AppState::for_tests(config).expect("test state");
    state.sync_all_regions().await.expect("initial sync");
    let app = backend::build_app(state.clone());
    (app, state, mock)
}

async fn build_test_app_with_admin_token(token: &str) -> (Router, AppState, MockMagmaServer) {
    let (mock, mut config) = spawn_mock_magma_server().await;
    config.report_admin_token = Some(token.to_owned());
    let state = AppState::for_tests(config).expect("test state");
    state.sync_all_regions().await.expect("initial sync");
    let app = backend::build_app(state.clone());
    (app, state, mock)
}

async fn post_report_admin_action(
    app: &Router,
    report_id: &str,
    action: &str,
    admin_token: Option<&str>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(format!("/bff/v1/reports/{report_id}/{action}"));
    if let Some(token) = admin_token {
        builder = builder.header("X-Admin-Token", token);
    }
    let req = builder
        .body(Body::empty())
        .expect("build admin report request");
    let (status, _, raw) = send(app, req).await;
    let json = serde_json::from_slice(&raw).expect("admin report response should be valid JSON");
    (status, json)
}

async fn post_verify(
    app: &Router,
    report_id: &str,
    admin_token: Option<&str>,
) -> (StatusCode, Value) {
    post_report_admin_action(app, report_id, "verify", admin_token).await
}

async fn post_revoke(
    app: &Router,
    report_id: &str,
    admin_token: Option<&str>,
) -> (StatusCode, Value) {
    post_report_admin_action(app, report_id, "revoke", admin_token).await
}

fn report_payload(local_id: &str, lat: f64, lng: f64) -> Value {
    json!({
        "local_id": local_id,
        "region_id": "merapi",
        "lat": lat,
        "lng": lng,
        "category": "longsor",
        "note": "Landslide blocking the evacuation road",
        "reported_at": jiff::Timestamp::now().to_string()
    })
}

async fn edge_block_hazard_ids(app: &Router) -> Vec<String> {
    let (status, _, body) = get_json(app, "/bff/v1/hazards/edge-blocks?region=merapi").await;
    assert_eq!(status, StatusCode::OK);
    let response: EdgeBlockResponse =
        serde_json::from_value(body).expect("valid EdgeBlockResponse");
    response
        .edges
        .iter()
        .flat_map(|edge| edge.blocking_hazards.iter())
        .map(|hazard| hazard.hazard_id.clone())
        .collect()
}

async fn snapshot_hazard_ids(app: &Router) -> Vec<String> {
    let (status, _, body) = get_json(app, "/bff/v1/hazards/snapshot?region=merapi").await;
    assert_eq!(status, StatusCode::OK);
    let snapshot: UnifiedHazardSnapshot =
        serde_json::from_value(body).expect("valid UnifiedHazardSnapshot");
    snapshot.hazard_polygons["features"]
        .as_array()
        .expect("features array")
        .iter()
        .filter_map(|feature| feature["id"].as_str().map(str::to_owned))
        .collect()
}

async fn build_test_app() -> (Router, MockMagmaServer) {
    let (app, _state, mock) = build_test_app_with_state().await;
    (app, mock)
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let response = app
        .clone()
        .oneshot(req)
        .await
        .expect("router should handle request");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("collect response body")
        .to_bytes();
    (status, headers, bytes.to_vec())
}

async fn get_bytes(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .expect("build GET request");
    send(app, req).await
}

async fn get_json(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Value) {
    let (status, headers, raw) = get_bytes(app, uri).await;
    let payload = serde_json::from_slice(&raw).expect("response body should be valid JSON");
    (status, headers, payload)
}

async fn post_json(app: &Router, uri: &str, payload: &Value) -> (StatusCode, HeaderMap, Value) {
    let body = serde_json::to_vec(payload).expect("serialize request body");
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .expect("build POST request");
    let (status, headers, raw) = send(app, req).await;
    let json = serde_json::from_slice(&raw).expect("response body should be valid JSON");
    (status, headers, json)
}

#[tokio::test]
async fn health_returns_status_quota_cached_regions_and_storage() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = get_json(&app, "/bff/v1/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert!(body.get("mode").is_none());
    assert_eq!(body["daily_quota_limit"], 5000);
    assert!(
        body["estimated_daily_quota_used"]
            .as_u64()
            .is_some_and(|n| n > 0)
    );
    assert_eq!(body["token_status"]["state"], "valid");
    assert!(body["last_sync_at"].is_string());

    let cached_regions: Vec<&str> = body["cached_regions"]
        .as_array()
        .expect("cached_regions array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(cached_regions.contains(&"merapi"));
    assert!(cached_regions.contains(&"semeru"));

    assert_eq!(body["storage"]["postgres_connected"], false);
    assert_eq!(body["storage"]["redis_connected"], false);
}

#[tokio::test]
async fn merapi_snapshot_returns_valid_geojson_and_cf08_sanitized_press_releases() {
    let (app, _mock) = build_test_app().await;

    let (status, headers, body) = get_json(&app, "/bff/v1/hazards/snapshot?region=merapi").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| !v.is_empty()),
        "Cache-Control header must be present on snapshot response"
    );

    let snapshot: UnifiedHazardSnapshot =
        serde_json::from_value(body).expect("valid UnifiedHazardSnapshot");
    assert_eq!(snapshot.region_id, "merapi");
    assert_eq!(snapshot.volcano_summary.ga_code, "MER");

    let collection: FeatureCollection =
        serde_json::from_value(snapshot.hazard_polygons.clone()).expect("valid FeatureCollection");
    assert!(
        !collection.features.is_empty(),
        "merapi snapshot must contain active hazard polygons"
    );

    let press_releases = &snapshot.advisories_and_press.press_releases;
    assert!(
        !press_releases.is_empty(),
        "merapi snapshot should include PVMBG press releases"
    );
    assert!(
        press_releases.iter().any(|pr| pr
            .sanitized_summary
            .as_deref()
            .is_some_and(|s| !s.is_empty())),
        "at least one press release should carry a sanitized summary"
    );

    for pr in press_releases {
        assert!(!pr.title.contains("<p class=\"MsoNormal\""));
        assert!(!pr.title.contains("&emsp;"));
        if let Some(summary) = pr.sanitized_summary.as_deref() {
            assert!(!summary.contains("<p class=\"MsoNormal\""));
            assert!(!summary.contains("&emsp;"));
            assert!(!summary.contains("&ndash;"));
            assert!(!summary.contains("<p "));
        }
    }
}

#[tokio::test]
async fn semeru_snapshot_corrects_cf02_vona_heights_and_emits_cf03_sector_hard_block() {
    let (app, _mock) = build_test_app().await;

    let (status, headers, body) = get_json(&app, "/bff/v1/hazards/snapshot?region=semeru").await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers.get(header::CACHE_CONTROL).is_some());

    let snapshot: UnifiedHazardSnapshot =
        serde_json::from_value(body).expect("valid UnifiedHazardSnapshot");
    assert_eq!(snapshot.region_id, "semeru");
    assert_eq!(snapshot.volcano_summary.ga_code, "SMR");

    let collection: FeatureCollection =
        serde_json::from_value(snapshot.hazard_polygons.clone()).expect("valid FeatureCollection");
    assert!(!collection.features.is_empty());

    let features = snapshot.hazard_polygons["features"]
        .as_array()
        .expect("features array");

    let vona = features
        .iter()
        .find(|f| f["properties"]["hazard_type"] == "VONA_ASH_PLUME")
        .expect("semeru snapshot must include VONA_ASH_PLUME feature");
    let vona_props = &vona["properties"];
    assert_eq!(vona_props["routing_action"], "SOFT_PENALTY");

    let summit_m = vona_props["ash_height_above_summit_m"]
        .as_f64()
        .expect("ash_height_above_summit_m number");
    let asl_m = vona_props["ash_height_asl_m"]
        .as_f64()
        .expect("ash_height_asl_m number");
    assert!(
        (summit_m - 800.0).abs() < 1e-6,
        "CF-02 expected 800.0 m above summit, got {summit_m}"
    );
    assert!(
        (asl_m - 4476.0).abs() < 1e-6,
        "CF-02 expected 4476.0 m ASL, got {asl_m}"
    );

    let sector = features
        .iter()
        .find(|f| f["properties"]["hazard_type"] == "VOLCANO_SECTOR_HAZARD")
        .expect("CF-03 semeru snapshot must include VOLCANO_SECTOR_HAZARD feature");
    assert_eq!(sector["properties"]["routing_action"], "HARD_BLOCK");
}

#[tokio::test]
async fn snapshot_enforces_cf06_ground_movement_classification() {
    let (app, _mock) = build_test_app().await;

    let (merapi_status, _, merapi_body) =
        get_json(&app, "/bff/v1/hazards/snapshot?region=merapi").await;
    assert_eq!(merapi_status, StatusCode::OK);
    let merapi: UnifiedHazardSnapshot =
        serde_json::from_value(merapi_body).expect("valid merapi snapshot");
    let merapi_features = merapi.hazard_polygons["features"]
        .as_array()
        .expect("merapi features array");

    let active = merapi_features
        .iter()
        .find(|f| f["properties"]["report_id"] == "fa0de4c1-f277-4a9f-9d0f-722688429466")
        .expect("CF-06 active landslide feature must appear in merapi snapshot");
    let active_props = &active["properties"];
    assert_eq!(active_props["hazard_type"], "GROUND_MOVEMENT");
    assert_eq!(active_props["routing_action"], "HARD_BLOCK");
    assert_eq!(active_props["buffer_radius_m"], 400.0);
    assert!(
        active_props["kerentanan"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "active landslide should preserve non-null kerentanan"
    );
    assert!(
        active_props["rekomendasi"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "active landslide should preserve non-null rekomendasi"
    );

    let (semeru_status, _, semeru_body) =
        get_json(&app, "/bff/v1/hazards/snapshot?region=semeru").await;
    assert_eq!(semeru_status, StatusCode::OK);
    let semeru: UnifiedHazardSnapshot =
        serde_json::from_value(semeru_body).expect("valid semeru snapshot");
    let semeru_features = semeru.hazard_polygons["features"]
        .as_array()
        .expect("semeru features array");

    let relocation = semeru_features
        .iter()
        .find(|f| f["properties"]["report_id"] == "65e862d6-9f63-4bca-9e76-f2088a01c3dc")
        .expect("CF-06 relocation survey feature must appear in semeru snapshot");
    let reloc_props = &relocation["properties"];
    assert_eq!(
        reloc_props["hazard_type"],
        "GROUND_MOVEMENT_RELOCATION_INFO"
    );
    assert_eq!(reloc_props["routing_action"], "INFO_ONLY");
    assert_ne!(reloc_props["routing_action"], "HARD_BLOCK");
    assert_eq!(reloc_props["buffer_radius_m"], 200.0);
    assert!(reloc_props["kerentanan"].is_null());
    assert!(reloc_props["rekomendasi"].is_null());
}

#[tokio::test]
async fn snapshot_unknown_region_returns_not_found() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = get_json(&app, "/bff/v1/hazards/snapshot?region=unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");
}

#[tokio::test]
async fn edge_blocks_classify_region_graph_and_summary_is_consistent() {
    let (app, _mock) = build_test_app().await;

    let (status, headers, body) = get_json(&app, "/bff/v1/hazards/edge-blocks?region=merapi").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=60")
    );

    let response: EdgeBlockResponse =
        serde_json::from_value(body).expect("valid EdgeBlockResponse");
    assert_eq!(response.region_id, "merapi");
    assert!(!response.edges.is_empty());

    let hard = response
        .edges
        .iter()
        .filter(|e| e.routing_action == backend::models::snapshot::RoutingAction::HardBlock)
        .count();
    let soft = response
        .edges
        .iter()
        .filter(|e| e.routing_action == backend::models::snapshot::RoutingAction::SoftPenalty)
        .count();
    assert_eq!(response.summary.hard_blocked, hard);
    assert_eq!(response.summary.soft_penalized, soft);
    assert_eq!(response.summary.clear, response.edges.len() - hard - soft);
    assert!(
        hard + soft > 0,
        "mock Merapi hazards must block at least one sample edge, got {hard} hard / {soft} soft"
    );
}

#[tokio::test]
async fn edge_blocks_reject_unknown_and_blank_region() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = get_json(&app, "/bff/v1/hazards/edge-blocks?region=unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");

    let (status, _, body) = get_json(&app, "/bff/v1/hazards/edge-blocks?region=").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");
}

#[tokio::test]
async fn simulations_are_not_served() {
    let (app, _mock) = build_test_app().await;
    let (status, _, _) = send(
        &app,
        Request::get("/bff/v1/hazards/simulations")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn location_check_separates_official_krb_and_cf04_provisional_advisory() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = get_json(&app, "/bff/v1/location/check?lat=-7.542&lng=110.446").await;
    assert_eq!(status, StatusCode::OK);

    let obj = body.as_object().expect("location check JSON object");
    assert!(obj.contains_key("official_krb"));
    assert!(obj.contains_key("provisional_advisory"));

    let check: LocationCheckResponse =
        serde_json::from_value(body).expect("valid LocationCheckResponse");

    let krb = check.official_krb.expect("official_krb must be populated");
    assert_eq!(krb.namobj.as_deref(), Some("MERAPI"));
    assert_eq!(krb.indga, Some(3));

    let advisory = check
        .provisional_advisory
        .expect("provisional_advisory must be returned separately");
    assert!(advisory.is_provisional);
    assert!(advisory.disclaimer_required);
    assert_eq!(advisory.indga, 0);
    assert_eq!(
        advisory.remark,
        "Pemodelan lahar provisional; survei deliniasi akurat masih berlangsung."
    );
    assert!(advisory.label_warning.contains("NOT an official KRB level"));
}

#[tokio::test]
async fn location_check_rejects_coordinates_outside_indonesia_bbox() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = get_json(&app, "/bff/v1/location/check?lat=37.77&lng=-122.41").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");
}

#[tokio::test]
async fn volcano_catalog_includes_magma_volcanoes_outside_offline_pilots() {
    let (app, state, _mock) = build_test_app_with_state().await;
    let quota_after_sync = state.magma.daily_quota_used().await;
    let (status, _, body) = get_json(&app, "/bff/v1/volcanoes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(state.magma.daily_quota_used().await, quota_after_sync);
    assert!(body["fetched_at"].is_string());
    let volcanoes = body["volcanoes"].as_array().expect("catalog rows");
    assert_eq!(volcanoes.len(), 3);
    assert_eq!(body["source"], "magma");
    assert_eq!(state.pg.load_catalog().await.unwrap().unwrap().1.len(), 3);
    let ibu = volcanoes
        .iter()
        .find(|item| item["code"] == "IBU")
        .expect("non-pilot volcano");
    assert_eq!(ibu["activity_level"], 2);
    assert_eq!(ibu["province"], "Maluku Utara");
    assert!(ibu["latitude"].is_null());
    assert!(ibu["region_id"].is_null());
    let merapi = volcanoes
        .iter()
        .find(|item| item["code"] == "MER")
        .expect("pilot volcano");
    assert_eq!(merapi["region_id"], "merapi");
}

#[tokio::test]
async fn catalog_roads_load_graph_without_publishing_a_region() {
    let (app, state, _mock) = build_test_app_with_state().await;
    let path = state.config.pack_dir.join("mer.graph.json");
    let graph = json!({
        "region_id": "mer", "version": "1", "max_speed_mps": 10.0,
        "nodes": [
            {"id": 1, "lat": -7.54, "lng": 110.44},
            {"id": 2, "lat": -7.55, "lng": 110.45}
        ],
        "edges": [{
            "id": "e1", "from": 1, "to": 2, "bidirectional": false,
            "name": "", "highway_type": "residential", "length_m": 1500, "speed_mps": 5,
            "coordinates": [[110.44, -7.54], [110.45, -7.55]]
        }]
    });
    std::fs::write(&path, serde_json::to_vec(&graph).unwrap()).unwrap();
    let (status, _, body) = get_json(&app, "/bff/v1/volcanoes/MER/roads").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["region_id"], "mer");
    assert_eq!(body["bbox"], json!([110.44, -7.55, 110.45, -7.54]));
    assert_eq!(body["edges"][0]["bidirectional"], false);
    std::fs::remove_file(path).unwrap();
    let (status, _, _) = get_json(&app, "/bff/v1/volcanoes/ZZZ/roads").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn gps_zone_index_includes_packs_and_catalog_without_road_downloads() {
    let (app, state, _mock) = build_test_app_with_state().await;
    let (status, _, index) = get_json(&app, "/bff/v1/volcanoes/zone-index").await;
    assert_eq!(status, StatusCode::OK);
    for code in ["MER", "IBU"] {
        let bbox = index[code].as_array().expect("expected volcano bounds");
        assert_eq!(bbox.len(), 4);
        assert!(bbox[0].as_f64().unwrap() < bbox[2].as_f64().unwrap());
        assert!(bbox[1].as_f64().unwrap() < bbox[3].as_f64().unwrap());
    }
    let used = state.magma.daily_quota_used().await;
    let (_, _, second) = get_json(&app, "/bff/v1/volcanoes/zone-index").await;
    assert_eq!(index, second);
    assert_eq!(used, state.magma.daily_quota_used().await);
}

#[tokio::test]
async fn catalog_hazards_reuses_var_data_without_an_evacuation_pack() {
    let (app, state, _mock) = build_test_app_with_state().await;
    let quota_before = state.magma.daily_quota_used().await;
    let (status, headers, body) = get_json(&app, "/bff/v1/volcanoes/ibu/hazards").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(state.magma.daily_quota_used().await, quota_before);
    assert_eq!(body["recommendation_status"], "available");
    assert_eq!(body["recommendation_issued_at"], "2026-12-05");
    let features = body["hazard_polygons"]["features"].as_array().unwrap();
    assert_eq!(features.len(), 2);
    for feature in features {
        assert_eq!(
            feature["properties"]["source_endpoint"],
            "/api/v2/volcano/var"
        );
        assert_eq!(feature["properties"]["geometry_is_approximate"], true);
    }
    assert_eq!(features[0]["properties"]["radius_km"], 2.0);
    assert_eq!(features[1]["properties"]["radius_km"], 3.5);

    let (status, _, _) = get_json(&app, "/bff/v1/hazards/snapshot?region=ibu").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = get_json(&app, "/bff/v1/volcanoes/ZZZ/hazards").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn outage_uses_bundled_krb_without_advertising_current_coverage() {
    let state = AppState::for_tests(AppConfig::default_for_tests()).unwrap();
    let app = backend::build_app(state.clone());
    let (_, _, body) = get_json(&app, "/bff/v1/volcanoes").await;
    assert_eq!(body["source"], "krb");
    assert!(body["fetched_at"].is_null());
    let (_, _, index) = get_json(&app, "/bff/v1/volcanoes/zone-index").await;
    let bounds = index["krb_only"].as_object().expect("limited coverage");
    assert!(bounds.len() > 2);
    for row in body["volcanoes"].as_array().unwrap() {
        assert!(row["activity_level"].is_null());
        assert!(bounds.contains_key(row["code"].as_str().unwrap()), "{row}");
    }
    assert!(bounds.contains_key("BRO"));
    assert!(state.pg.load_catalog().await.unwrap().is_none());
}

#[tokio::test]
async fn outage_imports_saved_catalog_without_promoting_old_activity() {
    let state = AppState::for_tests(AppConfig::default_for_tests()).unwrap();
    let app = backend::build_app(state.clone());
    state
        .cache
        .set_json_ex(
            "stale:magma:v2:volcano:list",
            &json!({
                "fetched_at": "2026-12-10T00:00:00Z",
                "volcanoes": [{"ga_code":"BRO", "ga_nama_gapi":"Bromo", "ga_status":2}]
            }),
            60,
        )
        .await
        .unwrap();
    let (_, _, body) = get_json(&app, "/bff/v1/volcanoes").await;
    assert_eq!(body["source"], "saved");
    assert!(body["volcanoes"][0]["activity_level"].is_null());
    let (at, items) = state.pg.load_catalog().await.unwrap().unwrap();
    assert_eq!(items[0].ga_status, 2);
    assert!(state.pg.save_catalog(at, &[]).await.is_err());
    let mut restarted = AppState::for_tests(AppConfig::default_for_tests()).unwrap();
    restarted.pg = state.pg.clone();
    let (_, _, again) = get_json(&backend::build_app(restarted), "/bff/v1/volcanoes").await;
    assert_eq!(body, again);
}

#[tokio::test]
async fn catalog_hazards_keep_published_krb_when_magma_is_unavailable() {
    let state = AppState::for_tests(AppConfig::default_for_tests()).unwrap();
    state
        .cache
        .set_json_ex(
            "stale:magma:v2:volcano:var",
            &json!([{
                "gunung_api": {
                    "code": "MER",
                    "nama": "Merapi",
                    "status": 3,
                    "koordinat": { "latitude": -7.542, "longitude": 110.442 }
                },
                "laporan_terakhir": { "rekomendasi": ["Tidak beraktivitas dalam radius 3 km."] }
            }]),
            600,
        )
        .await
        .unwrap();
    state
        .cache
        .set_backoff_until(
            "v2",
            jiff::Timestamp::now() + jiff::SignedDuration::from_mins(1),
        )
        .await
        .unwrap();
    let app = backend::build_app(state);
    let (status, _, body) = get_json(&app, "/bff/v1/volcanoes/MER/hazards").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["recommendation_status"], "unavailable");
    assert_eq!(body["hazard_polygons"]["features"], json!([]));
    let krb = body["official_krb_zones"]["features"].as_array().unwrap();
    assert!(
        krb.iter()
            .any(|feature| feature["properties"]["krb_level"] == 3)
    );

    let (status, _, _) = get_json(&app, "/bff/v1/volcanoes/ZZZ/hazards").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn regions_and_region_pack_endpoints_serve_pilot_packs_and_reject_unknown() {
    let (app, _mock) = build_test_app().await;

    let (list_status, _, list_body) = get_json(&app, "/bff/v1/regions").await;
    assert_eq!(list_status, StatusCode::OK);
    let regions: Vec<RegionDefinition> =
        serde_json::from_value(list_body).expect("valid RegionDefinition list");
    let region_ids: Vec<&str> = regions.iter().map(|r| r.region_id.as_str()).collect();
    assert!(region_ids.contains(&"merapi"));
    assert!(region_ids.contains(&"semeru"));

    let (pack_status, pack_headers, pack_body) =
        get_json(&app, "/bff/v1/regions/merapi/pack").await;
    assert_eq!(pack_status, StatusCode::OK);
    assert!(pack_headers.get(header::CACHE_CONTROL).is_some());

    let manifest: RegionPackManifest =
        serde_json::from_value(pack_body).expect("valid RegionPackManifest");
    assert_eq!(manifest.region_id, "merapi");
    assert!(manifest.shelters.is_empty());
    assert!(
        manifest.road_graph_sample["nodes"]
            .as_array()
            .is_some_and(|nodes| !nodes.is_empty())
    );
    assert!(
        manifest.road_graph_sample["edges"]
            .as_array()
            .is_some_and(|edges| !edges.is_empty())
    );

    let (unknown_status, _, unknown_body) = get_json(&app, "/bff/v1/regions/unknown/pack").await;
    assert_eq!(unknown_status, StatusCode::NOT_FOUND);
    assert_eq!(unknown_body["code"], "NOT_FOUND");
}

#[tokio::test]
async fn areas_endpoints_return_non_empty_provinces_and_cities() {
    let (app, _mock) = build_test_app().await;

    let (prov_status, _, prov_body) = get_json(&app, "/bff/v1/areas/provinces").await;
    assert_eq!(prov_status, StatusCode::OK);
    let provinces: Vec<AreaItem> = serde_json::from_value(prov_body).expect("valid provinces");
    assert!(!provinces.is_empty());
    assert!(
        provinces
            .iter()
            .all(|p| !p.id.is_empty() && !p.name.is_empty())
    );

    let (city_status, _, city_body) = get_json(&app, "/bff/v1/areas/provinces/11/cities").await;
    assert_eq!(city_status, StatusCode::OK);
    let cities: Vec<AreaItem> = serde_json::from_value(city_body).expect("valid cities");
    assert!(!cities.is_empty());
    assert!(
        cities
            .iter()
            .all(|c| !c.id.is_empty() && !c.name.is_empty())
    );
}

#[tokio::test]
async fn volunteer_reports_enforce_idempotency_source_badge_and_cf10_bbox() {
    let (app, _mock) = build_test_app().await;

    let valid_payload = json!({
        "local_id": "vol-merapi-e2e-001",
        "region_id": "merapi",
        "lat": -7.624,
        "lng": 110.427,
        "category": "longsor",
        "note": "Landslide blocking Jl. Kaliurang KM 18",
        "reported_at": "2026-12-10T08:00:00Z"
    });

    let (first_status, _, first_body) = post_json(&app, "/bff/v1/reports", &valid_payload).await;
    assert_eq!(first_status, StatusCode::CREATED);
    let first: CreateReportResponse =
        serde_json::from_value(first_body).expect("valid CreateReportResponse");
    assert!(first.accepted);
    assert_eq!(first.status, "unverified_volunteer");

    let duplicate_payload = json!({
        "local_id": "vol-merapi-e2e-001",
        "region_id": "merapi",
        "lat": -7.624,
        "lng": 110.427,
        "category": "jembatan_putus",
        "note": "Duplicate retry from offline outbox",
        "reported_at": "2026-12-10T08:05:00Z"
    });
    let (dup_status, _, dup_body) = post_json(&app, "/bff/v1/reports", &duplicate_payload).await;
    assert_eq!(dup_status, StatusCode::CREATED);
    let duplicate: CreateReportResponse =
        serde_json::from_value(dup_body).expect("valid duplicate CreateReportResponse");
    assert!(duplicate.accepted);
    assert_eq!(duplicate.report_id, first.report_id);
    assert_eq!(duplicate.status, "unverified_volunteer");

    let (list_status, _, list_body) = get_json(&app, "/bff/v1/reports?region=merapi").await;
    assert_eq!(list_status, StatusCode::OK);
    let reports: Vec<VolunteerReport> =
        serde_json::from_value(list_body).expect("valid VolunteerReport list");
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].report_id, first.report_id);
    assert_eq!(reports[0].local_id, "vol-merapi-e2e-001");
    assert_eq!(reports[0].region_id, "merapi");
    assert_eq!(reports[0].status, "unverified_volunteer");
    assert_eq!(reports[0].source_badge, VOLUNTEER_SOURCE_BADGE);

    let outside_indonesia = json!({
        "local_id": "vol-outside-001",
        "region_id": "merapi",
        "lat": 37.77,
        "lng": -122.41,
        "category": "longsor",
        "note": "Outside Indonesia coordinates",
        "reported_at": "2026-12-10T08:10:00Z"
    });
    let (bad_status, _, bad_body) = post_json(&app, "/bff/v1/reports", &outside_indonesia).await;
    assert_eq!(bad_status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_body["code"], "BAD_REQUEST");
}

#[tokio::test]
async fn unverified_reports_never_block_edges() {
    let (app, _mock) = build_test_app().await;

    let (status, _, body) = post_json(
        &app,
        "/bff/v1/reports",
        &report_payload("vol-unverified-001", -7.624, 110.427),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report: CreateReportResponse = serde_json::from_value(body).expect("valid response");
    assert_eq!(report.status, "unverified_volunteer");

    let hazard_ids = edge_block_hazard_ids(&app).await;
    assert!(
        !hazard_ids.contains(&format!("vr-{}", report.report_id)),
        "unverified report must not become a blocking hazard"
    );
}

#[tokio::test]
async fn verified_report_becomes_hard_block_edge_hazard() {
    let (app, _state, _mock) = build_test_app_with_admin_token("test-admin").await;

    let (status, _, body) = post_json(
        &app,
        "/bff/v1/reports",
        &report_payload("vol-verified-001", -7.624, 110.427),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report: CreateReportResponse = serde_json::from_value(body).expect("valid response");
    assert_eq!(report.status, "unverified_volunteer");

    let report_id = report.report_id.to_string();
    let (verify_status, verified) = post_verify(&app, &report_id, Some("test-admin")).await;
    assert_eq!(verify_status, StatusCode::OK);
    assert_eq!(verified["status"], "verified");
    assert_eq!(verified["source_badge"], VERIFIED_SOURCE_BADGE);
    assert_eq!(verified["report_id"], report_id);

    let hazard_id = format!("vr-{report_id}");
    let hazard_ids = edge_block_hazard_ids(&app).await;
    assert!(
        hazard_ids.contains(&hazard_id),
        "verified report must block a road edge as {hazard_id}, got {hazard_ids:?}"
    );
    let snapshot_ids = snapshot_hazard_ids(&app).await;
    assert!(
        snapshot_ids.contains(&hazard_id),
        "verified report must appear in snapshot hazards as {hazard_id}, got {snapshot_ids:?}"
    );

    let (list_status, _, list_body) = get_json(&app, "/bff/v1/reports?region=merapi").await;
    assert_eq!(list_status, StatusCode::OK);
    let reports: Vec<VolunteerReport> =
        serde_json::from_value(list_body).expect("valid VolunteerReport list");
    let stored = reports
        .iter()
        .find(|r| r.report_id == report.report_id)
        .expect("verified report must be listed");
    assert_eq!(stored.status, "verified");
    assert_eq!(stored.source_badge, VERIFIED_SOURCE_BADGE);
}

#[tokio::test]
async fn revoke_report_removes_hard_block_and_enforces_admin_auth() {
    let (app, _state, _mock) = build_test_app_with_admin_token("test-admin").await;

    let (status, _, body) = post_json(
        &app,
        "/bff/v1/reports",
        &report_payload("vol-revoke-001", -7.624, 110.427),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let report: CreateReportResponse = serde_json::from_value(body).expect("valid response");
    let report_id = report.report_id.to_string();
    let hazard_id = format!("vr-{report_id}");

    let (verify_status, _) = post_verify(&app, &report_id, Some("test-admin")).await;
    assert_eq!(verify_status, StatusCode::OK);
    assert!(edge_block_hazard_ids(&app).await.contains(&hazard_id));
    assert!(snapshot_hazard_ids(&app).await.contains(&hazard_id));

    let (status, body) = post_revoke(&app, &report_id, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");

    let (status, body) = post_revoke(&app, &report_id, Some("wrong-token")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");

    let (no_token_app, _mock) = build_test_app().await;
    let (status, body) = post_revoke(&no_token_app, &report_id, Some("test-admin")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");

    let unknown = uuid::Uuid::new_v4().to_string();
    let (status, body) = post_revoke(&app, &unknown, Some("test-admin")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");

    let (status, body) = post_revoke(&app, "not-a-uuid", Some("test-admin")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");

    let (revoke_status, revoked) = post_revoke(&app, &report_id, Some("test-admin")).await;
    assert_eq!(revoke_status, StatusCode::OK);
    assert_eq!(revoked["status"], "unverified_volunteer");
    assert_eq!(revoked["source_badge"], VOLUNTEER_SOURCE_BADGE);

    let (list_status, _, list_body) = get_json(&app, "/bff/v1/reports?region=merapi").await;
    assert_eq!(list_status, StatusCode::OK);
    let reports: Vec<VolunteerReport> =
        serde_json::from_value(list_body).expect("valid VolunteerReport list");
    let stored = reports
        .iter()
        .find(|r| r.report_id == report.report_id)
        .expect("revoked report must still be listed");
    assert_eq!(stored.status, "unverified_volunteer");
    assert_eq!(stored.source_badge, VOLUNTEER_SOURCE_BADGE);

    assert!(
        !edge_block_hazard_ids(&app).await.contains(&hazard_id),
        "revoked report must stop blocking road edges"
    );
    assert!(
        !snapshot_hazard_ids(&app).await.contains(&hazard_id),
        "revoked report must be removed from snapshot hazards"
    );
}

#[tokio::test]
async fn verify_report_rejects_bad_auth_unknown_id_and_malformed_uuid() {
    let (app, _state, _mock) = build_test_app_with_admin_token("test-admin").await;
    let (_, _, body) = post_json(
        &app,
        "/bff/v1/reports",
        &report_payload("vol-auth-001", -7.624, 110.427),
    )
    .await;
    let report: CreateReportResponse = serde_json::from_value(body).expect("valid response");
    let report_id = report.report_id.to_string();

    let (status, body) = post_verify(&app, &report_id, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");

    let (status, body) = post_verify(&app, &report_id, Some("wrong-token")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");

    let unknown = uuid::Uuid::new_v4().to_string();
    let (status, body) = post_verify(&app, &unknown, Some("test-admin")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "NOT_FOUND");

    let (status, body) = post_verify(&app, "not-a-uuid", Some("test-admin")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "BAD_REQUEST");

    // Fails closed when no admin token is configured at all.
    let (no_token_app, _mock) = build_test_app().await;
    let (status, body) = post_verify(&no_token_app, &report_id, Some("test-admin")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "UNAUTHORIZED");
}

#[tokio::test]
async fn wms_proxy_validates_cf05_params_and_serves_png_tile() {
    let (app, state, _mock) = build_test_app_with_state().await;

    for invalid_uri in [
        "/bff/v1/wms",
        "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi",
        "/bff/v1/wms?bbox=11892990,-724011,11893601,-723400",
        "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi&bbox=1,2,3",
        "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi&bbox=1,NaN,3,4",
    ] {
        let (status, _, body) = get_json(&app, invalid_uri).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "expected 400 for {invalid_uri}"
        );
        assert_eq!(body["code"], "BAD_REQUEST");
    }

    // Override version/tiled to verify CF-05 canonicalizes them to 1.1.1 & tiled=true with styles=.
    let (canon_status, canon_headers, canon_bytes) = get_bytes(
        &app,
        "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi&bbox=11892990,-724011,11893601,-723400&version=1.3.0&tiled=false",
    )
    .await;
    assert_eq!(canon_status, StatusCode::OK);
    assert_eq!(
        canon_headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(
        canon_headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=3600")
    );
    assert!(
        canon_bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "WMS tile response must start with PNG magic header"
    );

    let canonical_cache_key = "magma:public:wms:bbox=11892990,-724011,11893601,-723400&format=image/png&height=256&layers=stakeholder_pvmbg:Jabar_Zonasi&request=GetMap&service=WMS&srs=EPSG:3857&styles=&tiled=true&transparent=true&version=1.1.1&width=256";
    let cached = state
        .cache
        .get_bytes(canonical_cache_key)
        .await
        .expect("WMS cache lookup should succeed");
    assert!(
        cached
            .as_deref()
            .is_some_and(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")),
        "CF-05 canonical WMS cache key must be populated"
    );

    let (status, headers, bytes) = get_bytes(
        &app,
        "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi&bbox=11892990,-724011,11893601,-723400",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("image/png")
    );
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=3600")
    );
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[tokio::test]
async fn openapi_spec_endpoints_serve_complete_3_1_document() {
    let (app, _mock) = build_test_app().await;

    let (primary_status, primary_headers, primary_spec) =
        get_json(&app, "/api-docs/openapi.json").await;
    let (alias_status, alias_headers, alias_spec) = get_json(&app, "/bff/v1/openapi.json").await;

    for (uri, status, headers) in [
        ("/api-docs/openapi.json", primary_status, &primary_headers),
        ("/bff/v1/openapi.json", alias_status, &alias_headers),
    ] {
        assert_eq!(status, StatusCode::OK, "expected 200 OK for {uri}");
        assert!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("application/json")),
            "Content-Type must contain application/json for {uri}"
        );
        assert!(
            headers
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| !v.is_empty()),
            "Cache-Control header must be present for {uri}"
        );
    }

    assert_eq!(
        primary_spec, alias_spec,
        "/api-docs/openapi.json and /bff/v1/openapi.json must return identical JSON"
    );

    let openapi_version = primary_spec["openapi"]
        .as_str()
        .expect("openapi version string");
    assert!(
        openapi_version.starts_with("3.1"),
        "expected OpenAPI 3.1.x, got {openapi_version}"
    );
    assert_eq!(primary_spec["info"]["title"], "SIGAP-Rute BFF API");

    let paths = primary_spec["paths"]
        .as_object()
        .expect("OpenAPI paths object");
    let expected_operations: &[(&str, &[&str])] = &[
        ("/bff/v1/health", &["get"]),
        ("/bff/v1/hazards/snapshot", &["get"]),
        ("/bff/v1/hazards/edge-blocks", &["get"]),
        ("/bff/v1/location/check", &["get"]),
        ("/bff/v1/volcanoes", &["get"]),
        ("/bff/v1/volcanoes/zone-index", &["get"]),
        ("/bff/v1/volcanoes/{code}/hazards", &["get"]),
        ("/bff/v1/volcanoes/{code}/roads", &["get"]),
        ("/bff/v1/regions", &["get"]),
        ("/bff/v1/regions/{id}/pack", &["get"]),
        ("/packs/{file}", &["get"]),
        ("/bff/v1/areas/provinces", &["get"]),
        ("/bff/v1/areas/provinces/{province_id}/cities", &["get"]),
        ("/bff/v1/reports", &["get", "post"]),
        ("/bff/v1/reports/{report_id}/verify", &["post"]),
        ("/bff/v1/reports/{report_id}/revoke", &["post"]),
        ("/bff/v1/wms", &["get"]),
    ];
    assert_eq!(paths.len(), expected_operations.len());

    for &(path, methods) in expected_operations {
        let path_item = paths
            .get(path)
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("missing OpenAPI path {path}"));
        for &method in methods {
            assert!(
                path_item.get(method).is_some_and(Value::is_object),
                "missing HTTP method `{method}` under OpenAPI path {path}"
            );
        }
    }

    let schemas = primary_spec["components"]["schemas"]
        .as_object()
        .expect("OpenAPI components.schemas object");
    for schema_name in [
        "ErrorResponse",
        "HealthResponse",
        "StorageStatus",
        "TokenStatus",
        "UnifiedHazardSnapshot",
        "LocationCheckResponse",
        "ProvisionalAdvisoryNotice",
        "RegionDefinition",
        "RegionPackManifest",
        "CreateReportRequest",
        "CreateReportResponse",
        "VolunteerReport",
        "AreaItem",
    ] {
        assert!(
            schemas.contains_key(schema_name),
            "missing OpenAPI component schema `{schema_name}`"
        );
    }
}

#[tokio::test]
async fn swagger_ui_endpoints_serve_html_with_csp_and_openapi_url() {
    let (app, _mock) = build_test_app().await;

    for uri in ["/swagger-ui", "/docs"] {
        let (status, headers, raw) = get_bytes(&app, uri).await;
        assert_eq!(status, StatusCode::OK, "expected 200 OK for {uri}");
        assert!(
            headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.contains("text/html")),
            "Content-Type must contain text/html for {uri}"
        );
        assert!(
            headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| !v.is_empty()),
            "Content-Security-Policy header must be present for {uri}"
        );

        let html = String::from_utf8(raw)
            .unwrap_or_else(|err| panic!("Swagger UI HTML for {uri} must be valid UTF-8: {err}"));
        assert!(
            html.contains("SwaggerUIBundle"),
            "Swagger UI HTML for {uri} must initialize SwaggerUIBundle"
        );
        assert!(
            html.contains("/api-docs/openapi.json"),
            "Swagger UI HTML for {uri} must reference /api-docs/openapi.json"
        );
    }
}

#[tokio::test]
async fn offline_pack_exposes_krb_two_and_three_with_routing_actions() {
    let pack_dir = std::env::temp_dir().join(format!("sigap-krb-pack-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&pack_dir).expect("create temporary pack directory");
    let zone = |level, lng| {
        json!({
            "type": "Feature",
            "properties": {"namobj": "SEMERU", "indga": level},
            "geometry": {"type": "Polygon", "coordinates": [[
                [lng, -8.10], [112.98, -8.10], [112.98, -8.11], [lng, -8.11], [lng, -8.10]
            ]]}
        })
    };
    let path = pack_dir.join("semeru.krb.geojson");
    std::fs::write(
        &path,
        json!({
            "type": "FeatureCollection",
            "source": "https://vsi.esdm.go.id/",
            "edition": 2022,
            "features": [zone(1, 112.92), zone(2, 112.93), zone(3, 112.94)]
        })
        .to_string(),
    )
    .expect("write synthetic PVMBG-shaped test data");
    let manifest = backend::hazard::snapshot::build_region_pack_manifest("semeru", &pack_dir)
        .expect("Semeru pack");
    std::fs::remove_file(path).expect("remove test fixture");
    std::fs::remove_dir(pack_dir).expect("remove empty test directory");

    let manifest = serde_json::to_value(manifest).expect("serializable pack");
    let zones = &manifest["official_krb_zones"];
    let features = zones["features"]
        .as_array()
        .expect("KRB features in the offline pack");
    assert_eq!(features.len(), 3);
    assert_eq!(features[0]["properties"]["routing_action"], "INFO_ONLY");
    assert_eq!(features[1]["properties"]["routing_action"], "SOFT_PENALTY");
    assert_eq!(features[1]["properties"]["penalty_multiplier"], 5.0);
    assert_eq!(features[2]["properties"]["routing_action"], "HARD_BLOCK");
}

#[tokio::test]
async fn disk_region_packs_serve_pmtiles_ranges_metadata_and_classify_custom_graph() {
    let temp_dir =
        std::env::temp_dir().join(format!("sigap-bff-pack-e2e-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temp_dir).expect("create temp pack dir");

    let pmtiles_payload = b"PMTiles\x03merapi-synthetic-archive-payload-0123456789WXYZ";
    let custom_graph = json!({
        "region_id": "merapi",
        "version": "2026.12.1",
        "max_speed_mps": 16.7,
        "nodes": [
            { "id": 1, "lat": -7.542, "lng": 110.440, "label": "Inside Merapi Exclusion" },
            { "id": 2, "lat": -7.548, "lng": 110.445, "label": "Upper Slope" },
            { "id": 3, "lat": -7.750, "lng": 110.350, "label": "Safe Sleman South" },
            { "id": 4, "lat": -7.760, "lng": 110.360, "label": "Safe Corridor" }
        ],
        "edges": [
            {
                "id": "custom-blocked-edge",
                "from": 1,
                "to": 2,
                "bidirectional": true,
                "name": "Jl. Puncak Merapi",
                "highway_type": "tertiary",
                "length_m": 900.0,
                "speed_mps": 8.3,
                "coordinates": [[110.440, -7.542], [110.445, -7.548]]
            },
            {
                "id": "custom-clear-edge",
                "from": 3,
                "to": 4,
                "bidirectional": true,
                "name": "Jl. Aman Sleman",
                "highway_type": "primary",
                "length_m": 1500.0,
                "speed_mps": 13.9,
                "coordinates": [[110.350, -7.750], [110.360, -7.760]]
            }
        ]
    });
    let custom_graph_bytes = serde_json::to_vec(&custom_graph).expect("serialize custom graph");

    std::fs::write(temp_dir.join("merapi.pmtiles"), pmtiles_payload).expect("write pmtiles");
    std::fs::write(temp_dir.join("merapi.graph.json"), &custom_graph_bytes)
        .expect("write graph.json");

    let (_mock, mut config) = spawn_mock_magma_server().await;
    config.pack_dir = temp_dir.clone();
    let state = AppState::for_tests(config).expect("test state with pack_dir");
    state.sync_all_regions().await.expect("initial sync");
    let app = backend::build_app(state);

    // 1. GET /bff/v1/regions reports exact disk bytes and 15 shelters.
    let (list_status, _, list_body) = get_json(&app, "/bff/v1/regions").await;
    assert_eq!(list_status, StatusCode::OK);
    let regions: Vec<RegionDefinition> =
        serde_json::from_value(list_body).expect("valid RegionDefinition list");
    let merapi = regions
        .iter()
        .find(|r| r.region_id == "merapi")
        .expect("merapi region");
    assert_eq!(merapi.pmtiles_bytes, pmtiles_payload.len() as u64);
    assert_eq!(merapi.graph_bytes, custom_graph_bytes.len() as u64);
    assert_eq!(merapi.shelters_count, 0);

    // 2. GET /bff/v1/regions/merapi/pack returns local availability, 15 shelters, and custom graph.
    let (pack_status, _, pack_body) = get_json(&app, "/bff/v1/regions/merapi/pack").await;
    assert_eq!(pack_status, StatusCode::OK);
    let manifest: RegionPackManifest =
        serde_json::from_value(pack_body).expect("valid RegionPackManifest");
    assert!(manifest.pmtiles_available_locally);
    assert!(manifest.shelters.is_empty());
    let manifest_edges = manifest.road_graph_sample["edges"]
        .as_array()
        .expect("custom graph edges");
    assert_eq!(manifest_edges.len(), 2);
    assert_eq!(manifest_edges[0]["id"], "custom-blocked-edge");
    assert_eq!(manifest_edges[1]["id"], "custom-clear-edge");

    // 3. GET /packs/merapi.pmtiles -> 200 full bytes (even with Accept-Encoding: gzip).
    let full_req = Request::builder()
        .method(Method::GET)
        .uri("/packs/merapi.pmtiles")
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .expect("build GET pmtiles request");
    let (full_status, full_headers, full_bytes) = send(&app, full_req).await;
    assert_eq!(full_status, StatusCode::OK);
    assert_eq!(
        full_headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/vnd.pmtiles")
    );
    assert_eq!(
        full_headers
            .get(header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok()),
        Some("bytes")
    );
    assert_eq!(
        full_headers
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=86400")
    );
    assert_eq!(
        full_headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()),
        Some(pmtiles_payload.len().to_string().as_str())
    );
    assert_eq!(full_bytes.as_slice(), pmtiles_payload);

    // 4. HEAD /packs/merapi.pmtiles -> 200 empty body + Accept-Ranges: bytes.
    let head_req = Request::builder()
        .method(Method::HEAD)
        .uri("/packs/merapi.pmtiles")
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .expect("build HEAD pmtiles request");
    let (head_status, head_headers, head_bytes) = send(&app, head_req).await;
    assert_eq!(head_status, StatusCode::OK);
    assert!(head_bytes.is_empty());
    assert_eq!(
        head_headers
            .get(header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok()),
        Some("bytes")
    );
    assert_eq!(
        head_headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()),
        Some(pmtiles_payload.len().to_string().as_str())
    );

    // 5. Range: bytes=0-6 -> 206 with b"PMTiles" and Content-Range.
    let range_req = Request::builder()
        .method(Method::GET)
        .uri("/packs/merapi.pmtiles")
        .header(header::RANGE, "bytes=0-6")
        .body(Body::empty())
        .expect("build range request");
    let (range_status, range_headers, range_bytes) = send(&app, range_req).await;
    assert_eq!(range_status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(range_bytes.as_slice(), b"PMTiles");
    assert_eq!(
        range_headers
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()),
        Some(format!("bytes 0-6/{}", pmtiles_payload.len()).as_str())
    );
    assert_eq!(
        range_headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()),
        Some("7")
    );

    // 6. Range: bytes=-4 -> 206 last 4 bytes.
    let suffix_req = Request::builder()
        .method(Method::GET)
        .uri("/packs/merapi.pmtiles")
        .header(header::RANGE, "bytes=-4")
        .body(Body::empty())
        .expect("build suffix range request");
    let (suffix_status, suffix_headers, suffix_bytes) = send(&app, suffix_req).await;
    assert_eq!(suffix_status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(suffix_bytes.as_slice(), b"WXYZ");
    let total = pmtiles_payload.len();
    assert_eq!(
        suffix_headers
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()),
        Some(format!("bytes {}-{}/{total}", total - 4, total - 1).as_str())
    );

    // 7. Out-of-bounds range -> 416 with Content-Range: bytes */<len> and empty body.
    let oob_req = Request::builder()
        .method(Method::GET)
        .uri("/packs/merapi.pmtiles")
        .header(header::RANGE, "bytes=9999-10000")
        .body(Body::empty())
        .expect("build oob range request");
    let (oob_status, oob_headers, oob_bytes) = send(&app, oob_req).await;
    assert_eq!(oob_status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert!(oob_bytes.is_empty());
    assert_eq!(
        oob_headers
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok()),
        Some(format!("bytes */{total}").as_str())
    );

    // 8. Disallowed / traversal / wrong-case / unknown filenames -> 404.
    for bad_uri in [
        "/packs/unknown.pmtiles",
        "/packs/MERAPI.pmtiles",
        "/packs/merapi.json",
        "/packs/..%2FCargo.toml",
    ] {
        let (status, _, _) = get_bytes(&app, bad_uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "expected 404 for {bad_uri}");
    }

    // 9. GET /bff/v1/hazards/edge-blocks?region=merapi classifies the custom disk graph edges.
    let (eb_status, _, eb_body) = get_json(&app, "/bff/v1/hazards/edge-blocks?region=merapi").await;
    assert_eq!(eb_status, StatusCode::OK);
    let edge_blocks: EdgeBlockResponse =
        serde_json::from_value(eb_body).expect("valid EdgeBlockResponse");
    assert_eq!(edge_blocks.edges.len(), 2);
    assert_eq!(edge_blocks.edges[0].edge_id, "custom-blocked-edge");
    assert_eq!(
        edge_blocks.edges[0].routing_action,
        backend::models::snapshot::RoutingAction::HardBlock
    );
    assert_eq!(edge_blocks.edges[1].edge_id, "custom-clear-edge");
    assert_eq!(
        edge_blocks.edges[1].routing_action,
        backend::models::snapshot::RoutingAction::InfoOnly
    );
    assert_eq!(edge_blocks.summary.hard_blocked, 1);
    assert_eq!(edge_blocks.summary.soft_penalized, 0);
    assert_eq!(edge_blocks.summary.clear, 1);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
