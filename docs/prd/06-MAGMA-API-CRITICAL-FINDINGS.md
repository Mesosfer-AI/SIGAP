# 06 — Catatan Temuan Kritis & Anomali MAGMA Open API v2

Dokumen ini merangkum **12 temuan kritis, bug/anomali payload nyata, batasan rate limit, serta inkonsistensi format** yang ditemukan dari audit langsung terhadap seluruh **44 endpoint** dan **45 contoh response** pada koleksi resmi **MAGMA - OPEN API v2 (Public)** ([magma-openapi-v2.postman_collection.json](../magma-openapi-v2.postman_collection.json)).

Seluruh temuan di bawah wajib menjadi rujukan **Backend/BFF Engineer**, **GIS/Routing Engineer**, dan **Frontend PWA Engineer** agar aplikasi **SIGAP-Rute** tidak mengalami kegagalan *runtime*, salah interpretasi data bahaya, atau pemblokiran akun saat hackathon maupun produksi.

---

## 1. Ringkasan Eksekutif (Daftar Temuan `CF-01` s.d. `CF-12`)

| ID | Risiko | Temuan Utama | Endpoint Terdampak | Mitigasi Wajib |
| :---: | :---: | :--- | :--- | :--- |
| `CF-01` | **CRITICAL** | Limit **1 login sukses/jam**, **10 gagal/jam**, serta kuota **60 req/menit & 5.000 req/hari** untuk `/api/v2/**`. | `/api/login/stakeholder`, `/api/v2/**` | Wajib server-side **BFF + Token Persisten + Cache TTL**; gunakan `/api/public/cap/feed` sebagai pemicu hemat kuota. |
| `CF-02` | **CRITICAL** | **Bug formula konsisten** pada `vch_summit` & `vch_asl` pada JSON VONA (nilai tinggi kolom di atas puncak masuk ke `vch_asl`, sedangkan `vch_summit` berisi `elevation - height`). | `/api/v2/volcano/vona`, `/api/v2/volcano/vona/latest` | Dilarang pakai mentah! Cross-check dengan `/api/public/cap/vona/:noticeNumber` (`ash_height_m`) atau regex dari `description`. |
| `CF-03` | **CRITICAL** | Tidak ada poligon GeoJSON siap-pakai untuk pemblokiran jalan; hanya ada titik, teks rekomendasi, lingkaran CAP, raster WMS, & lookup titik. | Semua endpoint geohazard | Bangun **Hazard Geometry Engine** di BFF (regex radius + sektor VAR/VEN, kerucut VONA, buffer longsor) di atas graf jalan **OSM**. |
| `CF-04` | **CRITICAL** | `volcano_advisory` (`indga: 0`) adalah pemodelan provisional (lahar/rombakan), **bukan** zona KRB resmi (`volcano.indga: 1–3`). | `/api/public/geohazard/my-location` | Tampilkan `volcano_advisory.remark` apa adanya (*disclaimer* survei deliniasi) dan **dilarang melabelinya sebagai tingkat KRB**. |
| `CF-05` | **HIGH** | Endpoint discovery `layers` selalu mengembalikan `[]`, `GetCapabilities` mati, dan WMS mewajibkan `bbox` selaras grid GeoWebCache + `styles=`. | `/api/public/geohazard/map-layer/*` | Minta nama layer resmi saat Klinik API 10 Des; gunakan template `{bbox-epsg-3857}` di MapLibre + fallback penuh ke GeoJSON lokal. |
| `CF-06` | **HIGH** | `/api/v2/ground-movement` mencampur **kejadian bencana longsor** dengan **laporan survei lahan relokasi**; teks ringkasan terpotong 300 karakter & bisa `null`. | `/api/v2/ground-movement`, `/api/v2/ground-movement/filter` | Klasifikasikan jenis laporan sebelum memicu `HARD_BLOCK` jalan; tangani `kerentanan` / `rekomendasi` bernilai `null`. |
| `CF-07` | **HIGH** | Terdapat **6 bentuk envelope JSON** & **3 skema paginasi berbeda** (raw array, `{data,links,meta}`, flat paginator, 0-based `data.data`, `{success,data}`, custom/XML). | Seluruh `/api/v2/**` & `/api/public/**` | Buat normalizer khusus per kelompok endpoint di BFF; jangan pakai satu parser paginasi generik. |
| `CF-08` | **HIGH** | String JSON mengandung **HTML mentah MS Word** (`<p class="MsoNormal">`) dan HTML entities (`&deg;`, `&ndash;`, `&emsp;`). | `press-release/:route`, `ground-movement/:id`, `var*`, `earthquake-tsunami*` | Wajib sanitasi (`DOMPurify`) atau konversi ke plain-text + decode HTML entities di BFF sebelum tampil di PWA. |
| `CF-09` | **MEDIUM** | Inkonsistensi zona waktu filter (`UTC` untuk gunung api vs `WIB` untuk gempa) & format jam pakai tanda hubung (`12-21-00`). | `*/filter`, `ground-movement/:id`, `volcano/list` | Selalu jadikan `iso_datetime` / `issued_utc` sebagai acuan tunggal pemrosesan waktu. |
| `CF-10` | **MEDIUM** | Validasi bounding box ketat Indonesia pada `my-location`; koordinat luar negeri langsung return HTTP `400`. | `/api/public/geohazard/my-location` | Validasi rentang `lat: -11.5..6.5`, `lng: 94.5..141.5` di aplikasi & siapkan koordinat preset pilot untuk demo indoor. |
| `CF-11` | **MEDIUM** | URL foto CCTV `visual` bersifat *immutable* & `captured_at` bisa `null`/stale; akses `press-release/:route` menambah counter `hit` server. | `/api/v2/volcano/visual`, `/api/v2/press-release/:route` | Untuk frame CCTV baru, panggil ulang endpoint list (jangan reload URL gambar lama); cache detail `press-release` di BFF. |
| `CF-12` | **MEDIUM** | Sumber asli Postman Documenter memiliki 4 path ID hardcoded dengan variable kosong & 12 preview response berlabel `"Text"`. | Koleksi sumber documenter | Gunakan koleksi yang sudah dibersihkan pada [magma-openapi-v2.postman_collection.json](../magma-openapi-v2.postman_collection.json). |

