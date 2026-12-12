# Pemeriksaan dependensi dan keamanan SIGAP-Rute

Pemeriksaan lokal 12 Desember 2026 dengan audit ulang dependensi backend pada 13 Desember 2026 untuk pengumpulan MAGMA API Hackathon. Hasil ini berlaku pada revisi kerja yang menyertakan laporan ini. Tidak ada pemindaian terhadap sistem PVMBG.

## Hasil

| Pemeriksaan | Cakupan dan bukti | Hasil |
| --- | --- | --- |
| Bun 1.4.4 | [Hasil JSON](bun-audit.json), 444 entri npm dalam inventaris frontend | Empat advisory sedang pada glob 11.1.0 dan minimatch 10.2.6 melalui Workbox. Setelah override glob 15.0.3, hasil audit kosong. Pengujian dan build PWA berhasil. |
| OSV | [Hasil querybatch](osv.json) untuk 324 versi Cargo dan 4 dependensi langsung Python pada [inventaris](components.csv) | Enam pasangan nama dan versi Cargo memiliki advisory. Tidak ada kecocokan pada empat versi Python yang diperiksa. |
| Git | 17 commit lokal, pencocokan pola pada penambahan teks | Ditemukan kata sandi contoh database lama dan nilai fixture pengujian. Tidak ditemukan bukti Secret Key MAGMA aktif pada pola yang diperiksa. Riwayat lama tetap ada. Rotasi wajib bila nilai lama pernah digunakan. |

## Tindak lanjut

- Dua advisory parser CAP [RUSTSEC-2026-0194](https://rustsec.org/advisories/RUSTSEC-2026-0194.html) dan [RUSTSEC-2026-0195](https://rustsec.org/advisories/RUSTSEC-2026-0195.html) ditangani dengan quick-xml 0.41.0. Parser dan pengujian telah disesuaikan.
- Migrasi dari chrono 0.4.45 ke Jiff 1.1.1 menghapus dependensi yang terkena [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543.html). Audit ulang tidak menemukan kecocokan OSV untuk Jiff. Backend mempertahankan kolom PostgreSQL TIMESTAMPTZ dan format waktu ISO dengan offset. Uji baca dan tulis pada PostgreSQL masih diperlukan.
- atomic-polyfill, tiga versi heapless, libsqlite3-sys, dan rsa tercantum pada metadata resolusi. Keenam pasangan tersebut tidak muncul dalam graf Windows x86_64 MSVC maupun graf Linux yang diperiksa dengan `cargo tree --locked --offline --target x86_64-unknown-linux-gnu --edges normal,build`. Periksa kembali jika target atau fitur berubah. Audit ini belum memindai image, sistem operasi, dependensi transitif Python atau alat produksi video.
- Pembatas login memakai reservasi atomik PostgreSQL per App ID sebelum pengiriman, termasuk saat upstream gagal. Gunakan database yang sama untuk seluruh replika. Jangan menjalankan server lokal dan produksi dengan pasangan kredensial yang sama pada database terpisah.
- Pemeriksaan Git mencakup pola penugasan kredensial, koneksi PostgreSQL, header bearer panjang, JWT dan kunci privat. Pemeriksaan ini tidak membuktikan seluruh riwayat bebas rahasia. Bila ada indikasi kredensial kompetisi bocor, hentikan penggunaan dan laporkan segera secara privat kepada panitia.

## Validasi lokal

- Backend Rust lulus 188 tes unit, 26 tes integrasi dan satu tes terpisah untuk graf bawaan saat folder paket kosong.
- Frontend lulus 58 tes, pemeriksaan TypeScript dan build PWA. Python lulus 6 tes untuk posko.
- Konfigurasi Compose menggunakan PostgreSQL eksternal melalui `DATABASE_URL` di `backend/.env`. Konektivitas database produksi dan migrasi data perlu diuji saat deployment.

## Cara mengulang

Di frontend jalankan `bun install --frozen-lockfile`, `bun audit --json`, `bun test`, `bun run typecheck`, dan `bun run build`. Di backend jalankan `cargo metadata --locked --format-version 1`, `cargo tree --locked` dan `cargo test --locked`. Kirim hanya nama serta versi paket publik dari metadata Cargo dan daftar Python ke [OSV querybatch](https://google.github.io/osv.dev/api/post-v1-querybatch/), dengan ekosistem crates.io atau PyPI. Hasil JSON menyimpan pasangan yang cocok beserta ID advisory. Jangan sertakan variabel lingkungan, kode aplikasi, atau token.
