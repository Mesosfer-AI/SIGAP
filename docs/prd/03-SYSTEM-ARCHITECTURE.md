# 03 — Arsitektur Sistem & Mesin Routing Offline-First (SIGAP-Rute)

Dokumen ini merinci arsitektur teknis end-to-end **SIGAP-Rute**, algoritma pemetaan poligon bahaya ke graf jalan (*Dynamic Hazard-Avoidance Routing*), struktur penyimpanan **IndexedDB** untuk ketahanan tanpa internet, serta rekomendasi *tech stack* yang realistis diselesaikan dalam sprint **72 jam**.

---

## 1. Gambaran Umum Arsitektur Sistem

SIGAP-Rute menerapkan arsitektur **Hybrid Edge-First**: seluruh pekerjaan berat pemanggilan API terautentikasi & transformasi geometri MAGMA dilakukan terpusat di **BFF Aggregator**, sedangkan rendering peta dan kalkulasi rute dieksekusi **100% di sisi klien (PWA)** agar konsisten baik saat online maupun saat jaringan mati total.

```mermaid
flowchart TD
    subgraph MAGMA["MAGMA Indonesia API (PVMBG / ESDM)"]
        M_AUTH["POST /api/login/stakeholder"]
        M_V2["/api/v2/** (VAR, VEN, VONA, Gerakan Tanah, Area, Visual, Press)"]
        M_CAP["/api/public/cap/* (Feed & CAP XML v1.2)"]
        M_GEO["/api/public/geohazard/* (my-location & WMS)"]
    end

    subgraph DATA_EXT["Sumber Peta & Evakuasi Dasar (Build-Time)"]
        OSM["OpenStreetMap (Graf Jalan & Kontur Wilayah Pilot)"]
        BPBD["Titik Evakuasi Sementara (TES / Posko BPBD)"]
    end

    subgraph BFF["Server BFF Aggregator & Cache (Rust: Axum + Tokio)"]
        SCHED["Tokio Poller + Token Manager (RwLock/Mutex)"]
        HE["Hazard Geometry Engine (Pure-Rust Haversine GeoJSON)"]
        PACK["Region Pack Builder (PMTiles + Road Graph JSON + TES)"]
        API_BFF["REST API (/bff/v1/hazards/snapshot & /bff/v1/reports)"]
    end

    subgraph PWA["SIGAP-Rute PWA (Browser / Smartphone Warga & Relawan)"]
        UI["UI MapLibre GL JS + Panel Peringatan + Simulator"]
        SW["Service Worker (Workbox App Shell & Tile Cache)"]
        IDB["IndexedDB / Dexie.js (PMTiles, Graf Jalan, Hazard Snapshot, Outbox)"]
        WW["Web Worker Router (Hybrid Dijkstra + A* + RBush)"]
    end

    M_AUTH --> SCHED
    M_V2 --> SCHED
    M_CAP --> SCHED
    SCHED --> HE --> API_BFF
    OSM --> PACK
    BPBD --> PACK
    M_GEO -. "Pra-validasi keamanan TES" .-> PACK
    M_GEO -. "Lookup GPS & WMS saat online" .-> UI

    API_BFF -->|"Unduh Snapshot Ringkas"| SW --> IDB
    PACK -->|"Unduh Offline Region Pack"| IDB
    IDB --> WW
    WW -->|"Rute Aman GeoJSON (< 500ms)"| UI
    UI -->|"Pin Laporan Putus (Outbox)"| IDB
```

---

## 2. Mesin Routing Penghindar Bahaya (*Dynamic Hazard-Avoidance Routing Engine*)

### 2.1 Mengapa Hybrid Dijkstra + A\* di Web Worker Klien?
- **Satu Graf & Satu Fungsi:** **Dijkstra** sejatinya adalah **A\*** dengan heuristik `h(n) = 0`. Keduanya memakai struktur graf yang **100% sama** di IndexedDB dan dapat diimplementasikan dalam **1 fungsi priority-queue (~80 baris)** di Web Worker.
- **Ukuran Graf Sangat Ringan:** Untuk 1 kawasan gunung api pilot (radius ~35–45 km di sekitar Merapi atau Semeru), graf jalan OSM yang telah disederhanakan (*contracted / non-intersections merged*) hanya berukuran **~2–5 MB (terkompresi gzip)** dan memuat ~15.000–40.000 segmen jalan (*edges*).
- **Performa Instan di Browser:** Di JavaScript Web Worker, **Dijkstra Multi-Target** selesai dalam **40–120 ms** dan **A\*** ke 1 tujuan selesai dalam **10–40 ms** (atau **1–20 ms** jika dikompilasi dari Rust ke WebAssembly pasca-MVP).
- **Perilaku Identik Online vs Offline:** Tidak perlu mesin routing eksternal (seperti OSRM/Valhalla yang berat dan tidak bisa memblokir jalan dinamis saat *Airplane Mode*). Satu kode routing yang sama menangani mode online, offline, maupun Simulator Juri.

