# Kebijakan keamanan SIGAP-Rute

Tim meninjau laporan untuk kode terbaru di cabang `main`. Jika masalah muncul pada versi lain, sertakan commit atau versi build yang terdampak. Jangan menguji temuan di layanan produksi atau memakai data lokasi orang lain.

## Melaporkan kerentanan aplikasi

1. Buka [tab Security di GitHub](https://github.com/Mesosfer-AI/SIGAP/security). Jika tersedia, pilih **Report a vulnerability** untuk mengirim laporan privat.
2. Jika tab atau tombol tersebut tidak tersedia, hubungi pengelola repositori melalui kanal privat tim. Jika belum memiliki kontak, buka issue hanya untuk meminta kanal privat. Jangan cantumkan rincian temuan di sana.
3. Dalam laporan privat, sertakan versi, komponen, dampak, waktu penemuan beserta zona waktu, dan langkah reproduksi minimal pada instalasi lokal. Pakai data uji. Samarkan koordinat, identitas pelapor, token, cookie, dan informasi koneksi sebelum melampirkan tangkapan layar atau log.

Prioritaskan laporan yang menyangkut kebocoran lokasi, perubahan status bahaya, manipulasi rute, serta verifikasi laporan atau pos tanpa izin. Jika temuan memengaruhi keselamatan, hentikan penggunaan fitur yang terdampak dan ikuti informasi resmi serta arahan petugas.

## MAGMA API Hackathon 2026

Jangan melakukan pemindaian, pengujian penetrasi, atau percobaan akses di luar izin terhadap MAGMA dan sistem PVMBG. Jika menemukan kerentanan secara tidak sengaja, hentikan pemeriksaan. Laporkan secara tertutup kepada panitia melalui kanal resmi paling lambat 1 × 24 jam sejak ditemukan. Sertakan waktu, bagian terdampak, dan langkah yang sudah terjadi. Jangan meneruskan detail melalui issue, forum, atau grup peserta. Tunggu konfirmasi perbaikan dari panitia sebelum mengungkapkan temuan.

Jika kredensial MAGMA hilang atau terpapar, **segera laporkan kepada panitia** untuk pencabutan dan penggantian. Jangan kirim nilai rahasia ke repositori ini. Ikuti [ketentuan teknis dan keamanan panitia](https://docs.google.com/document/d/1kAuE3yvDjmgc-K29_XhJY_PrXxU30ou1/edit).

## Panduan untuk pengelola

- Gunakan HTTPS pada deployment daring. Batasi akses PostgreSQL dan Valkey ke jaringan internal atau host lokal.
- Gunakan [contoh Compose](.env.example) dan [contoh backend](backend/.env.example) sebagai templat. Simpan nilai asli di luar Git, batasi izin baca, dan jangan memasukkan rahasia ke variabel `VITE_*`.
- Batasi `REPORT_ADMIN_TOKEN` pada operator berwenang. Jika bocor, ganti token di server, mulai ulang backend dan periksa riwayat verifikasi serta pencabutan laporan dan pos.
- Jika password database bocor, rotasi di PostgreSQL dan perbarui konfigurasi layanan. Menghapus nilai dari Git saja tidak mencabut akses. Periksa salinan log, cadangan, dan artefak build yang mungkin ikut terdampak.
- Tinjau laporan secara privat, batasi dampak, dan uji perbaikan dengan kasus regresi lokal. Hubungi pelapor melalui kanal yang sama dan koordinasikan publikasi setelah perbaikan tersedia.
- Sebelum rilis, ulangi [audit dependensi](docs/compliance/AUDIT.md) dan tinjau temuan berdasarkan target deployment.
