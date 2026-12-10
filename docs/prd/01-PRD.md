# 01 — Product Requirements Document (PRD): SIGAP-Rute

| Atribut | Detail |
| :--- | :--- |
| **Nama Produk** | **SIGAP-Rute** (*Sistem Navigasi Evakuasi Dinamis & Offline-First*) |
| **Versi Dokumen** | `v1.0` (Sprint Hackathon) |
| **Kompetisi Target** | **MAGMA API HACK 2026** — Kementerian ESDM / Badan Geologi (PVMBG) |
| **Timeline Sprint** | 3-Hari Remote Sprint (`10–13 Desember 2026`), Final (`15 Desember 2026`, Holiday Inn Bandung) |
| **Target Tim** | 2–4 Mahasiswa (D-III / D-IV / S1) |
| **Sumber Data Utama** | MAGMA Open API v2 (`https://vsi.esdm.go.id/data`) + OpenStreetMap + Data TES BPBD |

---

## 1. Ringkasan Eksekutif & Latar Belakang Masalah

### 1.1 Konteks Masalah di Lapangan
Saat terjadi peningkatan aktivitas gunung api (Level III Siaga / Level IV Awas), erupsi mendadak (VEN), hujan abu pekat (VONA), atau tanah longsor akibat hujan lebat, warga dan relawan di kawasan rawan bencana menghadapi **tiga kegagalan kritis** pada aplikasi navigasi konvensional (seperti Google Maps atau Waze):

1. **Buta terhadap Zona Bahaya Geologi Resmi:** Aplikasi peta komersial tidak memahami radius bahaya vulkanik (mis. radius 5 km kawah atau perluasan sektoral 13–17 km aliran lahar), sebaran arah angin abu vulkanik (VONA), maupun titik gerakan tanah/longsor yang baru dirilis PVMBG — sehingga berisiko mengarahkan pengungsi melewati jalur mematikan.
2. **Jaringan Seluler Mati Total (*Blank Spot*) Saat Krisis:** Pemadaman listrik, kerusakan BTS akibat abu vulkanik/longsor, dan kemacetan trafik seluler membuat aplikasi navigasi berbasis cloud gagal memuat peta dan gagal menghitung rute (*"No Internet Connection"*).
3. **Informasi Terpecah & Rawan Hoaks:** Di tengah kepanikan, warga menerima kabar simpang siur mengenai jalur putus atau status gunung api tanpa rujukan terverifikasi dari otoritas resmi (PVMBG).

### 1.2 Solusi: SIGAP-Rute
**SIGAP-Rute** adalah **Progressive Web App (PWA)** navigasi evakuasi darurat yang:
- Mengintegrasikan data resmi **MAGMA Indonesia Open API v2** (status & radius bahaya gunung api, arah sebaran abu VONA, titik tanggapan gerakan tanah, serta cek geohazard titik lokasi) untuk memblokir atau memberi penalti otomatis pada ruas jalan berisiko di atas graf jaringan jalan.
- Menyimpan peta vektor (**PMTiles**), graf jaringan jalan wilayah, data Titik Kumpul Aman (*Titik Evakuasi Sementara / TES*), dan *snapshot* poligon bahaya ke dalam **IndexedDB** sebelum bencana memutus jaringan.
- Menghitung ulang rute evakuasi alternatif langsung di perangkat pengguna (*client-side Web Worker routing*) bahkan saat perangkat berada dalam kondisi mati jaringan total (**Offline / Airplane Mode**).

---

## 2. Tujuan Produk & Kesesuaian Tema Kompetisi

Tema **MAGMA API HACK 2026** adalah *"Ubah Data Kebencanaan Indonesia Menjadi Solusi Penyelamat Nyawa"*. SIGAP-Rute menerjemahkan data observasi geologi PVMBG yang bersifat teknis-informatif menjadi **keputusan navigasi yang langsung dapat ditindaklanjuti di detik-detik evakuasi**.

| Tujuan | Indikator Keberhasilan |
| :--- | :--- |
| **Menjembatani Data PVMBG ke Rute Evakuasi Nyata** | Minimal 3 lapisan bahaya MAGMA (KRB/radius gunung api, kerucut abu VONA, dan titik gerakan tanah) aktif memengaruhi bobot graf jalan. |
| **Ketahanan Total Tanpa Sinyal (*Zero-Connectivity Resilience*)** | Setelah *Offline Region Pack* diunduh, pencarian rute dan *re-routing* berjalan 100% tanpa internet dalam `< 2 detik`. |
| **Menjaga Kredibilitas & Batasan Data Otoritas** | Mematuhi rate limit API PVMBG via server-side BFF, membedakan laporan warga vs data resmi PVMBG, dan menampilkan disclaimer wajib untuk `volcano_advisory`. |

