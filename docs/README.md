# SIGAP-Rute — Dokumentasi Proyek (MAGMA API HACK 2026)

**SIGAP-Rute** adalah aplikasi web progresif (*Progressive Web App / PWA*) navigasi evakuasi dinamis berbasis **Offline-First** yang memandu warga dan relawan menuju Titik Kumpul Aman (*Titik Evakuasi Sementara / TES*) dengan memblokir serta menghindari ruas jalan berbahaya secara otomatis berdasarkan data kebencanaan real-time **MAGMA Indonesia (PVMBG — Badan Geologi, Kementerian ESDM)**.

Dokumentasi ini dirancang khusus untuk mendukung tim dalam kompetisi **MAGMA API HACK 2026** (*3-Hari Remote Sprint: 10–13 Desember 2026, Final: 15 Desember 2026 di Holiday Inn Bandung*).

---

## Menjalankan aplikasi dengan Docker

Gunakan Docker Compose v2.24 atau lebih baru dengan container Linux. Dari direktori utama proyek, salin `backend/.env.example` ke `backend/.env` jika file ini belum ada. Isi `MAGMA_APP_ID` dan `MAGMA_SECRET_KEY` untuk menjalankan backend dalam mode produksi. Simpan token admin dan kredensial MAGMA hanya di backend.

```sh
docker compose up -d --build --wait
docker compose ps
```