### 2.2 Pipeline Pemblokiran Ruas Jalan Dinamis (Berbasis Waktu Tempuh)

Agar heuristik **A\*** selalu bersifat *admissible* (tidak pernah *overestimate*, menjamin rute paling optimal), seluruh biaya ruas (*edge cost*) diukur dalam **satuan waktu tempuh (`detik`)** berdasarkan kecepatan nominal kelas jalan (`road_speed_mps`):

$$\text{base\_cost}(e) = \frac{\text{length\_m}(e)}{\text{road\_speed\_mps}(e)}$$

Setiap kali `hazardSnapshots` baru diterima (dari BFF Rust, laporan relawan lokal, atau Mode Simulator), Web Worker menjalankan langkah berikut:

1. **Spatial Indexing (`RBush` / `Flatbush`):** Seluruh *bounding box* segmen jalan (`edges`) di wilayah pilot sudah diindeks di memori Web Worker saat Region Pack dimuat.
2. **Deteksi Interseksi Geometri (`Turf.js`):** Untuk setiap poligon bahaya aktif, ambil kandidat ruas jalan via `RBush` lalu lakukan uji potong presisi (`booleanIntersects`) antara polyline jalan dan poligon bahaya.
3. **Pemberian Bobot Biaya Jalan (*Dynamic Edge Weighting*):**

| Kategori Lapisan Bahaya | Sumber Data | Aksi Routing | Formula Biaya Ruas (*Edge Cost*, detik) |
| :--- | :--- | :--- | :--- |
| **Radius Eksklusi Aktif / Aliran Lahar / KRB III (Status III–IV)** | VAR, VEN, CAP `<circle>` | **`HARD_BLOCK`** | `Infinity` (Ruas diblokir total) |
| **Titik Gerakan Tanah / Longsor Aktif** | `ground-movement` buffer 300–500 m | **`HARD_BLOCK`** | `Infinity` (Ruas diblokir total) |
| **Laporan Jalan Putus Relawan / Simulasi** | `volunteerReportsOutbox` / Simulator | **`HARD_BLOCK`** | `Infinity` (Ruas diblokir total) |
| **Kerucut Sebaran Abu Vulkanik VONA (`ORANGE/RED`)** | VONA `vch_other` + `description` | **`SOFT_PENALTY`** | `base_cost * 5.0` (Dihindari kuat, tetap bisa dilewati jika tidak ada jalur keluar lain) |
| **Zona KRB II / Kerentanan Longsor Tinggi** | `my-location` / layer zonasi | **`SOFT_PENALTY`** | `base_cost * 2.5` (Prioritas lebih rendah dibanding zona aman) |
| **Preferensi Kelas Jalan Evakuasi (Aman)** | Tag OSM `highway` (`primary` ~13.9 m/s vs `residential` ~5.6 m/s) | **Preferensi Kecepatan** | `base_cost = length_m / road_speed_mps` (Jalan arteri/evakuasi otomatis lebih cepat daripada gang sempit) |

### 2.3 Strategi Hybrid: Dijkstra Multi-Target + A\* + Fallback *Escape-from-Hazard*

1. **Mode 1 — Tombol "EVAKUASI SEKARANG" (`targets.size > 1` → Dijkstra Multi-Target, `h = 0`):**
   - Sistem menyaring daftar TES/Posko di `shelters` dan mengeliminasi seluruh TES yang berada di dalam poligon `HARD_BLOCK`.
   - Menjalankan **1 kali Dijkstra** dari posisi warga tanpa perlu menebak target tunggal, lalu berhenti begitu **Top-3 TES aman tercepat** tercapai (`100%` optimal dalam satu sapuan).
