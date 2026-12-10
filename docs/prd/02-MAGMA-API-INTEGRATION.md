# 02 — Spesifikasi Integrasi MAGMA Open API v2

Dokumen ini memetakan secara presisi seluruh endpoint dari koleksi resmi **MAGMA - OPEN API v2 (Public)** (`https://vsi.esdm.go.id/data`, referensi lengkap di [magma-openapi-v2.postman_collection.json](../magma-openapi-v2.postman_collection.json)) yang diperlukan untuk membangun **SIGAP-Rute**, lengkap dengan strategi autentikasi, manajemen kuota rate limit, mitigasi anomali payload, dan pipeline konversi data menjadi poligon penghindar jalan.

---

## 1. Prinsip Arsitektur Konsumsi API (Mengapa Wajib BFF)

PWA pengguna **tidak boleh** memanggil endpoint `/api/login/stakeholder` atau `/api/v2/**` secara langsung dari browser karena empat alasan teknis nyata dari spesifikasi MAGMA API:

1. **Keamanan Kredensial:** Endpoint login membutuhkan `app_id` dan `secret_key` milik tim/institusi. Menaruhnya di kode JavaScript klien berarti membocorkan kredensial publik.
2. **Batas Login Sangat Ketat:** `POST /api/login/stakeholder` hanya mengizinkan **1 login sukses per jam** (dan maksimal 10 gagal/jam) per `app_id`. Jika 50 pengguna atau sesi browser me-refresh halaman dan memanggil login, seluruh tim langsung terkena blokir HTTP `429`.
3. **Batas Kuota Harian `/api/v2/**`:** Seluruh endpoint `/api/v2/**` berbagi kuota **60 request/menit** dan **5.000 request/hari** per `app_id` (reset pada `00:00 UTC` / `07:00 WIB`).
4. **Kebutuhan Pra-Pemrosesan Geometri & CORS:** Data MAGMA perlu digabungkan, di-parse (seperti angka radius pada teks rekomendasi VAR/VEN dan arah angin pada VONA), serta dikompilasi menjadi satu payload **Unified Hazard Snapshot** yang ringan untuk diunduh dan disimpan di **IndexedDB** browser.

> [!IMPORTANT]
> **Pola Wajib:** Seluruh kredensial dan pemanggilan `/api/v2/**` dipusatkan pada **Backend-for-Frontend (BFF) Aggregator** dengan cache TTL di memori/Redis. Ratusan atau ribuan klien PWA hanya mengunduh satu file snapshot statis/cache dari BFF, sehingga penggunaan kuota harian ke server PVMBG tetap sangat hemat dan stabil.

---

## 2. Autentikasi, Endpoint Publik & Anggaran Rate Limit

### 2.1 Ringkasan Skema Auth & Rate Limit Resmi MAGMA

| Kelompok Endpoint | Skema Auth | Batas Rate Limit Resmi | Perlakuan di SIGAP-Rute |
| :--- | :--- | :--- | :--- |
| `POST /api/login/stakeholder` | Query `app_id` & `secret_key` | **1 sukses/jam**, **10 gagal/jam** per `app_id` | Dipanggil **hanya oleh BFF** saat startup atau saat token expired/401. Token disimpan aman di server (berlaku sesuai `expired_at` langganan `app_id`). |
| `/api/v2/**` (Geohazard API) | `Authorization: Bearer {token}` | **60 req/menit**, **5.000 req/hari** per `app_id` (reset 00:00 UTC) | Dipanggil terjadwal oleh BFF Scheduler dengan Cache TTL (`5–60 menit` tergantung volatilitas data). |
| `/api/public/cap/*` (CAP XML) | **Tanpa Auth (`noauth`)** | Tidak memotong kuota `/api/v2` | Digunakan untuk deteksi perubahan cepat (*lightweight trigger*) VONA & VEN terbaru. |
| `/api/public/geohazard/my-location` | **Tanpa Auth (`noauth`)** | **60 req/detik per IP** (`lat: -11.5..6.5`, `lng: 94.5..141.5`) | Boleh dipanggil BFF untuk pra-validasi daftar TES, atau langsung oleh PWA saat online untuk cek posisi GPS warga (dengan debounce). |
| `/api/public/geohazard/map-layer/*` | **Tanpa Auth (`noauth`)** | Cache GeoWebCache (wajib tile grid-aligned) | Dirender langsung sebagai raster layer di MapLibre saat online & di-cache ringan oleh Service Worker. |