---

## 2. Detail 12 Temuan Kritis & Bukti Empiris

### `CF-01` (`CRITICAL`) — Batasan Ketat Login & Kuota `/api/v2/**`
- **Fakta dari Dokumentasi Resmi:**
  - `POST /api/login/stakeholder` membatasi **1 login sukses per jam** dan **10 percobaan gagal per jam** per `app_id`. Jika melampaui batas, server mengembalikan HTTP `429` dengan header `Retry-After` (dalam detik, contoh `3599`) dan pesan `"Login limit reached; reuse your existing token"`.
  - Token Bearer berlaku penuh hingga akhir hari `expired_at` (tepat `00:00 UTC` / `07:00 WIB` keesokan harinya), bukan TTL singkat per jam. Pencabutan/penonaktifan `app_id` berakibat HTTP `401` atau `403`.
  - Seluruh endpoint `/api/v2/**` berbagi kuota **60 request/menit** dan **5.000 request/hari** per `app_id` (reset `00:00 UTC` / `07:00 WIB`). Melebihi kuota memicu `429` dengan header `Retry-After` dan `X-RateLimit-Limit`.
  - Endpoint `/api/public/cap/*` (mis. CAP VONA notice di-cache publik 6 jam) dan `/api/public/geohazard/*` (`my-location` 60 req/detik per IP) **tidak memotong kuota `/api/v2/**`**.
- **Aturan Wajib di SIGAP-Rute:**
  1. **Dilarang keras** memanggil `/api/login/stakeholder` atau `/api/v2/**` dari kode browser PWA.
  2. Simpan Bearer token secara persisten di BFF (Redis/disk/env), gunakan mutex saat refresh token pada error `401`, dan hormati `Retry-After` tanpa retry loop.
  3. Gunakan `GET /api/public/cap/feed` (polling tiap 1–2 menit, tanpa kuota `/api/v2`) untuk mendeteksi rilis VONA/VEN baru sebelum memicu refresh `/api/v2`.

---