2. **Mode 2 — Auto-Reroute ke 1 TES Terpilih (`targets.size === 1` → A\*):**
   - Ketika warga sudah menuju 1 TES dan muncul hambatan baru di depan (longsor, lahar, atau arah abu VONA berubah), tujuan tunggal sudah diketahui sehingga fungsi yang sama mengaktifkan heuristik *admissible* A\*:
     $$h(n) = \frac{\text{equirectangularDist\_m}(n, \text{goal})}{\text{max\_road\_speed\_mps}}$$
   - Hanya mengeksplorasi `10%–30%` node dibanding Dijkstra sehingga *re-routing* selesai jauh lebih cepat (`< 50 ms`).
3. **Fallback Darurat (*Escape-from-Hazard*):**
   - Jika titik `start` warga sudah telanjur berada **di dalam** poligon `HARD_BLOCK`, poligon tempat `start` berada diturunkan sementara dari `Infinity` menjadi penalti sangat tinggi (`× 100`) agar Dijkstra/A\* tetap menemukan jalan tercepat untuk **keluar dari zona bahaya** menuju area aman tanpa masuk ke zona bahaya lainnya.

```typescript
// Satu fungsi ringkas untuk Dijkstra Multi-Target (h=0) & A* (1 target)
function findSafeRoute(
  graph: RoadGraph,
  startNode: number,
  targetNodes: Set<number>,
  edgeMultipliers: Float32Array // Infinity = HARD_BLOCK, >1 = SOFT_PENALTY
): RouteResult | null {
  const useAStar = targetNodes.size === 1;
  const goalId = useAStar ? targetNodes.values().next().value : -1;
  const maxSpeedMps = graph.maxSpeedMps; // mis. 22.2 m/s (80 km/jam)

  // Binary Min-Heap dengan gScore (detik) & fScore = gScore + h
  // Jika !useAStar -> h = 0 (Dijkstra Multi-Target); berhenti saat 3 target ditemukan.
  // Jika useAStar  -> h = equirectangularDist(node, goalId) / maxSpeedMps.
}
```

---

## 3. Arsitektur Offline-First PWA & Manajemen Penyimpanan Lokal

### 3.1 Strategi Peta Vektor Offline (PMTiles + MapLibre GL JS)
- **Mengapa PMTiles:** Format **PMTiles** (*Protomaps*) membungkus seluruh tile vektor satu wilayah menjadi **1 file arsip tunggal**. Berbeda dengan ribuan file `.pbf` lepas yang membebani I/O browser, 1 file PMTiles (~15–30 MB untuk 1 kawasan kabupaten/gunung api) sangat mudah diunduh dengan satu progress bar, disimpan ke **IndexedDB** (sebagai `Blob` / `ArrayBuffer`), dan disajikan langsung ke **MapLibre GL JS** via custom protocol `pmtiles://` yang membaca *byte-range* langsung dari `Blob` lokal tanpa internet!
- **Layer Raster WMS PVMBG:** Saat online, lapisan resmi `/api/public/geohazard/map-layer/wms` ikut diaktifkan dan di-cache terbatas oleh Service Worker untuk memperkaya visualisasi KRB. Saat offline, seluruh lapisan bahaya tetap tajam karena poligon GeoJSON di IndexedDB digambar sebagai *vector source* native di MapLibre.

### 3.2 Skema IndexedDB (Menggunakan `Dexie.js`)

| Object Store (Tabel) | Primary Key & Index | Isi Data | Estimasi Ukuran |
| :--- | :--- | :--- | :--- |
| `regionPacks` | `region_id` | Metadata paket wilayah: nama, bbox, status unduh, versi, `downloaded_at`, total byte. | `< 10 KB` |
| `vectorTiles` | `region_id` | Blob file `.pmtiles` peta vektor dasar + font/sprite lokal MapLibre. | `15 – 35 MB` / wilayah |
| `roadGraphs` | `region_id` | Graf jalan OSM terkompresi (daftar `nodes`, `edges` dengan `highway_type`, panjang, koordinat polyline). | `2 – 6 MB` / wilayah |
| `hazardSnapshots` | `region_id`, `generated_at` | Payload **Unified Hazard Snapshot** terbaru dari BFF + cache poligon GeoJSON siap pakai. | `50 – 250 KB` |
| `shelters` | `shelter_id`, `*region_id` | Daftar TES/Posko resmi, kapasitas, fasilitas, dan hasil pra-validasi `my-location`. | `< 50 KB` |
| `volunteerReportsOutbox` | `local_id`, `sync_status` | Laporan jalan terputus yang diinput relawan saat offline (`pending` → `synced`) + TTL lokal. | `< 1 MB` |
| `appMeta` | `key` | State UI terakhir, rute aktif tersimpan, preferensi panduan suara, log simulasi demo. | `< 10 KB` |