### 2.2 Estimasi Anggaran Kuota Harian BFF (Aman di Bawah 5.000 req/hari)

| Tugas Polling BFF | Endpoint | Frekuensi | Estimasi Req/Hari |
| :--- | :--- | :--- | ---: |
| Cek master gunung api & status | `GET /api/v2/volcano/list` | Tiap 30 menit | 48 |
| Sync VAR terbaru | `GET /api/v2/volcano/var` | Tiap 15 menit | 96 |
| Sync VEN terbaru | `GET /api/v2/volcano/ven/latest` | Tiap 5 menit | 288 |
| Sync VONA terbaru | `GET /api/v2/volcano/vona` | Tiap 5 menit | 288 |
| Sync Gerakan Tanah terbaru | `GET /api/v2/ground-movement` | Tiap 15 menit | 96 |
| Sync Visual CCTV (opsional) | `GET /api/v2/volcano/visual` | Tiap 30 menit | 48 |
| Sync Laporan Khusus anti-hoaks | `GET /api/v2/press-release` | Tiap 60 menit | 24 |
| **Total Estimasi Normal** | — | — | **~888 req/hari (< 18% kuota)** |

*Tip Optimasi:* BFF cukup memantau `GET /api/public/cap/feed` (tanpa kuota `/api/v2`) tiap 1–2 menit; hanya jika `<updated>` atau entry VONA/VEN berubah barulah BFF me-refresh endpoint `/api/v2/volcano/ven/latest` atau `/api/v2/volcano/vona` secara on-demand.

---

## 3. Daftar Lengkap Endpoint yang Dibutuhkan

Dari total **44 endpoint** pada Postman Collection, **13 endpoint Tier 1** wajib dipakai untuk fungsi inti SIGAP-Rute, **6 endpoint Tier 2** memperkaya UX posko & manajemen wilayah offline, dan sisanya masuk **Tier 3 (Phase 2)**.

### 3.1 Tier 1 — Wajib / Core MVP (13 Endpoint)