Buka [SIGAP-Rute](http://localhost:8081) dan cek [status backend](http://localhost:8081/bff/v1/health). Nginx meneruskan `/bff/` dan `/packs/` ke backend di jaringan Compose. Folder `backend/data/packs` dipasang hanya untuk dibaca. Siapkan berkas paket di folder ini untuk unduhan offline.

- Untuk memakai port lain, tetapkan `FRONTEND_PORT` di file `.env` pada direktori utama. Nilai opsional `VITE_POSKO_URL` dan `VITE_POSKO_PUBLIC_KEY` di file yang sama akan terlihat oleh pengguna setelah build.
- Compose memakai PostgreSQL dan Redis internal meskipun URL di `backend/.env` mengarah ke host lain. Untuk instalasi baru di server, tetapkan `POSTGRES_PASSWORD` acak yang aman untuk URL di `.env` sebelum inisialisasi. Nilai bawaan `sigap_dev` hanya untuk pengembangan lokal. Mengganti variabel tidak mengubah kata sandi volume lama.
- Port yang dipublikasikan hanya terikat ke loopback. Untuk akses publik, pasang reverse proxy HTTPS di depan frontend agar GPS dan PWA dapat digunakan.
- Untuk pengembangan dengan Vite dan Cargo di host, jalankan `docker compose up -d postgres redis` saja. Hindari menjalankan dua penjadwal backend dengan kredensial MAGMA yang sama.
- Lihat log dengan `docker compose logs -f frontend backend`. Hentikan layanan dengan `docker compose down` untuk mempertahankan volume data.

## Peta Dokumen Proyek

| No | Dokumen | Fokus Utama | Pembaca Prioritas |
| :-: | :--- | :--- | :--- |
| 00 | **README (Dokumen Ini)** | Indeks dokumentasi, ringkasan solusi, dan tautan artefak API | Seluruh Tim & Juri |
| 01 | [01-PRD.md](01-PRD.md) | Product Requirements Document: masalah, persona, ruang lingkup MoSCoW, kebutuhan fungsional/non-fungsional, dan metrik | PM / Product Lead, Seluruh Tim |
| 02 | [02-MAGMA-API-INTEGRATION.md](02-MAGMA-API-INTEGRATION.md) | Pemetaan lengkap endpoint MAGMA Open API v2 (Tier 1–3), manajemen rate limit, parser anomali payload, transformasi poligon bahaya, dan skema Unified Hazard Snapshot | Backend Engineer, GIS Engineer |
| 03 | [03-SYSTEM-ARCHITECTURE.md](03-SYSTEM-ARCHITECTURE.md) | Arsitektur **BFF Rust (`axum` + `tokio`)** & kontrak `/bff/v1/*`, mesin routing **Hybrid Dijkstra Multi-Target + A\***, dan Offline-First (PMTiles + IndexedDB + Service Worker) | Tech Lead, Backend Rust, Frontend/GIS Engineer |
| 04 | [04-UI-UX-USER-FLOWS.md](04-UI-UX-USER-FLOWS.md) | Alur pengguna (*user flows*), wireframe 6 layar utama (termasuk Simulator Demo Juri), serta prinsip *Disaster-Resilient UX* | UI/UX Designer, Frontend Engineer |
| 05 | [05-HACKATHON-EXECUTION-PLAN.md](05-HACKATHON-EXECUTION-PLAN.md) | Strategi wilayah pilot (Merapi & Semeru), pembagian peran tim (2–4 orang), jadwal sprint 72-jam, *risk register*, dan kerangka pitch deck + live demo | Seluruh Tim & Presenter |
| 06 | [06-MAGMA-API-CRITICAL-FINDINGS.md](06-MAGMA-API-CRITICAL-FINDINGS.md) | **Catatan Temuan Kritis API:** 12 anomali payload nyata (bug `vch_summit`/`vch_asl`, 6 format envelope, HTML Word, WMS grid, `volcano_advisory`), rate limit, & checklist Klinik API | Backend, GIS & Frontend Engineer |

---

## Artefak API Pendamping

Sebelum membangun kode aplikasi, pastikan Postman Collection dan Environment berikut sudah diimpor untuk menguji seluruh endpoint resmi PVMBG:

- **Postman Collection v2.1.0 (44 Endpoint):** [magma-openapi-v2.postman_collection.json](../magma-openapi-v2.postman_collection.json)
- **Postman Environment (`magma-openapi-v2-env`):** [magma-openapi-v2.postman_environment.json](../magma-openapi-v2.postman_environment.json)

---

## Ringkasan Nilai Utama SIGAP-Rute

1. **Multi-Hazard Dynamic Road Blocking:** Menggabungkan zona **Kawasan Rawan Bencana (KRB)** gunung api, radius eksklusi rekomendasi **VAR/VEN**, kerucut sebaran abu vulkanik **VONA**, serta titik kejadian dan kerentanan **Gerakan Tanah** untuk menentukan ruas jalan yang harus diblokir (`HARD_BLOCK`) atau dihindari (`SOFT_PENALTY`).
2. **Rute Keluar Zona Secara Offline:** Paket wilayah menyimpan peta vektor (**PMTiles**), graf jalan OSM, zonasi KRB, dan snapshot bahaya di **IndexedDB**. Browser menghitung rute menuju simpul jalan di luar zona yang dipetakan serta memperhitungkan penutupan jalan yang tersimpan.
3. **Kepatuhan Penuh pada Protokol & Batasan MAGMA API:** Menggunakan **BFF Aggregator Rust (`axum` + `tokio`)** dengan cache terpusat untuk menjaga batas **1 login/jam**, **60 req/menit**, dan **5.000 req/hari** pada `/api/v2/**`, memadukan endpoint publik bebas-token (**CAP XML** & **Geospatial API**), serta menampilkan *disclaimer* resmi PVMBG untuk layer pemodelan provisional (`volcano_advisory`).

---

## Panduan Cepat Memulai Berdasarkan Peran

- **Backend Engineer (`Rust Axum`):** Baca [02-MAGMA-API-INTEGRATION.md](02-MAGMA-API-INTEGRATION.md), [03-SYSTEM-ARCHITECTURE.md](03-SYSTEM-ARCHITECTURE.md) Bagian 6 (Blueprint Rust & Kontrak `/bff/v1/*`), dan [06-MAGMA-API-CRITICAL-FINDINGS.md](06-MAGMA-API-CRITICAL-FINDINGS.md) agar terhindar dari jebakan rate limit, anomali VONA, dan 6 bentuk envelope JSON.
- **Frontend / PWA & GIS Engineer:** Baca [03-SYSTEM-ARCHITECTURE.md](03-SYSTEM-ARCHITECTURE.md), [04-UI-UX-USER-FLOWS.md](04-UI-UX-USER-FLOWS.md), serta [06-MAGMA-API-CRITICAL-FINDINGS.md](06-MAGMA-API-CRITICAL-FINDINGS.md) (`CF-04`, `CF-05`, `CF-08`, `CF-10`, `CF-11`) untuk setup **MapLibre GL + PMTiles + Dexie.js + Web Worker (Hybrid Dijkstra + A\*)**.
- **Product / Pitch Lead:** Gunakan [01-PRD.md](01-PRD.md) dan [05-HACKATHON-EXECUTION-PLAN.md](05-HACKATHON-EXECUTION-PLAN.md) untuk mengunci ruang lingkup MVP, skenario data pilot (Merapi/Semeru), daftar pertanyaan Klinik API 10 Des, serta skrip demo *Airplane Mode* di final Bandung.

## Rilis produksi

### Konfigurasi

- Bangun frontend dengan `bun run build` dari direktori `frontend`. Sajikan `frontend/dist` pada root domain HTTPS. Biarkan `VITE_BFF_BASE_URL` kosong dan teruskan `/bff/*` serta `/packs/*` ke BFF di origin yang sama. Teruskan header `Range` beserta respons parsial PMTiles. HTTPS memungkinkan browser meminta izin lokasi dan mendaftarkan service worker. [Geolocation](https://developer.mozilla.org/en-US/docs/Web/API/Geolocation/getCurrentPosition) · [Service worker](https://developer.mozilla.org/en-US/docs/Web/API/ServiceWorkerContainer/register)
- Build pengembangan dan publik sama-sama menggunakan data MAGMA, graf OSM dari berkas wilayah, dan pos terverifikasi yang tersimpan di PostgreSQL. Fixture simulasi hanya digunakan saat menjalankan tes. Saat pembaruan gagal, aplikasi menandai data MAGMA yang tersimpan sebagai salinan.
- Jalankan BFF dari image hasil build `backend/Dockerfile` dengan konteks `backend/`. Image memakai `SIGAP_ENV=production` secara default. Setel variabel yang sama jika BFF berjalan langsung sebagai biner.
- Atur `DATABASE_URL`, `REDIS_URL`, `MAGMA_APP_ID`, `MAGMA_SECRET_KEY`, dan `REPORT_ADMIN_TOKEN` melalui secret store atau environment BFF. Compose dan `backend/.env.example` berisi konfigurasi lokal. Tempatkan PostgreSQL dan Redis pada jaringan privat. Simpan `REPORT_ADMIN_TOKEN` di sisi operator dan server.
- Pasang arsip `<region>.pmtiles` dan graf `<region>.graph.json` versi rilis pada direktori baca-saja `REGION_PACK_DIR` untuk setiap wilayah yang dibuka. Di produksi, BFF merespons HTTP 503 untuk manifest dan klasifikasi ruas jika graf wilayah belum tersedia. Validasi graf, KRB, dan jalur keluar terhadap rambu evakuasi bersama operator wilayah sebelum publikasi.

### Menambah cakupan navigasi

Untuk menyiapkan wilayah yang ada di katalog MAGMA, siapkan PyShp 2.3.1 pada lingkungan Python khusus, lalu gunakan direktori staging.

```powershell
python scripts/import_pvmbg_krb.py --codes AWU --staging-dir staging-packs
python scripts/build_region_packs.py --definitions staging-packs --output-dir staging-packs --regions awu
bun frontend/scripts/check-zone-exits.ts staging-packs awu
```

Untuk membangun graf dan menguji semua wilayah staging dalam satu batch, jalankan `python scripts/check_staged_regions.py staging-packs --jobs 4 --samples 60`. Hasil disimpan di `route-validation.json`. Wilayah yang sudah selesai diuji dilewati saat batch dijalankan ulang. Gunakan `--regions awu` untuk menguji ulang wilayah tertentu. Hasil ini memeriksa rute terhadap graf dan poligon KRB yang tersedia. Verifikasi lapangan diperlukan sebelum publikasi.

Gunakan `--codes all` untuk menginventarisasi dan menyiapkan semua vektor yang bisa dibaca dari katalog, lalu buat aset per wilayah hasil staging. Importer melaporkan arsip yang tidak tersedia, tidak cocok dengan gunung, atau perlu konversi CRS. Setelah KRB, cakupan jalan, dan rute keluar diverifikasi, salin `<id>.krb.geojson` dan `<id>.graph.json` ke `REGION_PACK_DIR`. Sertakan `<id>.pmtiles` untuk unduhan peta offline. Salin `<id>.region.json` terakhir untuk membuka wilayah pada katalog rute. Backend memeriksa identitas sumber KRB, level II/III, dan apakah poligonnya berada di dalam cakupan paket.

### Verifikasi sebelum publikasi

1. Buka URL HTTPS pada Android Chrome dan iOS Safari. Uji pemberian izin lokasi, titik manual setelah izin ditolak, posisi di luar cakupan, dan posisi yang jauh dari jalan. Evaluasi batas akurasi GPS 60 m dan jarak ke simpul jalan 100 m dengan data lapangan. Unduh ulang paket lama yang belum mencatat sumber graf. Buka ulang PWA dalam mode pesawat dan verifikasi peta serta rute memakai paket terpasang.
2. Periksa `GET /bff/v1/regions/<region>/pack` untuk setiap wilayah yang dibuka. Manifest harus berisi `graph_available_locally: true` dan `pmtiles_available_locally: true`. Kirim `Range: bytes=0-126` ke `/packs/<region>.pmtiles` dan pastikan responsnya HTTP 206 dengan `Content-Range`.
3. Pantau liveness lewat `GET /bff/v1/health`. Periksa kelengkapan wilayah cache, kemajuan `last_sync_at`, status token MAGMA, serta log kegagalan sinkronisasi. Periksa koneksi penyimpanan secara terpisah dan lakukan uji pemulihan cadangan PostgreSQL di staging.

### Pos evakuasi usulan relawan

1. Relawan membuka **Lapor → Usulkan Pos**, memilih pin pada peta, lalu mengirim nama dan kapasitas jika tersedia.
2. Operator membuka **Posko → Verifikasi Pos Evakuasi**, memasukkan token operator, lalu memeriksa koordinat, akses, dan kondisi pos sebelum mempublikasikan usulan. Verifikasi berlaku 24 jam dan bisa diperbarui. Gunakan **Tutup pos** untuk menariknya dari daftar publik.
3. Warga memilih pos di panel peta. Aplikasi menghitung rute hingga akses jalan terpetakan dekat pos jika titik dan aksesnya berada di luar zona bahaya yang dipetakan. Pemilihan pos membutuhkan koneksi untuk memeriksa statusnya. Rute keluar zona tetap tersedia melalui paket offline.
