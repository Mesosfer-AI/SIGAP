# 05 — Rencana Eksekusi Hackathon 3 Hari & Strategi Pitch Final

Dokumen ini menyelaraskan pembangunan **SIGAP-Rute** dengan jadwal resmi **MAGMA API HACK 2026** (berdasarkan poster resmi Kementerian ESDM — Badan Geologi):

- **10 Des 2026:** Klinik Penjelasan Rules & Resources (API) serta Kick-Off Hackathon
- **10–13 Des 2026:** Hackathon *3-Hari Remote Sprint* (Work From Anywhere)
- **14 Des 2026:** Penilaian Top Project (seleksi 6 tim finalis)
- **15 Des 2026:** Presentasi Final & Penyerahan Hadiah untuk 6 Top Project di **Holiday Inn Bandung**

---

## 1. Strategi Wilayah Pilot Demo (Jangan Coba Semua Gunung Sekaligus!)

Untuk sprint 72 jam, memilih **2 kawasan gunung api paling aktif dengan data MAGMA terlengkap** jauh lebih efektif daripada mencoba men-generate paket peta offline seluruh Indonesia secara mentah:

| Wilayah Pilot | Kode & Smithsonian ID | Keunggulan Data di MAGMA API untuk Demo |
| :--- | :--- | :--- |
| **1. Kawasan G. Merapi** *(Sleman — Magelang — Boyolali — Klaten)* | `MER` (`263250`) | Sering berstatus **Level III (Siaga)**; respons `my-location` sangat kaya (KRB III `indga=3`, kerentanan gerakan tanah `Tinggi`, gempa, dan `volcano_advisory`); jaringan jalan OSM & titik barak pengungsian/TES Sleman-Magelang sangat lengkap. |
| **2. Kawasan G. Semeru** *(Lumajang — Malang)* | `SMR` (`263300`) | Aktif merilis **VONA (`ORANGE`)** dengan arah pergerakan abu (mis. ke selatan) dan **VEN** dengan rekomendasi sektoral terukur (**Besuk Kobokan 13–17 km**, radius kawah **5 km**); sangat kuat untuk menunjukkan *auto-reroute* menghindari jalur lahar & abu VONA. |

---

## 2. Pembagian Peran Tim (2–4 Mahasiswa)

### Opsi Tim 4 Orang (Ideal)
| Peran | Tanggung Jawab Utama | Artefak / Output |
| :--- | :--- | :--- |
| **1. Backend & MAGMA API Engineer** | BFF **Rust (`axum` + `tokio`)**: token manager `/api/login/stakeholder`, polling & rate-limit guard `/api/v2/**` + parser XML (`quick-xml`), generator **Unified Hazard Snapshot** (pure-Rust Haversine GeoJSON). | Server BFF Rust deployed HTTPS + endpoint `/bff/v1/hazards/snapshot` & `/bff/v1/reports`. |
| **2. GIS, Offline & Routing Engineer** | Ekstraksi PMTiles & graf jalan OSM wilayah Merapi/Semeru (via Rust `osmpbf` / Overpass), skema Dexie.js IndexedDB, **Web Worker Hybrid Dijkstra Multi-Target + A\* + RBush + Turf.js** (`HARD_BLOCK` / `SOFT_PENALTY`). | Region Pack `.pmtiles` + `graph.json`, mesin routing < 300ms di Web Worker. |
| **3. Frontend PWA & UI/UX Engineer** | Aplikasi React + Vite + MapLibre GL JS + `vite-plugin-pwa`, 6 layar utama (beranda, navigasi aktif, manajer offline, info PVMBG, lapor relawan, simulator), Web Speech API audio. | PWA installable yang lolos uji **Airplane Mode** di desktop & HP Android. |
| **4. Data Curation, QA & Pitch Lead** | Kurasi koordinat TES BPBD + validasi via `my-location`, skrip pengujian offline & edge case, dokumentasi README/submission, desain Pitch Deck & latihan **Live Demo 3 Menit**. | Dataset TES tervalidasi, video backup demo, Pitch Deck final. |