| # | Nama di Collection | Method & Path | Auth | Interval / Cara Pakai | Field Kunci yang Diekstrak | Peran di SIGAP-Rute |
| :-: | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | **Login** | `POST /api/login/stakeholder` | Query `app_id`, `secret_key` | Sekali di BFF hingga `expired_at` | `token`, `type`, `days_remaining`, `expired_at` | Mendapatkan Bearer JWT untuk seluruh endpoint `/api/v2/**`. |
| 2 | **Daftar Gunung Api Aktif** | `GET /api/v2/volcano/list` | Bearer | Cache 30 menit (BFF) | `ga_code`, `smithsonian_id`, `ga_nama_gapi`, `ga_lat_gapi`, `ga_lon_gapi`, `ga_elev_gapi`, `ga_status` (`1–4`), `has_vona` | Master daftar gunung api di peta, koordinat pusat radius, dan level aktivitas (`1` Normal s.d. `4` Awas). |
| 3 | **Daftar Laporan (VAR)** | `GET /api/v2/volcano/var` *(atau `.../var/:code`)* | Bearer | Cache 15 menit (BFF) | `gunung_api.{code,nama,status,koordinat}`, `laporan_terakhir.{noticenumber,tanggal,klimatologi.deskripsi,rekomendasi}` | Ekstraksi radius bahaya resmi dari `rekomendasi` (mis. *"radius 2 km dan 3 km sektor selatan"*) & arah angin dari `klimatologi.deskripsi`. |
| 4 | **Kejadian Letusan Terkini (VEN)** | `GET /api/v2/volcano/ven/latest` *(+ `/api/v2/volcano/ven`)* | Bearer | Cache 5 menit (BFF) | `id`, `code_ga`, `nama_gunung_api`, `latitude`, `longitude`, `tingkat_aktivitas`, `rekomendasi`, `iso_datetime` | Pemicu perluasan blokir darurat saat erupsi baru terjadi (mis. sektor Besuk Kobokan 13–17 km di Semeru / radius puncak 5 km). |
| 5 | **Daftar VONA / VONA Terkini** | `GET /api/v2/volcano/vona` *(+ `.../vona/latest`)* | Bearer | Cache 5 menit (BFF) | `uuid`, `noticenumber`, `code_id`, `smithsonian_id`, `cu_code` (`GREEN/YELLOW/ORANGE/RED`), `vch_other`, `vch_summit`, `vch_asl`, `description`, `volcano_information.{latitude,longitude,elevation}`, `issued_utc` | Membentuk poligon kerucut sebaran abu vulkanik (`SOFT_PENALTY` pada ruas jalan terdampak abu & peringatan masker). |
| 6 | **Daftar Tanggapan Gerakan Tanah** | `GET /api/v2/ground-movement` | Bearer | Cache 15 menit (BFF) | `data[].{id,judul,latitude,longitude,iso_datetime,provinsi,kabupaten_kota,kecamatan,kerentanan,rekomendasi}` | Titik koordinat longsor/gerakan tanah terbaru untuk langsung memblokir ruas jalan di sekitarnya (`HARD_BLOCK` buffer). |
| 7 | **Cari Tanggapan Kejadian & Detail** | `GET /api/v2/ground-movement/filter` *(+ `.../ground-movement/:id`)* | Bearer | On-demand saat sinkronisasi region (`start_date`, `end_date`, `province_id`, `city_id`) | Filter kejadian di wilayah pilot + detail `laporan.{tingkat_kerentanan,deskripsi,foto_kejadian}`, `rekomendasi` | Memastikan titik longsor dalam rentang hari aktif wilayah pilot ikut dimuat beserta detail tingkat kerentanan untuk panel relawan. |
| 8 | **Geohazard Location Awareness** | `GET /api/public/geohazard/my-location?lat={lat}&lng={lng}` | `noauth` | On-demand online (debounce 500ms) + pra-validasi TES di BFF | `provinsi`, `kab_kota`, `volcano.{namobj,indga,remark}`, `volcano_advisory`, `ground_movement.{unsur,keterangan}`, `earthquake`, `tsunami` | Mengecek apakah posisi GPS warga & kandidat Titik Kumpul Aman (TES) berada di zona KRB I–III atau kerentanan gerakan tanah `Tinggi`. |
| 9 | **WMS Layer** | `GET /api/public/geohazard/map-layer/wms` | `noauth` | Tile client (saat online / cached) | Parameter wajib: `service=WMS`, `request=GetMap`, `layers`, `styles=`, `format=image/png`, `transparent=true`, `version=1.1.1`, `tiled=true`, `srs=EPSG:3857`, `bbox` | Overlay raster resmi GeoServer PVMBG (zonasi KRB/gerakan tanah) di atas peta MapLibre saat online. |
| 10 | **Workspaces & Layers** | `GET /api/public/geohazard/map-layer/layers` | `noauth` | Startup BFF / Admin config | `data.workspaces`, `data.layers` | Discovery daftar workspace & layer GeoServer aktif yang tersedia untuk kredensial/institusi. |
| 11 | **CAP Feed (Atom XML)** | `GET /api/public/cap/feed` | `noauth` | Polling cepat 1–2 menit (BFF) | `<entry><id>`, `<title>`, `<updated>` (URN `urn:magma:ven:{uuid}` / `vona`) | Trigger cepat pendeteksi VONA/VEN baru tanpa mengonsumsi kuota `/api/v2`. |
| 12 | **CAP VONA Detail** | `GET /api/public/cap/vona/:noticeNumber` *(atau `.../latest/:smithsonianId`)* | `noauth` | Saat feed mendeteksi VONA baru | `<severity>`, `<expires>`, `<description>`, `<parameter> ash_height_m`, `<area><circle>` | Data peringatan CAP standar internasional + tinggi kolom abu bersih (`ash_height_m`) + lingkaran area `<circle>`. |
| 13 | **CAP VEN Detail** | `GET /api/public/cap/ven/:uuid` | `noauth` | Saat feed mendeteksi VEN baru | `<severity>`, `<expires>`, `<description>`, `<instruction>`, `<area><circle>` | Teks `<instruction>` evakuasi resmi siap tampil & lingkaran `<area><circle>` (format `lat,lon radius_km`). |