### 3.3 Strategi Service Worker (Workbox) & Storage Persistence
- **App Shell (`Precache`):** Seluruh file HTML, JS bundle, CSS, Web Worker routing, ikon marker, dan sprite MapLibre di-precache saat instalasi PWA pertama kali (`vite-plugin-pwa`).
- **API & Snapshot (`NetworkFirst` dengan timeout 3–4 detik):** Saat sinyal lemah (*flaky 2G*), aplikasi tidak menunggu hingga timeout 30 detik; dalam 3 detik gagal, ia segera jatuh ke data IndexedDB.
- **Persistent Storage:** Saat pengguna menekan *"Unduh Paket Offline"*, aplikasi memanggil `navigator.storage.persist()` agar browser tidak menghapus cache PMTiles/IndexedDB saat ruang penyimpanan ponsel menipis.

---

## 4. Alur Data Utama (*Sequence Diagrams*)

### 4.1 Alur Sinkronisasi & Persiapan Paket Offline (Saat Ada Sinyal)

```mermaid
sequenceDiagram
    actor User as "Warga / Relawan"
    participant PWA as "SIGAP-Rute PWA"
    participant IDB as "IndexedDB (Dexie)"
    participant BFF as "Server BFF (Rust Axum)"
    participant MAGMA as "MAGMA API (PVMBG)"

    Note over BFF,MAGMA: "Polling terjadwal di latar belakang"
    BFF->>MAGMA: "GET /api/public/cap/feed & /api/v2/* (Bearer)"
    MAGMA-->>BFF: "Data VAR, VEN, VONA, Gerakan Tanah"
    BFF->>BFF: "Bangun Unified Hazard Snapshot GeoJSON"

    User->>PWA: "Pilih Wilayah & Klik Unduh Paket Offline"
    PWA->>BFF: "GET /bff/v1/regions/merapi/pack (PMTiles + Graf OSM + TES)"
    BFF-->>PWA: "Stream Bundle (~25 MB)"
    PWA->>BFF: "GET /bff/v1/hazards/snapshot?region=merapi"
    BFF-->>PWA: "Hazard Snapshot GeoJSON Terbaru"
    PWA->>IDB: "Simpan PMTiles, Road Graph, TES, Hazard Snapshot"
    IDB-->>PWA: "OK (Status: Siap Offline)"
    PWA-->>User: "Tampilkan Indikator Siap Offline 100%"
```

### 4.2 Alur Evakuasi & Auto-Rerouting Saat Jaringan Mati Total (*Airplane Mode*)

```mermaid
sequenceDiagram
    actor User as "Warga / Relawan"
    participant PWA as "UI MapLibre + Audio"
    participant WW as "Web Worker Router"
    participant IDB as "IndexedDB (Offline)"

    User->>PWA: "Klik EVAKUASI SEKARANG (Perangkat Offline)"
    PWA->>IDB: "Baca Road Graph + TES + Hazard Snapshot terakhir"
    IDB-->>WW: "Kirim Graf & Poligon Bahaya"
    WW->>WW: "Blokir edge terdampak & hitung Dijkstra Multi-Target (Top-3 TES)"
    WW-->>PWA: "Rute Awal ke TES Aman A (GeoJSON + Turn-by-Turn)"
    PWA-->>User: "Render Peta Vektor Lokal + Suara Panduan"

    Note over User,PWA: "Skenario: Relawan lapor longsor / Simulator picu erupsi"
    User->>PWA: "Tandai Jalan Putus di Depan (atau Aktifkan Skenario Longsor)"
    PWA->>IDB: "Simpan blokir baru ke volunteerReportsOutbox (pending)"
    PWA->>WW: "Kirim delta poligon blokir baru"
    WW->>WW: "Re-weight edge & hitung ulang A* ke TES terpilih (< 50ms)"
    WW-->>PWA: "Rute Alternatif Baru ke TES Aman B"
    PWA-->>User: "Banner: Jalur Dialihkan + Update Peta & Panduan Suara"
```