*(Untuk tim 2–3 orang: Peran 4 digabungkan dengan Peran 1 dan 3; kurasi data & QA dikerjakan bersama di Hari 1 pagi dan Hari 3 sore.)*

---

## 3. Timeline Eksekusi 3-Hari Remote Sprint (10–13 Des 2026)

### Hari 0 — 10 Desember 2026 (Klinik API & Kick-Off)
| Waktu | Aktivitas Kunci | Target Selesai |
| :--- | :--- | :--- |
| **Sesi Klinik** | Catat aturan resmi, kriteria penilaian juri, dapatkan `app_id` & `secret_key`, tanyakan layer `WMS` yang dibuka untuk peserta (`map-layer/layers`). | Kredensial aktif & diuji di Postman. |
| **Malam (2–3 jam)** | Inisiasi monorepo (`apps/web` PWA + `apps/bff` **Rust Axum**), test `POST /api/login/stakeholder` dan `GET /api/v2/volcano/*` lewat Postman Collection, mulai ekstrak `.pmtiles` & graf OSM Merapi + Semeru (via Rust `osmpbf` / Overpass). | Repo berjalan & aset peta dasar Merapi/Semeru siap. |

### Hari 1 — 11 Desember 2026 (Fondasi Data, BFF & Peta Offline)
| Blok Waktu | Backend Engineer (`Rust Axum`) | GIS / Routing Engineer | Frontend PWA Engineer |
| :--- | :--- | :--- | :--- |
| **Pagi** | Implementasi token manager (`tokio::sync::Mutex`) + scheduler polling Tier 1 (VAR, VEN, VONA, Gerakan Tanah, CAP XML `quick-xml`) dengan parser `serde_json` defensif. | Finalisasi kompresi graf jalan OSM Merapi & Semeru (`nodes` + `edges` + kecepatan jalan) & kurasi ~15–20 TES per wilayah yang lolos `my-location`. | Setup Vite + React + MapLibre GL + Tailwind + `vite-plugin-pwa` (Workbox). |
| **Siang** | Bangun **Hazard Geometry Engine** (regex radius rekomendasi + pure-Rust Haversine lingkaran/sektor VONA + buffer longsor + sanitasi `ammonia`) menjadi `/bff/v1/hazards/snapshot`. | Implementasi skema **Dexie.js** (`regionPacks`, `vectorTiles`, `roadGraphs`, `hazardSnapshots`, `shelters`, `outbox`). | Integrasi `pmtiles://` protocol di MapLibre + rendering marker gunung api, KRB, dan poligon hazard. |
| **Malam** | Deploy BFF Rust (Docker multi-stage ke Fly.io/Railway/Render) + endpoint `GET /bff/v1/regions/:id/pack`. | Implementasi mesin **Hybrid Dijkstra Multi-Target** di Web Worker (mencari Top-3 TES terdekat) sebelum penalti bahaya ditambahkan. | Bangun layar **Manajer Paket Offline** (unduh PMTiles + graf ke IndexedDB) & uji buka peta tanpa Wi-Fi. |

### Hari 2 — 12 Desember 2026 (Routing Penghindar Bahaya, Reroute & Fitur Relawan)
| Blok Waktu | Backend Engineer (`Rust Axum`) | GIS / Routing Engineer | Frontend PWA Engineer |
| :--- | :--- | :--- | :--- |
| **Pagi** | Tambahkan endpoint Tier 2 (`press-release` anti-hoaks, `visual` CCTV, `area`) ke snapshot BFF & endpoint `POST /bff/v1/reports` untuk relawan. | Hubungkan `RBush` + `Turf.js` di Web Worker untuk `HARD_BLOCK` & `SOFT_PENALTY` serta mode **A\*** cepat untuk *auto-reroute* ke TES terpilih. | Bangun **Layar Navigasi Aktif** (rute hijau, rute lama terblokir merah, banner reroute, jarak & waktu). |
| **Siang** | Uji beban rate limit BFF & validasi penanganan `volcano_advisory` + anomali field `vch_summit`/`vch_asl` VONA (`quick-xml` CAP fallback). | Implementasi *escape-from-hazard* fallback bila posisi awal pengguna sudah di dalam poligon bahaya. | Bangun **Panel Info Resmi PVMBG (VONA/VEN/CCTV/Anti-Hoaks)** & **Cek Lokasi (`my-location`)**. |
| **Malam** | Siapkan preset **Mode Simulasi Bencana** (JSON skenario erupsi, VONA berbalik arah, longsor memutus jembatan). | Integrasi `volunteerReportsOutbox` (blokir lokal instan) + sinkronisasi Background Sync saat online kembali. | Bangun **Layar Lapor Jalur Terputus** & **Panel Simulator Demo Juri** + panduan suara Bahasa Indonesia. |