### 3.2 Tier 2 — Pendukung & Pengayaan MVP (6 Endpoint)

| # | Nama di Collection | Method & Path | Auth | Peran di SIGAP-Rute |
| :-: | :--- | :--- | :--- | :--- |
| 14 | **Daftar Provinsi** | `GET /api/v2/area/provinces` | Bearer | Dropdown pemilihan provinsi pada halaman *Offline Region Pack* & filter longsor. |
| 15 | **Daftar Kabupaten dan Kota** | `GET /api/v2/area/provinces/:province_id/cities` | Bearer | Dropdown kabupaten/kota (mis. `3273` Bandung, `3508` Lumajang) untuk manajemen wilayah & filter. |
| 16 | **Daftar Kecamatan** | `GET /api/v2/area/cities/:city_id/districts` | Bearer | Identifikasi kecamatan terdampak di panel posko & detail zona bahaya lokal. |
| 17 | **Visual Monitoring** *(+ Visual by ID)* | `GET /api/v2/volcano/visual` *(+ `.../visual/:id/detail`)* | Bearer | Menampilkan snapshot foto CCTV/IRCAM/Thermal terakhir pos pengamatan (parameter `?volcano_code=SMR&page=0&size=10`) di panel verifikasi relawan. |
| 18 | **Daftar Laporan Khusus** *(+ Detail)* | `GET /api/v2/press-release` *(+ `.../press-release/:route`)* | Bearer | Menampilkan siaran pers resmi & **klarifikasi video/kabar hoaks** dari PVMBG di panel berita/peringatan agar warga tidak termakan disinformasi. |
| 19 | **Dashboard Tingkat Aktivitas Gunung Api** | `GET /api/v2/geohazard-dashboard/gunung-api` *(atau `/api/v2/volcano/list/status`)* | Bearer | Ringkasan agregat nasional jumlah gunung Level I–IV untuk layar beranda/overview cepat. |

### 3.3 Tier 3 — Opsional / Phase 2 (25 Endpoint Lainnya)

Sisa endpoint pada collection tidak dibutuhkan pada sprint 72 jam dan sengaja ditunda agar arsitektur fokus pada **navigasi evakuasi dinamis & offline-first**:
- **Gempa Bumi & Tsunami** (`/api/v2/earthquake-tsunami*` — 4 endpoint): Kajian geologi gempa bersifat pasca-kejadian tekstual, kurang cocok untuk pemblokiran jalan dinamis tanpa peta patahan/guncangan real-time. Dapat ditambahkan di Phase 2 sebagai feed informasi + cek zona gempa di `my-location`.
- **Seismik Helicorder** (`/api/v2/volcano/helicorder*` — 2 endpoint): Rekaman seismogram gambar teknis untuk pengamat ahli, tidak langsung dipakai warga saat evakuasi.
- **Endpoint Detail/Filter Historis Tambahan** (`var/filter`, `var/:code/:noticenumber`, `ven/:id`, `ven/filter`, `vona/:uuid`, `vona/filter`, `ground-movement/latest`, `volcano/list/status-date`, `home/esdm`, `geohazard-dashboard/rektek`, `geohazard-dashboard/statistics`): Hanya diperlukan untuk fitur analitik historis atau arsip laporan pasca-bencana.

---

## 4. Pipeline Transformasi Data MAGMA → Poligon Bahaya

> [!WARNING]
> **Fakta Penting API:** MAGMA Open API v2 menyediakan titik koordinat, radius tekstual dalam rekomendasi, lingkaran CAP, lookup titik `my-location`, serta tile raster WMS — **bukan** poligon vektor GeoJSON siap pakai untuk memotong jalan. Oleh karena itu, komponen inti nilai tambah **SIGAP-Rute** adalah *Hazard Geometry Engine* di BFF yang mengubah respons MAGMA menjadi poligon GeoJSON terstandar.

