<p align="center">
  <img src="frontend/public/icons/sigap-rute-192.png" width="104" height="104" alt="Logo SIGAP-Rute">
</p>

# SIGAP-Rute

SIGAP-Rute membantu warga melihat posisi mereka terhadap zona bahaya gunung api dan mencari jalan keluar. Aplikasi web ini memadukan rekomendasi MAGMA Indonesia, peta Kawasan Rawan Bencana (KRB) PVMBG, dan jaringan jalan OpenStreetMap.

[Jalankan dengan Docker](#jalankan-dengan-docker) · [Peta offline](#peta-offline) · [Pengembangan](#pengembangan-lokal) · [Dokumentasi](docs/README.md) · [Keamanan](SECURITY.md) · [Lisensi MIT](LICENSE)

> [!IMPORTANT]
> Rute yang dihitung aplikasi adalah perkiraan. Kondisi jalan di lapangan bisa berubah. Periksa waktu pembaruan data dan ikuti arahan petugas. Posisi di luar zona yang terpetakan tidak menjamin keamanan.

## Dokumen pengumpulan MAGMA API Hackathon 2026

Lihat [penggunaan AI, hak penggunaan data, dan komponen](docs/compliance/README.md), [inventaris versi dan lisensi](docs/compliance/components.csv), serta [laporan pemeriksaan keamanan](docs/compliance/AUDIT.md).

Sumber informasi kebencanaan adalah MAGMA Indonesia, PVMBG. SIGAP-Rute bukan kanal peringatan resmi PVMBG. Waktu pembaruan aplikasi menunjukkan kapan data diambil atau snapshot disusun. Rute merupakan perkiraan aplikasi, bukan hasil verifikasi jalan oleh petugas.

## Cara kerja

1. **Izinkan GPS.** SIGAP-Rute memeriksa posisi terhadap poligon KRB dan zona rekomendasi yang tersedia. Anda tetap bisa memilih gunung atau menentukan titik awal di peta secara manual.
2. **Pencarian rute otomatis** dimulai jika posisi yang masih berlaku berada dalam zona satu gunung. Di luar zona, aplikasi tidak mencari rute. Jika zona beberapa gunung bertumpang tindih atau pemeriksaan belum lengkap, ikuti arahan petugas. Saat offline, pemeriksaan terbatas pada paket wilayah yang tersimpan.
3. **Periksa hasilnya.** Jika ada jalur yang memenuhi syarat, peta menampilkan rute, jarak, dan petunjuk arah. Di wilayah yang mendukung pos evakuasi, pengguna juga dapat memilih pos aktif yang sudah diverifikasi.

Relawan dapat mengusulkan pos dan melaporkan hambatan jalan. Operator meninjau laporan sebelum aplikasi menggunakannya untuk memblokir ruas jalan. Setiap pos memiliki masa berlaku verifikasi.

### Cakupan data

| Fitur | Ketersediaan |
| --- | --- |
| Status gunung api | Backend menyimpan katalog MAGMA di PostgreSQL. Ketika layanan terganggu, aplikasi menampilkan salinan terakhir tanpa level aktivitas. Jika belum ada salinan, daftar berasal dari peta KRB bawaan. |
| Zona bahaya | Peta KRB tersimpan dalam proyek. Rekomendasi aktivitas diperbarui dari MAGMA. Ketersediaan kedua lapisan berbeda untuk tiap gunung. |
| Pencarian jalan keluar | Memerlukan batas zona, titik awal yang cukup dekat dengan jalan, dan jaringan jalan yang terhubung ke luar zona. Untuk gunung tanpa graf lokal, backend dapat meminta data jalan di sekitar puncak melalui Overpass. |
| Navigasi offline | Paket bawaan dapat dibuat untuk Merapi dan Semeru. Pengguna perlu mengunduh paket saat masih terhubung ke internet. |

### Saat MAGMA tidak tersedia

GPS tetap diperiksa terhadap poligon KRB yang tersedia. Ketika hanya KRB yang tersedia, aplikasi menunda rute otomatis dan menandai cakupan terbatas. Di perangkat tanpa koneksi, cakupan bergantung pada paket dan peta yang telah tersimpan. Backend memperbarui katalog pada sinkronisasi berkala setelah akses pulih.

Semua permintaan API MAGMA melalui backend. Simpan kredensial dalam variabel lingkungan backend. Setiap percobaan login memakai jatah satu jam per `app_id`. Semua instans yang memakai kredensial sama perlu berbagi PostgreSQL agar batas ini berlaku bersama. Backend menggunakan kembali token sesuai `expired_at`, menyimpan respons dalam cache, dan membatasi interval polling minimal tiga detik.

## Jalankan dengan Docker

Siapkan Git, Docker Compose v2.24 atau lebih baru dengan container Linux, serta kredensial API MAGMA. Jalankan perintah berikut di PowerShell.

```powershell
git clone https://github.com/Mesosfer-AI/SIGAP.git
Set-Location SIGAP
if (!(Test-Path backend/.env)) { Copy-Item backend/.env.example backend/.env }
```

Gunakan PostgreSQL eksternal yang dapat dijangkau dari container backend. File `.env` di root bersifat opsional. Jika sebelumnya memakai PostgreSQL bawaan Compose, periksa database tujuan dan migrasikan data lama sebelum beralih. Mengubah URL tidak memindahkan isi volume `pg_data`. Pertahankan volume dan container lama sampai data terverifikasi.

Jika sudah memiliki `backend/.env`, pertahankan file tersebut. Isi variabel berikut di dalamnya.

| Variabel | Kegunaan |
| --- | --- |
| `DATABASE_URL` | URL koneksi PostgreSQL eksternal. Gunakan hostname yang dapat dijangkau dari Docker. |
| `MAGMA_APP_ID` dan `MAGMA_SECRET_KEY` | Wajib untuk menjalankan backend dalam mode produksi. |
| `REPORT_ADMIN_TOKEN` | Token privat untuk operator yang memverifikasi laporan dan pos. |

Simpan rahasia hanya di backend. Variabel `VITE_*` dapat dibaca pengguna dari hasil build frontend.

Image backend menyertakan graf jalan Merapi dan Semeru. Compose memasang folder `backend/data/packs` untuk [peta offline](#peta-offline) dan pembaruan graf. Jika memakai `SIGAP_PACK_DIR` di `.env` utama, pastikan direktori tersebut ada di host Docker.

```powershell
docker compose up -d --build --wait
docker compose ps
```

Buka **[SIGAP-Rute di localhost:8081](http://localhost:8081)**. Cek [status backend](http://localhost:8081/bff/v1/health) untuk melihat koneksi PostgreSQL dan Valkey, status autentikasi MAGMA, serta waktu sinkronisasi terakhir. Nama layanan Compose tetap `redis`. Valkey memakai volume cache baru. Hapus akses ke volume lama yang mungkin memuat token setelah migrasi diverifikasi. Pastikan hanya satu instalasi memakai kredensial kompetisi dan periksa waktu login terakhir sebelum migrasi karena tabel pembatas baru belum memiliki catatan login lama.

Nginx melayani frontend dan meneruskan `/bff/` serta `/packs/` ke backend Rust. Compose mengatur koneksi Valkey internal. Untuk mengganti port web, atur `FRONTEND_PORT` di `.env` pada direktori utama proyek.

> [!NOTE]
> Gunakan HTTPS untuk akses GPS dan PWA dari perangkat lain. Simpan URL database hanya di backend.

## Peta offline

Graf bawaan di `backend/bundled-graphs` berasal dari © [kontributor OpenStreetMap](https://www.openstreetmap.org/copyright) melalui Overpass dan tersedia dengan lisensi [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/). Versi data 2026.12.1 tidak mencerminkan kondisi jalan secara langsung. Docker mengekstrak graf ke `/app/bundled-graphs` di luar mount. Backend mengutamakan file `.graph.json` di mount dan hanya memakai cadangan bila file tidak ada. Graf yang rusak tetap menghasilkan 503.

Setelah memperbarui kode, jalankan `docker compose up -d --build backend`. Periksa `/bff/v1/regions` untuk memastikan `graph_bytes` positif dan `/bff/v1/regions/merapi/pack` serta `/bff/v1/regions/semeru/pack` mengembalikan 200. Nilai `pmtiles_bytes` bisa tetap nol sampai peta dasar dipasang.

Untuk membuat paket lengkap dari direktori utama, gunakan Python 3.10+ dan koneksi internet. Di Linux atau macOS, pasang CLI `pmtiles` di `PATH` terlebih dahulu. Jika CLI tidak ditemukan, skrip akan mencoba mengunduh versi Windows.

```powershell
python scripts/build_region_packs.py --regions merapi semeru
```

Skrip mengambil peta dasar dari Protomaps dan jalan OpenStreetMap dari Overpass. Hasilnya berupa file `.pmtiles` dan `.graph.json` di `backend/data/packs/`. Compose memasang direktori ini dalam mode baca saja.

Jika paket sudah dibuat di mesin lain, salin kedua jenis file ke folder yang dipasang pada host Docker. Pastikan file dapat dibaca oleh pengguna backend. Jika sebelumnya container dipasang ke folder yang keliru, terapkan ulang lewat `docker compose up -d backend`. Cek endpoint `/bff/v1/regions/merapi/pack` dan `/packs/merapi.pmtiles` melalui alamat aplikasi. Keduanya perlu merespons `200` untuk paket Merapi yang siap diunduh. Lakukan pengecekan yang sama untuk Semeru.

Di aplikasi, buka **Paket**, pilih wilayah, lalu tekan **Unduh Paket Offline**. Setelah selesai, uji dengan memutus koneksi dan membuka kembali peta. Data yang tersimpan di perangkat tidak menerima pembaruan selama offline.

## Pengembangan lokal

Gunakan Rust dengan dukungan edisi 2024, Bun, dan Node.js 24. Siapkan `backend/.env` seperti pada langkah Docker. Pastikan PostgreSQL eksternal juga dapat diakses dari host. Valkey menggunakan protokol Redis.

```powershell
docker compose stop frontend backend
docker compose up -d redis
cargo run --locked --manifest-path backend/Cargo.toml
```

Di terminal kedua, jalankan frontend dari direktori utama.

```powershell
Set-Location frontend
bun install --frozen-lockfile
bun run dev
```

Buka [localhost:5173](http://localhost:5173). Vite meneruskan permintaan API dan paket ke backend di port `8080`. Jalankan satu instance backend saja agar penjadwal tidak memakai kuota MAGMA dua kali.

### Pengujian

```powershell
cargo test --locked --manifest-path backend/Cargo.toml --lib --test bff_integration
Set-Location frontend
bun run typecheck
bun test
bun run build
```

## Keamanan

Laporkan kerentanan secara privat sesuai [kebijakan keamanan](SECURITY.md). Jangan unggah token, koordinat pengguna, atau detail kerentanan ke issue publik. Lihat [laporan audit dependensi](docs/compliance/AUDIT.md) untuk cakupan pemeriksaan dan temuan yang masih terbuka.

## Lisensi

Kode dan dokumentasi asli SIGAP-Rute menggunakan [Lisensi MIT](LICENSE). Sertakan pemberitahuan hak cipta dan teks lisensi saat menyalin atau mendistribusikan bagian substansial perangkat lunak.

Lisensi ini tidak mencakup hak akses API, data MAGMA dan KRB PVMBG, graf OpenStreetMap, peta dasar, maupun materi pihak ketiga. Lihat [ketentuan sumber data dan aset](docs/compliance/README.md) serta [inventaris dependensi](docs/compliance/components.csv).

## Referensi proyek

- [Frontend](frontend/) — React, TypeScript, MapLibre GL, IndexedDB, dan Web Worker untuk pencarian rute.
- [Backend](backend/) — Rust, Axum, PostgreSQL, Redis, dan integrasi MAGMA.
- [Daftar endpoint aktif](backend/src/routes/mod.rs) dan [spesifikasi OpenAPI lokal](http://localhost:8081/bff/v1/openapi.json).
- [Sumber dan pengolahan data KRB](backend/src/hazard/krb_data/README.md) serta [skrip pembuatan paket](scripts/build_region_packs.py).

Data vulkanik bersumber dari [MAGMA Indonesia](https://magma.esdm.go.id/) dan PVMBG. Data jalan © [kontributor OpenStreetMap](https://www.openstreetmap.org/copyright). Peta dasar offline menggunakan [Protomaps](https://protomaps.com/).
