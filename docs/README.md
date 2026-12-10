# SIGAP-Rute — Dokumentasi Proyek (MAGMA API HACK 2026)

**SIGAP-Rute** adalah aplikasi web progresif (*Progressive Web App / PWA*) navigasi evakuasi dinamis berbasis **Offline-First** yang memandu warga dan relawan menuju Titik Kumpul Aman (*Titik Evakuasi Sementara / TES*) dengan memblokir serta menghindari ruas jalan berbahaya secara otomatis berdasarkan data kebencanaan real-time **MAGMA Indonesia (PVMBG — Badan Geologi, Kementerian ESDM)**.

Dokumentasi ini dirancang khusus untuk mendukung tim dalam kompetisi **MAGMA API HACK 2026** (*3-Hari Remote Sprint: 10–13 Desember 2026, Final: 15 Desember 2026 di Holiday Inn Bandung*).

---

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
2. **100% Routing & Peta Berjalan Saat Sinyal Mati Total (*Airplane Mode*):** Paket wilayah (*Offline Region Pack*) menyimpan peta vektor (**PMTiles**), graf jalan OSM, dan *snapshot* poligon bahaya terbaru di **IndexedDB**, sehingga perhitungan ulang rute (**Hybrid Dijkstra Multi-Target + A\***) terjadi lokal di browser (< 500 ms) tanpa ketergantungan server.
3. **Kepatuhan Penuh pada Protokol & Batasan MAGMA API:** Menggunakan **BFF Aggregator Rust (`axum` + `tokio`)** dengan cache terpusat untuk menjaga batas **1 login/jam**, **60 req/menit**, dan **5.000 req/hari** pada `/api/v2/**`, memadukan endpoint publik bebas-token (**CAP XML** & **Geospatial API**), serta menampilkan *disclaimer* resmi PVMBG untuk layer pemodelan provisional (`volcano_advisory`).

---

## Panduan Cepat Memulai Berdasarkan Peran

- **Backend Engineer (`Rust Axum`):** Baca [02-MAGMA-API-INTEGRATION.md](02-MAGMA-API-INTEGRATION.md), [03-SYSTEM-ARCHITECTURE.md](03-SYSTEM-ARCHITECTURE.md) Bagian 6 (Blueprint Rust & Kontrak `/bff/v1/*`), dan [06-MAGMA-API-CRITICAL-FINDINGS.md](06-MAGMA-API-CRITICAL-FINDINGS.md) agar terhindar dari jebakan rate limit, anomali VONA, dan 6 bentuk envelope JSON.
- **Frontend / PWA & GIS Engineer:** Baca [03-SYSTEM-ARCHITECTURE.md](03-SYSTEM-ARCHITECTURE.md), [04-UI-UX-USER-FLOWS.md](04-UI-UX-USER-FLOWS.md), serta [06-MAGMA-API-CRITICAL-FINDINGS.md](06-MAGMA-API-CRITICAL-FINDINGS.md) (`CF-04`, `CF-05`, `CF-08`, `CF-10`, `CF-11`) untuk setup **MapLibre GL + PMTiles + Dexie.js + Web Worker (Hybrid Dijkstra + A\*)**.
- **Product / Pitch Lead:** Gunakan [01-PRD.md](01-PRD.md) dan [05-HACKATHON-EXECUTION-PLAN.md](05-HACKATHON-EXECUTION-PLAN.md) untuk mengunci ruang lingkup MVP, skenario data pilot (Merapi/Semeru), daftar pertanyaan Klinik API 10 Des, serta skrip demo *Airplane Mode* di final Bandung.