### 4.1 Zona KRB & Radius Eksklusi Gunung Api (`HARD_BLOCK`)
1. **Ambil koordinat puncak** dari `volcano/list` (`ga_lat_gapi`, `ga_lon_gapi`, `ga_status`).
2. **Ekstrak radius numerik dari teks `rekomendasi`** di `volcano/var` atau `volcano/ven/latest` (dan `<instruction>` CAP VEN) menggunakan *regex extractor* di BFF, misalnya:
   - Pola `"radius\s+(\d+(?:[.,]\d+)?)\s*km"` → lingkaran eksklusi pusat kawah (contoh nyata pada `SMR`: `5 km`; pada `IBU`: `2 km`; pada `LEW`: `2 km`).
   - Pola `"sektor\s+([a-z\s,dan]+).*?(\d+(?:[.,]\d+)?)\s*km"` → poligon **sektor/irisan lingkaran** (contoh nyata pada `SMR`: sektor tenggara Besuk Kobokan `13 km`–`17 km`; pada `IBU`: sektor utara `3.5 km`; pada `LEW`: selatan–tenggara `3 km`).
3. **Fallback & Cross-Check CAP:** Gunakan `<area><circle>` pada CAP XML (`lat,lon radius_km`) jika tersedia, atau radius default aman berdasarkan `ga_status` jika parser tidak menemukan angka (mis. Level IV Awas = `5 km`, Level III Siaga = `3 km`, Level II Waspada = `1.5 km` sebagai zona waspada).
4. **Sifat Blokir:** Seluruh jalan di dalam radius eksklusi aktif (`ga_status >= 3` atau hasil VEN terbaru) diberi status **`HARD_BLOCK`**.

### 4.2 Kerucut Sebaran Abu Vulkanik dari VONA (`SOFT_PENALTY`)
1. **Ekstrak arah pergerakan abu** dari field `vch_other` atau `description` (dan `laporan_terakhir.klimatologi.deskripsi` di VAR sebagai cadangan arah angin) ke sudut kompas (`north` = `0°`, `northeast` = `45°`, `east` = `90°`, `southeast` = `135°`, `south` = `180°`, `southwest` = `225°`, `west` = `270°`, `northwest` = `315°`). Contoh nyata pada VONA Semeru `2026SMR2280`: `"Ash cloud moving to south."` → `180°`.
2. **Penanganan Anomali Payload VONA (Wajib!):**

> [!CAUTION]
> **Temuan Anomali Nyata pada Payload VONA:** Pada contoh respons `GET /api/v2/volcano/vona` (`noticenumber: 2026SMR2280`), field `vch_summit` berisi `2876.0` dan `vch_asl` berisi `800`, padahal teks `description` berbunyi `"4476 M above sea level or ... 800 M above summit"` (karena elevasi puncak Semeru `3676 m`, maka `800 m` adalah tinggi kolom di atas puncak, sedangkan `3676 + 800 = 4476 m` di atas permukaan laut). **Jangan percaya mentah-mentah angka `vch_summit`/`vch_asl` tanpa validasi!**
>
> **Aturan Parser BFF:**
> 1. Prioritaskan angka kolom abu dari `<parameter><valueName>ash_height_m</valueName>` pada endpoint CAP (`GET /api/public/cap/vona/:noticeNumber`) atau parsing regex `(\d+)\s*M\s*\)\s*above summit` dari `description`.
> 2. Jika hanya memakai JSON VONA dan `vch_asl < volcano_information.elevation`, perlakukan `vch_asl` sebagai *tinggi di atas puncak* (`height_above_summit`) dan hitung ulang `asl = elevation + height_above_summit`.