### `CF-02` (`CRITICAL`) — Anomali / Bug Formula pada `vch_summit` & `vch_asl` di JSON VONA
- **Bukti Empiris dari Payload Nyata (`GET /api/v2/volcano/vona`):**
  Pada seluruh **12 record** Gunung Semeru (`elevation = 3676.0` mdpl) di sampel resmi `Daftar VONA`, ditemukan pola pergeseran nilai konsisten antara field numerik JSON dan teks `description`:

| Notice Number | Elevasi Gunung (`m`) | `vch_summit` (JSON) | `vch_asl` (JSON) | Nilai Benar Menurut `description` |
| :--- | :---: | :---: | :---: | :--- |
| `2026SMR2280` | `3676.0` | `2876.0` (`3676 - 800`) | `800` | **4476 m ASL**, **800 m above summit** |
| `2026SMR2279` | `3676.0` | `2976.0` (`3676 - 700`) | `700` | **4376 m ASL**, **700 m above summit** |
| `2026SMR2277` | `3676.0` | `2676.0` (`3676 - 1000`) | `1000` | **4676 m ASL**, **1000 m above summit** |
| `2026SMR2270` | `3676.0` | `2376.0` (`3676 - 1300`) | `1300` | **4976 m ASL**, **1300 m above summit** |

  Terlihat jelas bahwa pada backend JSON VONA:
  - Field `vch_asl` sebenarnya berisi **tinggi kolom abu di atas puncak** (`height_above_summit`).
  - Field `vch_summit` secara keliru terisi `volcano_information.elevation - height_above_summit`, bukan tinggi di atas puncak maupun di atas permukaan laut!
- **Mitigasi Wajib di Parser BFF:**
  1. **Prioritas 1:** Ambil nilai `ash_height_m` (dan konversi dari `description`) pada endpoint CAP XML `GET /api/public/cap/vona/:noticeNumber` yang terbukti bersih.
  2. **Prioritas 2:** Parse angka dari teks `description` JSON dengan regex: `(\d+)\s*M\)\s*above sea level.*?(\d+)\s*M\)\s*above summit`.
  3. **Fallback:** Jika `vch_asl > 0` dan `vch_asl < volcano_information.elevation`, perlakukan `vch_asl` sebagai tinggi di atas puncak dan hitung `asl = elevation + vch_asl`.

---

### `CF-03` (`CRITICAL`) — Tidak Tersedia Poligon GeoJSON Siap-Pakai untuk Memblokir Jalan
- **Fakta:** Tidak ada satu pun dari 44 endpoint MAGMA yang mengembalikan fitur poligon GeoJSON jalan terdampak atau poligon KRB vektor mentah. Data yang tersedia berupa:
  - Titik koordinat pusat gunung (`volcano/list`) dan titik longsor (`ground-movement`).
  - Kalimat rekomendasi berbahasa Indonesia (`rekomendasi` di VAR/VEN, `<instruction>` di CAP VEN).
  - Teks arah angin (`vch_other` / `description` di VONA, `klimatologi.deskripsi` di VAR).
  - Lingkaran zona bahaya CAP `<area><circle>lat,lon radius_km</circle></area>`.
  - Raster PNG tile untuk visualisasi peta (`map-layer/wms`) dan point-in-polygon per koordinat (`my-location`).
- **Mitigasi Wajib:** Bangun **Hazard Geometry Engine** di BFF untuk mengonversi seluruh sinyal tersebut menjadi koleksi poligon GeoJSON (`HARD_BLOCK` & `SOFT_PENALTY`) yang kemudian memotong graf jaringan jalan **OpenStreetMap (OSM)** di Web Worker PWA.

---

### `CF-04` (`CRITICAL`) — Kewajiban Disclaimer `volcano_advisory` vs KRB Resmi
- **Fakta dari Dokumentasi `GET /api/public/geohazard/my-location`:**
  - Field `volcano` berisi zona KRB resmi (`indga` bernilai `1`, `2`, atau `3`, semakin besar semakin berbahaya).
  - Field `volcano_advisory` (`indga: 0`) adalah overlay pemodelan/prediksi (contoh: *"Pemodelan Lahar"*, *"Prakiraan Rombakan"*). Dokumentasi PVMBG menegaskan: *"Provisional: show its `remark`, which carries the 'survei deliniasi akurat masih berlangsung' disclaimer, and never present it as a KRB level."*