### Hari 3 — 13 Desember 2026 (Feature Freeze, Uji Airplane Mode & Pengemasan)
| Blok Waktu | Fokus Utama Seluruh Tim |
| :--- | :--- |
| **Pagi (09:00–13:00)** | **Integrasi End-to-End & Feature Freeze:** Seluruh fitur P0/P1 wajib terhubung. Tidak boleh menambah fitur baru setelah pukul 14:00. |
| **Siang (13:00–17:00)** | **Uji Ketahanan Offline Nyata:** Uji di minimal 2 HP Android + laptop: unduh Region Pack → aktifkan **Airplane Mode** → tutup tab → buka ulang PWA → jalankan skenario simulasi longsor & VONA → pastikan rute terhitung ulang `< 1 detik` tanpa error konsol. |
| **Malam (17:00–22:00)** | **Polish UI, Video Backup & Submission:** Perbaiki bug visual/teks disclaimer, rekam video demo *continuous* tanpa potong (*one-take*) sebagai cadangan bila internet venue bermasalah, dan susun README + materi pengumpulan tepat sebelum tenggat. |

---

## 4. Risk Register & Rencana Mitigasi

| Risiko | Probabilitas | Dampak | Rencana Mitigasi Konkret |
| :--- | :---: | :---: | :--- |
| **Kena Rate Limit `429` Login (1x/jam) atau `/api/v2` (5.000/hari)** | Sedang | Tinggi | Jangan pernah memanggil `/api/login/stakeholder` atau `/api/v2` dari frontend. Simpan token persisten di server BFF; gunakan cache TTL 5–15 menit dan `CAP feed` bebas kuota sebagai trigger perubahan. |
| **CORS / Bbox Error pada Endpoint `WMS Layer`** | Tinggi | Sedang | Gunakan proxy endpoint atau pastikan format request WMS tepat (`version=1.1.1&tiled=true&srs=EPSG:3857&styles=&bbox={bbox-epsg-3857}`). Jika CORS WMS ketat di browser, proksikan tile via BFF dengan cache header atau tampilkan overlay GeoJSON di MapLibre. |
| **Ukuran PMTiles / Graf OSM Terlalu Besar (> 80 MB)** | Sedang | Sedang | Batasi zoom maksimum vektor PMTiles sampai `z14` (sudah sangat detail untuk jalan desa/evakuasi) dan pangkas properti OSM yang tidak perlu (`nodes` + `edges` minimal saja). |
| **GPS Indoor Tidak Akurat di Lokasi Final (Holiday Inn Bandung)** | Sangat Tinggi | Tinggi | Jangan andalkan GPS asli di dalam ballroom Bandung (yang akan menempatkan user di Bandung, bukan di lereng Merapi!). Sediakan tombol **"Gunakan Lokasi Pilot (Lereng Merapi / Semeru)"** di antarmuka demo agar simulasi posisi warga langsung akurat. |
| **Wi-Fi Venue Final Tidak Stabil** | Tinggi | Sedang | Keunggulan utama SIGAP-Rute adalah **Offline-First** — justru kondisi Wi-Fi mati bisa dijadikan pembuktian live! Tetap siapkan rekaman video demo one-take sebagai cadangan paling aman. |
| **Parser Regex Rekomendasi Gagal Mengenali Pola Baru** | Sedang | Sedang | Siapkan fallback radius aman berdasarkan level `ga_status` dan selalu uji parser terhadap seluruh korpus teks rekomendasi aktual yang ada di contoh respons koleksi Postman. |