3. **Bentuk Poligon Kerucut Abu:** Jika `cu_code` bernilai `ORANGE` atau `RED` dan terdeteksi arah pergerakan abu (atau `height_above_summit > 0`), hasilkan poligon *sector wedge* (sudut bukaan `±30°` atau `±45°` dari azimuth angin, panjang jangkauan berdasarkan tinggi kolom abu, mis. `8–20 km` untuk abu 500–2000 m, atau `5 km` default jika tidak teramati namun status `ORANGE`/`RED`).
4. **Sifat Blokir:** Ruas jalan di dalam kerucut abu diberi **`SOFT_PENALTY` (`cost = 4x–6x`)** agar mesin routing memilih rute memutar menghindari hujan abu tebal, namun tetap dapat dipakai sebagai jalan keluar terakhir bila tidak ada jalur lain (dengan peringatan masker/kacamata).

### 4.3 Buffer Titik Gerakan Tanah / Longsor (`HARD_BLOCK`)
1. Ambil daftar kejadian terbaru dari `GET /api/v2/ground-movement` dan `GET /api/v2/ground-movement/filter` untuk jendela waktu aktif (mis. **30 hari terakhir** atau yang berstatus aktif pada wilayah pilot).
2. Buat poligon buffer di sekitar `(latitude, longitude)`:
   - Jika laporan merupakan tanggapan kejadian bencana longsor (*bencana gerakan tanah*), buat buffer **`HARD_BLOCK`** radius **300 m – 500 m** untuk memutus segmen jalan di titik kejadian (catatan: pemeriksaan *calon lahan relokasi* yang tidak menutup jalan eksisting dapat ditandai sebagai penanda informasi/kuning, bukan blokir jalan, berdasarkan kata kunci pada `judul`/`deskripsi`).
3. Tambahkan layer zona kerentanan gerakan tanah `unsur == "Tinggi"` dari hasil lookup `my-location` pada grid/titik jalan strategis sebagai **`SOFT_PENALTY` (`cost = 2x`)** saat curah hujan tinggi.

### 4.4 Aturan Tampilan `volcano_advisory` (`my-location`)

> [!IMPORTANT]
> Pada endpoint `GET /api/public/geohazard/my-location`, field `volcano` berisi zona **KRB I–III** resmi (`indga: 1–3`), sedangkan field `volcano_advisory` (`indga: 0`) adalah layer pemodelan provisional (contoh: *"Pemodelan Lahar"*, *"Prakiraan Rombakan"*). Sesuai aturan dokumentasi PVMBG: **tampilkan `remark` lengkapnya (yang memuat disclaimer *"survei deliniasi akurat masih berlangsung"*) dan dilarang keras melabelinya sebagai tingkat KRB resmi.**

---

## 5. Skema JSON Unified Hazard Snapshot (Kontrak BFF → PWA)

PWA mengunduh satu payload ringkas ini dari BFF (`GET /bff/v1/hazards/snapshot?region=merapi`) dan menyimpannya ke `IndexedDB` (`hazardSnapshots` store):