- **Mitigasi Wajib:**
  - Pisahkan UI kartu status `volcano` (KRB resmi) dengan `volcano_advisory` (informasi pemodelan provisional).
  - Selalu tampilkan string `volcano_advisory.remark` secara utuh dan **jangan pernah** menamainya sebagai `KRB` atau `Level` resmi.

---

### `CF-05` (`HIGH`) — Layer WMS Tidak Bisa Di-Discover via API & Ketat Soal Tile Grid
- **Fakta dari Dokumentasi `Geospatial API`:**
  - `GET /api/public/geohazard/map-layer/layers` hanya mengembalikan `workspaces` (mis. `["pmbgi", "stakeholder_pvmbg"]`), sedangkan `data.layers` **selalu kosong `[]`**.
  - Endpoint `GetCapabilities` GeoServer dinonaktifkan secara default; nama layer resmi (contoh: `stakeholder_pvmbg:Jabar_Zonasi`) hanya diberikan melalui jalur resmi PVMBG.
  - `GET /api/public/geohazard/map-layer/wms` mewajibkan `version=1.1.1`, `tiled=true`, `srs=EPSG:3857`, `styles=` (tetap harus ada walau kosong), serta `bbox` yang persis jatuh di grid tile GeoWebCache. Mengirim `bbox` sembarangan menghasilkan HTTP `400` atau `404` meski nama layer benar.
- **Mitigasi Wajib:**
  - Tanyakan daftar nama layer resmi `stakeholder_pvmbg:*` atau `pmbgi:*` untuk wilayah pilot (Merapi/Semeru) saat sesi **Klinik API (10 Des 2026)**.
  - Biarkan MapLibre menghitung `{bbox-epsg-3857}` secara otomatis; jangan merakit `bbox` secara manual.
  - Jangan bergantung pada WMS untuk fungsi routing/offline; jadikan poligon GeoJSON snapshot sebagai sumber utama tampilan & pemblokiran rute.

---

### `CF-06` (`HIGH`) — `ground-movement` Mencampur Laporan Relokasi & Field `null`
- **Fakta dari Payload Nyata (`GET /api/v2/ground-movement` & `.../filter`):**
  - Item paling atas pada sampel `Daftar Tanggapan Gerakan Tanah` berjudul *"Laporan Pemeriksaan Lahan Relokasi di Kecamatan Batahan..."* — ini merupakan kajian kelayakan lahan hunian tetap (*huntap*), bukan kejadian longsor aktif yang memutus akses jalan.
  - Pada endpoint list/filter, field `deskripsi`, `kerentanan`, dan `rekomendasi` dipotong maksimal **300 karakter** diakhiri `…`, dan `kerentanan` maupun `rekomendasi` dapat bernilai `null` ketika laporan masih dalam tahap evaluasi tim lapangan.
- **Mitigasi Wajib:**
  - Terapkan filter klasifikasi berbasis kata kunci pada `judul`/`deskripsi` (pisahkan laporan *"pemeriksaan lahan relokasi"* / *"calon lahan"* sebagai pin informasi kuning, sementara *"kejadian gerakan tanah"* / *"longsor"* memicu poligon buffer `HARD_BLOCK` jalan).
  - Selalu gunakan optional chaining & fallback UI untuk field `kerentanan` dan `rekomendasi` yang bernilai `null`.

---

### `CF-07` (`HIGH`) — 6 Bentuk Envelope JSON & 3 Skema Paginasi Berbeda
Audit terhadap seluruh response menunjukkan API MAGMA v2 tidak menggunakan satu format envelope tunggal:

| Bentuk Envelope / Paginasi | Endpoint yang Menggunakan | Catatan Penting untuk Parser |
| :--- | :--- | :--- |
| **1. Raw JSON Array `[...]`** *(tanpa key `data`)* | `/api/v2/volcano/list`, `/api/v2/volcano/var` | Langsung array sepanjang 69 item; jangan akses `.data`! |
| **2. Laravel Resource `{data, links, meta}`** (`page` mulai `1`) | `/api/v2/press-release`, `/api/v2/volcano/var/:code`, `/api/v2/volcano/ven`, `/api/v2/volcano/ven/filter`, `/api/v2/volcano/vona`, `/api/v2/volcano/vona/filter`, `/api/v2/ground-movement`, `/api/v2/ground-movement/filter`, `/api/v2/earthquake-tsunami`, `/api/v2/earthquake-tsunami/filter` | Standar paginasi utama (15 item/halaman, kecuali `press-release` mendukung `limit` maks 100). |
| **3. Legacy Flat Paginator** *(key `current_page`, `last_page`, dll di top-level bersama `data`)* | `/api/v2/volcano/var/filter` | Tidak memiliki wrapper `meta` maupun `links`. |
| **4. Nested `data.data` + 0-Based Page (`page=0`, pakai `size`)** | `/api/v2/volcano/visual`, `/api/v2/volcano/helicorder` | Halaman pertama adalah `page=0` (bukan `1`!) dan parameter jumlah item bernama `size` (bukan `limit`), dengan output `data.{total, offset, limit, data}`. |
| **5. Single/List Wrapper `{success, data}`** | `/api/v2/area/provinces`, `/api/v2/area/provinces/:province_id/cities`, `/api/v2/area/cities/:city_id/districts`, `/api/v2/volcano/ven/latest`, `/api/v2/volcano/vona/latest`, `/api/v2/ground-movement/:id`, `/api/v2/ground-movement/latest`, `/api/v2/press-release/:route`, `/api/public/geohazard/my-location`, `/api/public/geohazard/map-layer/layers`, dll | `data` bisa berupa objek atau array. |
| **6. Custom Keys & XML** | `/api/v2/volcano/list/status` (`{url, latest}`), `/api/v2/geohazard-dashboard/gunung-api` (`{url, latest}`), `/api/v2/geohazard-dashboard/statistics` (`{var, ven, vona}`), `/api/v2/home/esdm`, dan `/api/public/cap/*` (XML) | Membutuhkan parser spesifik per endpoint (gunakan `quick-xml` di BFF Rust untuk CAP XML serta `serde_json::Value` / `Option<T>` defensif agar tidak gagal saat ada field opsional/berubah). |

---

### `CF-08` (`HIGH`) — HTML Mentah (Markup MS Word) & HTML Entities di Dalam JSON
- **Bukti Nyata:**
  - `GET /api/v2/press-release/:route` (`data.content`), `GET /api/v2/ground-movement/:id` & `/latest` (`data.laporan.deskripsi`), serta seluruh endpoint `/api/v2/earthquake-tsunami*` mengembalikan HTML mentah hasil salin-tempel dokumen Word, lengkap dengan tag `<p class="MsoNormal"><span lang="IN">` dan entity seperti `&ndash;`, `&emsp;`.
  - `GET /api/v2/volcano/var` (`laporan_terakhir.klimatologi.deskripsi`) mengandung entity `&deg;C` (mis. `25.0-31.0&deg;C`).
- **Mitigasi Wajib:** Di BFF Rust, decode HTML entities (`html-escape`) dan bersihkan markup berbahaya dengan `ammonia` (atau strip tag menjadi teks bersih), serta tetap terapkan `DOMPurify` sebelum render HTML di React agar tidak muncul kode mentah maupun celah XSS.

---

### `CF-09` (`MEDIUM`) — Inkonsistensi Zona Waktu Filter & Format Timestamp
- **Fakta:**
  - Pada endpoint filter domain gunung api (`var/filter`, `ven/filter`, `vona/filter`), parameter `start_date` dan `end_date` dibatasi dalam zona waktu **UTC**, bukan waktu lokal gunung (`WIB`/`WITA`/`WIT`).
  - Sebaliknya, `GET /api/v2/earthquake-tsunami/filter` membatasi `start_date`/`end_date` dalam **WIB**.
  - Pada `GET /api/v2/ground-movement/:id`, field `local_time` memakai tanda hubung `"12-21-00"` (bukan `"12:21:00"`), sedangkan pada `GET /api/v2/volcano/list`, `since.timezone_type` bernilai integer `7`, `8`, atau `9` yang menandakan offset UTC dalam jam.