---

## 5. Strategi Penilaian & Kerangka Pitch Deck Final (15 Des 2026)

### 5.1 Kerangka Pitch Deck (10 Slide · 5–7 Menit)
1. **Cover:** SIGAP-Rute — Navigasi Evakuasi Dinamis & Offline-First Berbasis MAGMA Indonesia.
2. **Masalah Nyata:** Mengapa Google Maps gagal saat erupsi (buta KRB/VONA/longsor + sinyal seluler padam di blank spot).
3. **Solusi:** Arsitektur *Hazard-Aware Offline Routing* — menghubungkan data PVMBG langsung ke graf jalan lokal di browser warga.
4. **Integrasi Cerdas MAGMA API:** Menampilkan bagaimana 13 endpoint inti (VAR, VEN, VONA, Gerakan Tanah, `my-location`, CAP XML, WMS) diolah aman via BFF Rust + Hazard Geometry Engine (sebutkan kepatuhan rate limit & disclaimer `volcano_advisory`).
5. **Arsitektur Teknis & Offline-First:** Diagram ringkas Rust Axum BFF + PMTiles + IndexedDB + **Hybrid Dijkstra Multi-Target & A\*** di Web Worker (`HARD_BLOCK` vs `SOFT_PENALTY`).
6. **LIVE DEMO (3 Menit — Jantung Presentasi!)** — *lihat skenario di bawah*.
7. **Kesiapan Lapangan & Anti-Hoaks:** Fitur lapor relawan offline-outbox & verifikasi CCTV/Laporan Khusus PVMBG.
8. **Dampak Penyelamatan & Skalabilitas:** Potensi penerapan di seluruh 127 gunung api aktif dan wilayah rawan longsor Indonesia bersama BPBD.
9. **Roadmap Pasca-Hackathon:** Integrasi gempa/tsunami, Web Push berbasis CAP feed, dan kolaborasi dataset TES BPBD nasional.
10. **Penutup & Tim:** Call-to-action + profil tim mahasiswa.

### 5.2 Skrip Live Demo 3 Menit (*"The Airplane Mode Reroute Moment"*)
1. **Menit 0:00–0:45 (Mode Online & Data Asli MAGMA):** Tunjukkan peta Kawasan G. Merapi / Semeru dengan data asli dari BFF (status gunung api, lokasi warga via `my-location`, rekomendasi resmi PVMBG, dan panel info anti-hoaks/CCTV). Tunjukkan status **Paket Offline: Siap**.
2. **Menit 0:45–1:15 (Putuskan Koneksi di Depan Juri):** Matikan Wi-Fi / aktifkan **Airplane Mode** langsung di perangkat demo (dan buka tab Network DevTools bila pakai laptop untuk membuktikan **0 request keluar**). Reload halaman — aplikasi langsung terbuka seketika!
3. **Menit 1:15–2:15 (Evakuasi & Auto-Reroute Saat Offline):** Klik **"EVAKUASI SEKARANG"** → rute aman menuju TES muncul seketika (`< 500 ms`). Lalu buka **Simulator / Lapor Relawan**, picu **Longsor Memutus Jalur Utama + Perubahan Arah Abu VONA** → saksikan di layar rute langsung terblokir merah dan dalam hitungan milidetik berbelok otomatis mencari jalur alternatif aman + membacakan instruksi suara Bahasa Indonesia!
4. **Menit 2:15–3:00 (Sinkronisasi Kembali):** Nyalakan kembali Wi-Fi → tunjukkan laporan relawan di antrean IndexedDB otomatis tersinkronisasi ke BFF tanpa kehilangan data.