```json
{
  "snapshot_id": "merapi-2026-12-12T10:15:00Z",
  "region_id": "merapi",
  "generated_at": "2026-12-12T10:15:00Z",
  "source": "MAGMA Indonesia Open API v2 (PVMBG)",
  "volcano_summary": {
    "ga_code": "MER",
    "smithsonian_id": 263250,
    "name": "Merapi",
    "status_level": 3,
    "status_label": "Level III (Siaga)",
    "vona_color": "ORANGE",
    "last_var_noticenumber": "202612120600",
    "official_recommendations": [
      "Potensi bahaya saat ini berupa guguran lava dan awanpanas pada sektor selatan-barat daya..."
    ]
  },
  "hazard_polygons": {
    "type": "FeatureCollection",
    "features": [
      {
        "type": "Feature",
        "id": "hz-mer-radius-3km",
        "properties": {
          "hazard_type": "VOLCANO_EXCLUSION_RADIUS",
          "routing_action": "HARD_BLOCK",
          "penalty_multiplier": null,
          "severity": "CRITICAL",
          "title": "Radius Bahaya Puncak G. Merapi (3 km)",
          "source_endpoint": "/api/v2/volcano/var",
          "issued_at": "2026-12-12T06:00:00Z",
          "is_simulated": false
        },
        "geometry": {
          "type": "Polygon",
          "coordinates": [[[110.415, -7.542], [110.442, -7.515], [110.469, -7.542], [110.442, -7.569], [110.415, -7.542]]]
        }
      },
      {
        "type": "Feature",
        "id": "hz-mer-vona-ash",
        "properties": {
          "hazard_type": "VONA_ASH_PLUME",
          "routing_action": "SOFT_PENALTY",
          "penalty_multiplier": 5.0,
          "severity": "HIGH",
          "title": "Sebaran Abu Vulkanik ke Arah Selatan (VONA ORANGE)",
          "ash_direction": "south",
          "ash_height_above_summit_m": 800,
          "source_endpoint": "/api/v2/volcano/vona",
          "issued_at": "2026-12-12T08:30:00Z",
          "is_simulated": false
        },
        "geometry": {
          "type": "Polygon",
          "coordinates": [[[110.442, -7.542], [110.400, -7.650], [110.484, -7.650], [110.442, -7.542]]]
        }
      },
      {
        "type": "Feature",
        "id": "hz-gm-talaga-01",
        "properties": {
          "hazard_type": "GROUND_MOVEMENT",
          "routing_action": "HARD_BLOCK",
          "penalty_multiplier": null,
          "severity": "CRITICAL",
          "title": "Titik Gerakan Tanah Aktif",
          "source_endpoint": "/api/v2/ground-movement",
          "report_id": "65e862d6-9f63-4bca-9e76-f2088a01c3dc",
          "issued_at": "2026-12-11T12:21:00+07:00",
          "is_simulated": false
        },
        "geometry": {
          "type": "Polygon",
          "coordinates": [[[110.431, -7.601], [110.435, -7.601], [110.435, -7.605], [110.431, -7.605], [110.431, -7.601]]]
        }
      }
    ]
  },
  "advisories_and_press": {
    "press_releases": [],
    "visual_cameras": []
  }
}
```

---

## 6. Strategi Error Handling, Retry & Graceful Degradation

| Skenario Error | Penyebab | Penanganan Wajib di BFF & PWA |
| :--- | :--- | :--- |
| **HTTP `429` pada `POST /api/login/stakeholder`** | Melebihi 1 login sukses/jam atau 10 gagal/jam | BFF menyimpan token persisten di disk/Redis. Jika terkena `429`, **baca header `Retry-After`** dan jadwalkan backoff — dilarang looping retry. |
| **HTTP `429` pada `/api/v2/**`** | Melebihi 60 req/menit atau 5.000 req/hari | BFF melayani seluruh PWA dari **stale cache** terakhir sambil menunda polling hingga `Retry-After` detik berlalu; tampilkan timestamp data terakhir di UI. |
| **HTTP `401` pada `/api/v2/**`** | Token dicabut atau expired | BFF memicu async single-flight lock (`tokio::sync::Mutex`) untuk memanggil `/api/login/stakeholder` sekali saja, lalu mengulang request yang gagal. |
| **HTTP `400` pada `/api/public/geohazard/my-location`** | Koordinat di luar wilayah Indonesia (`lat: -11.5..6.5`, `lng: 94.5..141.5`) | Validasi bounding box Indonesia di klien/BFF sebelum memanggil endpoint; bila user menguji di luar Indonesia, tampilkan status informatif tanpa crash. |
| **HTTP `400/404` pada `/api/public/geohazard/map-layer/wms`** | Parameter `bbox` tidak selaras grid tile GeoWebCache atau `styles=` hilang | Pastikan URL WMS dari MapLibre menggunakan template `{bbox-epsg-3857}`, `version=1.1.1`, `tiled=true`, `srs=EPSG:3857`, dan `styles=` selalu disertakan. |
| **MAGMA API Timeout / Offline Total di Perangkat** | Gangguan internet lapangan atau server | PWA langsung bekerja 100% dari `hazardSnapshots`, `roadGraphs`, dan `vectorTiles` di **IndexedDB**, disertai badge jelas: *"Mode Offline — Menggunakan data bahaya terakhir [waktu]"*. |