- **Mitigasi Wajib:** Selalu gunakan `iso_datetime` atau `issued_utc` (ISO 8601) untuk seluruh perhitungan selisih waktu, pengurutan kronologis, dan validasi kesegaran cache.

---

### `CF-10` (`MEDIUM`) — Bounding Box Ketat Indonesia pada `my-location`
- **Fakta:** `GET /api/public/geohazard/my-location` mewajibkan `lat` di rentang `-11.5` s.d. `6.5` dan `lng` di rentang `94.5` s.d. `141.5`. Koordinat di luar rentang tersebut (termasuk lokasi default emulator browser/Android Studio seperti San Francisco) langsung mengembalikan HTTP `400`.
- **Mitigasi Wajib:** Terapkan pengecekan rentang koordinat Indonesia sebelum memanggil `my-location`, dan sediakan preset lokasi simulasi (Merapi/Semeru) untuk pengujian dari luar area bencana maupun demo indoor di Bandung.

---

### `CF-11` (`MEDIUM`) — Perilaku Kamera CCTV `visual` & Side-Effect View Counter `hit`
- **Fakta:**
  - Pada `GET /api/v2/volcano/visual`, nilai `captured_at` dapat bernilai `null` atau terlihat usang apabila kamera di pos pengamatan sedang bermasalah (bukan bug API). Selain itu, setiap URL gambar frame di array `urls` bersifat *immutable* — URL yang sama selalu mengembalikan gambar yang sama selamanya.
  - Pada `GET /api/v2/press-release/:route`, setiap pemanggilan menaikkan live view counter (`hit`) di server PVMBG.
- **Mitigasi Wajib:** Untuk memperbarui foto CCTV di dashboard, panggil ulang endpoint `/api/v2/volcano/visual` (mengikuti interval cache BFF), tampilkan keterangan waktu `captured_at` (atau `"Kamera tidak aktif"` jika `null`), dan cache hasil `press-release/:route` di BFF.

---

### `CF-12` (`MEDIUM`) — Perbedaan Koleksi Sumber Mentah Postman vs Koleksi Tim
- **Fakta:** JSON mentah yang dipublikasikan di Postman Documenter memiliki beberapa artefak bawaan: 4 endpoint menyimpan ID hardcoded pada path URL sementara daftar path variable-nya kosong (`Gerakan Tanah by ID`, `Gempa by ID`, `Daftar Kabupaten dan Kota`, `Daftar Kecamatan`), auth export berformat `basicConfig` v2.0, serta 12 contoh response JSON/XML berlabel preview `"Text"`.
- **Mitigasi Wajib:** Seluruh tim wajib mengimpor koleksi yang sudah dinormalisasi ke **v2.1.0** di [magma-openapi-v2.postman_collection.json](../magma-openapi-v2.postman_collection.json) beserta environment-nya [magma-openapi-v2.postman_environment.json](../magma-openapi-v2.postman_environment.json).

---

## 3. Daftar Pertanyaan Wajib Saat Klinik API (10 Desember 2026)

Gunakan sesi Klinik Penjelasan Rules & Resources bersama tim PVMBG untuk mengonfirmasi 4 hal teknis berikut di awal sprint:

1. **Nama Layer WMS Resmi:** Layer apa saja di workspace `pmbgi` / `stakeholder_pvmbg` yang dibuka untuk peserta hackathon (khususnya layer KRB G. Merapi, G. Semeru, dan Kerentanan Gerakan Tanah Indonesia)?
2. **Kebijakan CORS & Caching WMS:** Apakah endpoint `/api/public/geohazard/map-layer/wms` dan `/api/public/geohazard/my-location` mengizinkan akses CORS langsung dari domain PWA peserta, atau disarankan diproksikan lewat BFF?
3. **Konfirmasi Field VONA:** Konfirmasi resmi apakah pertukaran nilai `vch_summit` vs `vch_asl` pada JSON `/api/v2/volcano/vona` memang perilaku tetap di sisi backend (sehingga tim tetap mengandalkan parser `description` & CAP `ash_height_m`).
4. **Ketersediaan Data Uji Tambahan:** Apakah panitia menyediakan *sandbox/mock mode* atau daftar Posko/TES acuan untuk studi kasus gunung api tertentu.