---

## 3. Target Pengguna & Persona

| Persona | Karakteristik & Kondisi Penggunaan | Kebutuhan Utama di SIGAP-Rute |
| :--- | :--- | :--- |
| **1. Warga di Zona Rawan (KRB)** | Pengguna ponsel Android kelas menengah, panik saat sirene/peringatan berbunyi, jaringan seluler tidak stabil atau terputus, baterai terbatas. | Tombol **"EVAKUASI SEKARANG"** satu ketukan, peta jelas meski offline, panduan belokan sederhana + suara Bahasa Indonesia menuju TES terdekat yang aman. |
| **2. Relawan / Tim SAR Lapangan** | Bergerak di area lereng gunung atau perbukitan rawan longsor untuk mengevakuasi warga rentan dan membuka akses jalan. | Mengetahui zona bahaya aktif (radius kawah, arah abu VONA, titik longsor terbaru) dan dapat menandai ruas jalan yang baru putus di lapangan (tersimpan offline, sync otomatis saat ada sinyal). |
| **3. Operator Posko / BPBD Lokal** | Memantau kesesuaian jalur evakuasi dengan laporan resmi PVMBG dan menyaring informasi hoaks dari lapangan. | Panel verifikasi resmi PVMBG (VAR, VEN, VONA, CCTV Visual, Press Release/Laporan Khusus) dan ringkasan jalur terdampak di wilayah kerjanya. |

---

## 4. Ruang Lingkup Produk (Prioritas MoSCoW untuk Sprint 72 Jam)