---

## 5. Rekomendasi Tech Stack Realistis untuk Sprint 72 Jam

Seluruh pilihan teknologi di bawah dipilih berdasarkan **kecepatan integrasi di hackathon** dan **kematangan dukungan offline browser**:

| Lapisan | Teknologi Direkomendasikan | Alasan Pemilihan untuk Sprint 72 Jam |
| :--- | :--- | :--- |
| **Frontend Framework** | **React 18 + TypeScript + Vite** | Ekosistem cepat, type-safe untuk struktur payload MAGMA yang kompleks, hot-reload instan. |
| **PWA & Service Worker** | **`vite-plugin-pwa` (Workbox)** | Otomatis menghasilkan manifest, precache App Shell, dan strategi caching offline dalam hitungan menit. |
| **Peta & Rendering Vektor** | **MapLibre GL JS** + **`pmtiles`** | Open-source penuh (tanpa API key berbayar), mendukung custom protocol `pmtiles://` offline dan layer GeoJSON dinamis. |
| **Penyimpanan Lokal** | **Dexie.js** (wrapper IndexedDB) | API berbasis Promise yang sangat bersih untuk menyimpan Blob PMTiles, graf jalan, snapshot, dan antrean outbox. |
| **Mesin Geometri & Routing** | **`@turf/turf` + `rbush` + Hybrid Dijkstra Multi-Target / A\*** di Web Worker | Tidak butuh backend routing eksternal; 1 fungsi priority-queue (~80 baris) menyelesaikan Dijkstra Multi-Target & A\* `< 120 ms` (opsional upgrade ke **Rust → WASM** via `wasm-pack` pasca-MVP). |
| **Komponen UI & Styling** | **Tailwind CSS + Lucide Icons** | Cepat membangun antarmuka kontras tinggi, responsif mobile-first, dan banner status darurat. |
| **Panduan Suara Offline** | **Web Speech API (`window.speechSynthesis`)** | Bawaan browser tanpa paket audio eksternal; mendukung suara Bahasa Indonesia (`id-ID`) saat offline di banyak perangkat Android/Chrome. |
| **Backend BFF** | **Rust (`axum` + `tokio` + `reqwest` + `serde_json` + `quick-xml` + `regex` + `ammonia` + `html-escape` + `geojson` + `tower-http`)** | Hemat RAM (~15–30 MB), bebas *cold start*, concurrency async aman untuk token manager (`tokio::sync::Mutex`), serta generator lingkaran/sektor **Haversine murni** tanpa C-binding `libgeos`. |
| **Persiapan Data OSM (Pra-Sprint)** | **Rust CLI (`osmpbf` + `petgraph`)** atau Overpass/Geofabrik extract + `pmtiles` CLI | Memproses `.osm.pbf` wilayah pilot menjadi `graph.json` kompak (`nodes` + `edges` + kecepatan jalan) dan 1 file `.pmtiles` jauh lebih cepat sebelum demo. |
| **Deployment** | **Frontend:** Vercel / Cloudflare Pages (HTTPS wajib untuk PWA & GPS) · **BFF Rust:** Fly.io / Railway / Render (Docker multi-stage) | Deploy otomatis via Git push, langsung menyediakan sertifikat HTTPS valid untuk instalasi PWA di HP juri. |

---

## 6. Blueprint Modul & Kontrak REST API Backend Rust (`Axum`)