| Prioritas | Fitur / Kemampuan | Status di Hackathon |
| :---: | :--- | :--- |
| **P0 (Must Have)** | **Peta Interaktif Berbasis MapLibre GL + Layer Bahaya MAGMA** (marker gunung api aktif, radius bahaya VAR/VEN, kerucut abu VONA, titik gerakan tanah, WMS KRB overlay). | Wajib selesai di MVP |
| **P0 (Must Have)** | **Cek Keamanan Lokasi Saat Ini** menggunakan `GET /api/public/geohazard/my-location` (status KRB I–III, kerentanan gerakan tanah, peringatan `volcano_advisory` ber-disclaimer). | Wajib selesai di MVP |
| **P0 (Must Have)** | **Mesin Routing Penghindar Bahaya Dinamis (`HARD_BLOCK` & `SOFT_PENALTY`)** di Web Worker dengan pembaruan rute otomatis saat jalur utama terblokir. | Wajib selesai di MVP |
| **P0 (Must Have)** | **Offline-First Region Pack (IndexedDB + Service Worker):** unduh peta vektor PMTiles, graf jalan OSM, data TES, & *hazard snapshot* untuk wilayah pilot; tetap bisa *re-route* saat **Airplane Mode**. | Wajib selesai di MVP |
| **P0 (Must Have)** | **Mode Simulator Skenario Bencana (Demo Juri):** panel uji untuk menyimulasikan erupsi mendadak, perubahan arah abu VONA, atau pemutusan jalan akibat longsor/lahar secara deterministik. | Wajib selesai di MVP |
| **P1 (Should Have)** | **Lapor Jalur Terputus oleh Relawan (Offline Queue):** pin lokasi di peta, pilih jenis hambatan (longsor/lahar/jembatan putus), langsung memblokir rute lokal & masuk antrean sinkronisasi saat online. | Target kuat di MVP |
| **P1 (Should Have)** | **Panel Peringatan & Anti-Hoaks Resmi PVMBG:** feed CAP Atom real-time, ringkasan VONA/VEN, snapshot CCTV (`volcano/visual`), dan daftar Laporan Khusus (`press-release`). | Target kuat di MVP |
| **P1 (Should Have)** | **Panduan Suara Turn-by-Turn Bahasa Indonesia** via Web Speech API (`speechSynthesis`) untuk kondisi berkendara/berjalan di hujan abu. | Target kuat jika waktu cukup |
| **P2 (Could Have)** | **Multi-Wilayah Seluruh Indonesia & Background Push Notification** (Web Push saat CAP feed merilis VONA/VEN baru di sekitar pengguna). | Pasca-Hackathon / Phase 2 |
| **W (Won't Have)** | Integrasi histori gempa bumi/tsunami mendalam, grafik seismogram Helicorder, login akun warga individual, atau turn-by-turn navigasi lintas provinsi. | Di luar cakupan hackathon |

---

## 5. Kebutuhan Fungsional (*Functional Requirements*)

### `FR-01` — Agregasi & Sinkronisasi Data Geohazard MAGMA (Server-Side BFF)
- **User Story:** Sebagai sistem SIGAP-Rute, saya perlu mengambil data resmi PVMBG secara berkala dari server perantara (*Backend-for-Frontend / BFF*) agar seluruh pengguna PWA mendapat data bahaya terkini tanpa melanggar batas login dan rate limit MAGMA API.
- **Sumber Data:** `POST /api/login/stakeholder`, `/api/v2/volcano/*`, `/api/v2/ground-movement*`, `/api/public/cap/*`.
- **Acceptance Criteria:**
  - Token Bearer dikelola otomatis di server BFF (refresh hanya bila kedaluwarsa, menghormati batas 1 login/jam).
  - BFF menyajikan endpoint terpadu `GET /bff/v1/hazards/snapshot?region={id}` berformat GeoJSON + metadata versi & timestamp pembaruan terakhir.
  - Konsumsi `/api/v2/**` oleh BFF terjaga di bawah 2.000 request/hari (di bawah kuota 5.000/hari).

### `FR-02` — Pemeriksaan Keamanan Posisi & Titik Kumpul (Location Hazard Check)
- **User Story:** Sebagai warga, saya ingin langsung melihat apakah posisi saya saat ini (atau titik kumpul tujuan) berada di KRB gunung api atau zona rentan gerakan tanah.
- **Sumber Data:** `GET /api/public/geohazard/my-location?lat={lat}&lng={lng}` (saat online) atau poligon hazard lokal di IndexedDB (saat offline).
- **Acceptance Criteria:**
  - Menampilkan provinsi/kabupaten, status `volcano` (KRB I/II/III beserta `remark`), `ground_movement` (`unsur`), dan `earthquake`/`tsunami` bila ada.
  - Jika field `volcano_advisory` (`indga: 0`) tidak null, aplikasi **wajib** menampilkan teks `remark` apa adanya sebagai informasi pemodelan provisional dan **tidak** melabelinya sebagai tingkat KRB resmi.

### `FR-03` — Pemblokiran Ruas Jalan Otomatis Berdasarkan Poligon Bahaya
- **User Story:** Sebagai sistem navigasi, saya ingin memetakan poligon bahaya aktif ke atas ruas jalan (*road edges*) sehingga jalur yang melintasi zona mematikan diblokir otomatis sebelum rute dihitung.
- **Aturan Blokir:**
  - **Hard Block (`cost = ∞`):** Radius eksklusi kawah/sektoral aktif dari rekomendasi VEN/VAR & CAP `<circle>`, zona KRB III gunung berstatus Level III–IV, titik longsor aktif terbaru, serta laporan ruas putus terverifikasi.
  - **Soft Penalty (`cost = 3x–8x`):** Kerucut sebaran abu vulkanik VONA (`vch_other` / `description`), KRB II, dan zona kerentanan gerakan tanah `Tinggi` dari `my-location`.
- **Acceptance Criteria:**
  - Setiap perubahan *hazard snapshot* memperbarui indeks ruas jalan terblokir dan menampilkan poligon + ikon penyebab blokir secara visual di peta.

### `FR-04` — Kalkulasi Rute Evakuasi Teraman & Auto-Rerouting
- **User Story:** Sebagai warga yang mengevakuasi diri, saya ingin aplikasi memilihkan Titik Evakuasi Sementara (TES) teraman dan langsung menghitung ulang rute alternatif apabila jalur di depan tertutup longsor/lahar atau arah abu berubah.
- **Acceptance Criteria:**
  - Satu tombol utama **"Cari Rute Aman"** memilih TES di luar seluruh poligon `HARD_BLOCK` dengan kombinasi jarak tempuh dan skor keamanan terbaik.
  - Apabila snapshot baru (atau laporan blokir relawan/simulator) memotong rute aktif, aplikasi otomatis menghitung ulang rute alternatif, memunculkan banner alasan reroute (mis. *"Jalur via Jl. Kaliurang dialihkan: terpotong radius bahaya / longsor"*), dan menyuarakan notifikasi bila fitur suara aktif.
  - Jika seluruh rute alternatif terpapar abu vulkanik (`SOFT_PENALTY`), sistem tetap memberikan rute keluar zona mematikan dengan banner peringatan penggunaan masker/kacamata.

### `FR-05` — Unduh & Manajemen Paket Peta Offline (*Offline Region Pack*)
- **User Story:** Sebagai warga di desa lereng gunung, saya ingin mengunduh data peta dan rute wilayah saya satu kali saat masih memiliki Wi-Fi/sinyal agar aplikasi tetap bekerja normal ketika sinyal seluler mati total.
- **Sumber Data:** Wilayah dari `/api/v2/area/provinces`, `/api/v2/area/provinces/:province_id/cities`; file PMTiles vektor + graf OSM + daftar TES + *hazard snapshot*.
- **Acceptance Criteria:**
  - Pengguna dapat memilih wilayah (mis. **Kawasan Merapi — Sleman/Magelang** atau **Kawasan Semeru — Lumajang**) dan melihat ukuran unduhan serta progress bar.
  - Seluruh aset tersimpan di **IndexedDB** & **Cache Storage** dengan status `Siap Offline` beserta tanggal *snapshot* terakhir.
  - Setelah perangkat masuk ke **Airplane Mode**, muat ulang halaman PWA tetap terbuka sempurna, peta vektor tetap bisa digeser/di-zoom, dan perhitungan rute baru tetap berhasil.

### `FR-06` — Lapor Jalur Terputus oleh Relawan (Offline-Capable Outbox)
- **User Story:** Sebagai relawan di lapangan yang menemukan jembatan putus atau material longsor yang belum masuk laporan PVMBG, saya ingin menandainya di peta agar rute warga di sekitar langsung menghindarinya, meski sinyal saya sedang hilang.
- **Acceptance Criteria:**
  - Relawan dapat memilih titik di peta, memilih kategori (`Longsor`, `Aliran Lahar`, `Jembatan Putus`, `Pohon Tumbang/Abu Tebal`), dan menulis catatan singkat.
  - Laporan langsung membuat buffer blokir lokal (ditandai jelas dengan label **"Laporan Relawan — Lokal/Belum Terverifikasi PVMBG"**) sehingga rute langsung membelok, dan masuk antrean `volunteerReportsOutbox` di IndexedDB untuk dikirim ke BFF saat sinyal kembali via Background Sync.

### `FR-07` — Panel Peringatan Resmi PVMBG & Verifikasi Anti-Hoaks
- **User Story:** Sebagai pengguna/posko, saya ingin membaca informasi resmi terbaru dari PVMBG (VONA, VEN, foto CCTV, dan Laporan Khusus klarifikasi hoaks) di satu panel terpercaya.
- **Sumber Data:** `/api/public/cap/feed`, `/api/v2/volcano/vona`, `/api/v2/volcano/ven/latest`, `/api/v2/volcano/visual`, `/api/v2/press-release`.
- **Acceptance Criteria:**
  - Menampilkan daftar peringatan terbaru beserta stempel waktu (`iso_datetime`), status level gunung api, warna VONA, foto visual kamera pemantauan terakhir, dan tautan Laporan Khusus klarifikasi hoaks.
  - Data snapshot terakhir tetap terbaca saat offline dengan indikator umur data (mis. *"Diperbarui 12 menit lalu"*).

### `FR-08` — Mode Simulator Skenario Bencana (Demo & Uji Lapangan)
- **User Story:** Sebagai tim pengembang saat presentasi di hadapan juri (di Holiday Inn Bandung, jauh dari gunung api yang sedang erupsi aktif saat jam demo), saya ingin mengaktifkan skenario bencana simulasi agar seluruh kemampuan auto-rerouting dan offline-first dapat dibuktikan secara *live*.
- **Acceptance Criteria:**
  - Panel simulator (dapat dibuka lewat tombol/menu khusus bertanda jelas **"MODE SIMULASI DEMO"**) menyediakan skenario preset:
    1. *Erupsi & Perluasan Radius Bahaya + Aliran Lahar (VEN)*
    2. *Perubahan Arah Sebaran Abu Vulkanik (VONA `ORANGE/RED`)*
    3. *Longsor Memutus Ruas Jalan Utama Evakuasi*
  - Mengaktifkan skenario langsung memicu poligon bahaya simulasi di client/IndexedDB dan memicu *auto-reroute* real-time bahkan saat perangkat berada dalam **Airplane Mode**.

---

## 6. Kebutuhan Non-Fungsional (*Non-Functional Requirements*)

| Kategori | Spesifikasi Target |
| :--- | :--- |
| **Performa Routing Offline** | Waktu kalkulasi rute & *auto-reroute* di Web Worker `< 2 detik` untuk graf jalan radius 30–50 km (target ideal `< 500 ms`). |
| **Ukuran Paket Offline** | Total ukuran *Offline Region Pack* per wilayah pilot `< 50 MB` (PMTiles terkompresi ~15–30 MB + graf jalan OSM ~3–6 MB + hazard & TES `< 1 MB`). |
| **Keamanan Kredensial** | `app_id`, `secret_key`, dan `Bearer token` MAGMA **dilarang keras** disimpan di kode frontend/PWA; seluruhnya hanya berada di environment server BFF. |
| **Keandalan Penyimpanan Lokal** | Menggunakan `navigator.storage.persist()` agar IndexedDB tidak terhapus otomatis oleh browser saat memori penuh; PWA dapat di-install (*Add to Home Screen*) dengan skor Lighthouse PWA lulus syarat installable & offline. |
| **Kepatuhan Informasi Otoritas** | Membedakan secara tegas warna/badge antara **Zona Resmi PVMBG**, **Pemodelan Provisional (`volcano_advisory`)**, dan **Laporan Relawan**; menampilkan disclaimer `remark` apa adanya untuk `volcano_advisory`. |
| **Ketahanan Jaringan & Rate Limit** | BFF wajib menghormati header `Retry-After` pada HTTP `429` dan menerapkan cache TTL berlapis; client menggunakan fallback *snapshot* IndexedDB jika permintaan jaringan timeout `> 5 detik`. |

---

## 7. Metrik Keberhasilan (*Success Metrics*)

### 7.1 Metrik Keberhasilan Demo Hackathon (15 Des 2026)
- **100% Keberhasilan Skenario Offline:** Demo pemutusan koneksi (Airplane Mode) + injeksi longsor/erupsi berhasil melakukan *rerouting* menuju TES alternatif tanpa *crash* atau layar kosong.
- **Cakupan Data Nyata MAGMA:** Minimal 4 kategori data berbeda dari MAGMA API (`VAR/VEN`, `VONA`, `Gerakan Tanah`, `Geospatial my-location` / `CAP Feed`) tampil dan berfungsi terintegrasi.
- **Zero Rate-Limit Failure:** Aplikasi berjalan stabil sepanjang sesi pengujian juri tanpa error `401` atau `429`.

### 7.2 Metrik Dampak Penyelamatan (*Real-World Impact KPI*)
- Pengurangan **waktu pengambilan keputusan jalur aman** warga di zona KRB dari menit (menunggu kabar manual/grup chat) menjadi `< 5 detik` (1 ketukan).
- **0% rute yang diarahkan melintasi zona eksklusi resmi PVMBG** atau titik longsor aktif yang tercatat di MAGMA.
- Tetap berfungsi di daerah dengan **0 bar sinyal seluler** setelah sinkronisasi awal.

---

## 8. Asumsi, Batasan & Dependensi Eksternal

1. **Kredensial MAGMA API:** Akses `app_id` dan `secret_key` diberikan oleh panitia PVMBG saat **Klinik Penjelasan Rules & Resources (10 Des 2026)** sesuai alur pendaftaran hackathon.
2. **Data Graf Jalan & Titik Kumpul Aman (TES):** MAGMA Open API v2 menyediakan data geohazard (titik, status, rekomendasi, zonasi), namun **tidak** menyediakan graf ruas jalan maupun daftar bangunan TES. Oleh karena itu, graf jalan diambil dari **OpenStreetMap (OSM)** dan titik TES/pos pengungsian diambil dari data terbuka **BPBD / InaRISK / OSM** untuk wilayah pilot (Merapi/Semeru) yang divalidasi keamanannya menggunakan `GET /api/public/geohazard/my-location`.
3. **Keterbatasan Poligon Resmi GeoServer:** Endpoint `/api/public/geohazard/map-layer/wms` mengembalikan *raster PNG tile* untuk tampilan visual peta, bukan fitur vektor GeoJSON mentah (kecuali `my-location` untuk lookup per titik). Karena itu, pemblokiran ruas jalan pada mesin routing menggabungkan hasil lookup titik, radius/sektor dari teks rekomendasi VAR/VEN, lingkaran `<area><circle>` pada CAP XML, serta kerucut abu VONA.