### 6.1 Struktur Folder `apps/bff/`
```text
apps/bff/
├── Cargo.toml
├── Dockerfile               # Multi-stage rust:1.83-slim -> debian:bookworm-slim (~25 MB)
└── src/
    ├── main.rs              # Bootstrap Axum router, CORS/gzip Tower layers, Tokio background poller
    ├── config.rs            # Env loader: MAGMA_BASE_URL, MAGMA_APP_ID, MAGMA_SECRET_KEY
    ├── state.rs             # AppState: Arc<RwLock<SnapshotCache>>, Arc<Mutex<TokenStore>>, DashMap laporan
    ├── magma/
    │   ├── auth.rs          # Login /api/login/stakeholder + single-flight tokio::sync::Mutex + Retry-After
    │   ├── client.rs        # HTTP client reqwest dengan timeout & rate-limit backoff
    │   ├── cap.rs           # Parser Atom feed & CAP v1.2 XML (quick-xml)
    │   └── normalizer.rs    # Adapter 6 envelope JSON MAGMA (CF-07) pakai Option<T> / serde_json::Value
    ├── hazard/
    │   ├── parser.rs        # Regex radius/sektor VAR & VEN + parser anomali VONA (CF-02) + sanitasi HTML (ammonia)
    │   ├── geometry.rs      # Pure-Rust Haversine destination-point -> Polygon GeoJSON (circle, sector, buffer)
    │   └── snapshot.rs      # Builder Unified Hazard Snapshot per region (Merapi / Semeru)
    └── routes/
        ├── health.rs        # GET /bff/v1/health (status token, sisa kuota harian estimasi, umur cache)
        ├── hazards.rs       # GET /bff/v1/hazards/snapshot?region=merapi
        ├── regions.rs       # GET /bff/v1/regions & GET /bff/v1/regions/:id/pack (PMTiles + graph.json + TES)
        ├── reports.rs       # POST & GET /bff/v1/reports (antrean laporan jalan putus relawan)
        └── wms_proxy.rs     # Opsional GET /bff/v1/wms (proxy cache tile PVMBG jika CORS diblokir browser)
```

### 6.2 Crate Kunci & Catatan Implementasi Defensif
- **Core Async & Web:** `axum`, `tokio` (`full`), `tower-http` (`cors`, `compression-gzip`, `trace`).
- **HTTP & Parsing MAGMA:** `reqwest` (`rustls-tls`, `json`), `serde`, `serde_json`, `quick-xml`, `chrono`, `regex`.
- **Sanitasi & Geometri Pure-Rust:** `ammonia` + `html-escape` (bersihkan markup Word `CF-08`), `geojson` (output standar RFC 7946 tanpa ketergantungan C `libgeos`).
- **Pola Wajib `serde` Defensif (`CF-06`, `CF-07`):** Gunakan `#[serde(default)]` dan `Option<T>` secara luas (atau parse lewat `serde_json::Value` di `normalizer.rs`), karena endpoint MAGMA menggunakan **6 bentuk envelope berbeda** dan beberapa field (`kerentanan`, `rekomendasi`, `captured_at`) sering bernilai `null`.

### 6.3 Kontrak Endpoint Internal BFF (`/bff/v1/*`)

| Method & Path | Query / Body | Respons Utama | Konsumen & Caching PWA |
| :--- | :--- | :--- | :--- |
| `GET /bff/v1/health` | — | Status server, `last_sync_at`, status token MAGMA (`valid`/`backoff`), status scheduler | Monitoring & panel debug BFF |
| `GET /bff/v1/hazards/snapshot` | `?region=merapi` (`merapi` \| `semeru`) | JSON **Unified Hazard Snapshot** (GeoJSON `HARD_BLOCK`/`SOFT_PENALTY`, ringkasan VAR/VEN/VONA, CCTV, Laporan Khusus) | Service Worker `NetworkFirst` (timeout 3s) → simpan ke IndexedDB `hazardSnapshots` |
| `GET /bff/v1/regions` | — | Daftar region pilot yang tersedia (`region_id`, nama, `bbox`, versi, ukuran byte PMTiles & graf) | Layar *Manajer Paket Peta Offline* |
| `GET /bff/v1/regions/:id/pack` | `:id` (`merapi` \| `semeru`) | Stream/manifest aset paket offline (`*.pmtiles`, `graph.json.gz`, `shelters.json`) | Disimpan ke IndexedDB (`vectorTiles`, `roadGraphs`, `shelters`) |
| `POST /bff/v1/reports` | JSON `{local_id, region_id, lat, lng, category, note, reported_at}` | `{accepted: true, report_id, status: "unverified_volunteer"}` | Dipanggil otomatis oleh Background Sync dari `volunteerReportsOutbox` |
| `GET /bff/v1/reports` | `?region=merapi` | Daftar laporan jalan putus relawan aktif di wilayah pilot (terpisah dari data resmi PVMBG) | Digabung opsional di peta saat online dengan badge **"Laporan Relawan"** |
| `GET /bff/v1/wms` *(opsional)* | Forward query WMS (`layers`, `bbox`, `srs`, `styles=`, dll) | Stream PNG tile dari `/api/public/geohazard/map-layer/wms` dengan `Cache-Control: public, max-age=3600` | Hanya diaktifkan jika browser terkena blokir CORS dari server PVMBG |
