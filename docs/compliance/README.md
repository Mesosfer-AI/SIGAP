# Lampiran SIGAP-Rute untuk MAGMA API Hackathon 2026

## Asisten AI dan materi demo

| Alat | Penggunaan |
| --- | --- |
| OpenAI Codex dan subagent | Membantu menulis dan meninjau kode frontend dan backend, pengujian, audit dependensi, dokumentasi, penyusunan adegan dan penyuntingan demo. |
| ElevenLabs, suara Siti | Sintesis narasi bahasa Indonesia dari naskah demonstrasi. Tidak diperlukan saat aplikasi berjalan. |
| Remotion 4.0.549 | Komposisi dan render rekaman aplikasi. Alat produksi video, di luar runtime aplikasi. |

Tim bertanggung jawab atas hasil akhir. Sebelum menyerahkan video, pastikan hak distribusi suara, musik, logo, dan aset visual sesuai dengan lisensi saat pembuatannya. Lengkapi daftar ini jika anggota tim memakai alat lain.

Font video cocok secara SHA-256 dengan Plus Jakarta Sans Latin 800 dari @fontsource/plus-jakarta-sans 5.3.1 (OFL-1.1). Musik latar dibuat dengan skrip lokal score.mjs. Simpan bukti hak penggunaan narasi Siti sesuai paket ElevenLabs saat pembuatan, termasuk bila video diserahkan untuk dipublikasikan ulang oleh penyelenggara.

## Inventaris

[Daftar komponen](components.csv) memuat nama, versi, sumber dan lisensi dari metadata Cargo, Bun dan paket Python. Versi alat Python opsional ditetapkan di [requirements-tools.txt](../../scripts/requirements-tools.txt). Kunci versi produksi ada di Cargo.lock dan bun.lock. Komponen berikut memakai tag image atau versi antarmuka sesuai konfigurasi, bukan hasil inspeksi server.

| Komponen | Versi atau edisi | Sumber dan lisensi |
| --- | --- | --- |
| PostgreSQL eksternal | Sesuai server yang digunakan | [PostgreSQL License](https://www.postgresql.org/about/licence/) |
| Valkey | 8.1-alpine | [BSD-3-Clause](https://github.com/valkey-io/valkey/blob/8.1/COPYING) |
| NGINX | stable-alpine | [BSD-2-Clause](https://nginx.org/LICENSE) |
| Bun, Node.js, Rust | 1, 24, 1 | [Bun MIT](https://github.com/oven-sh/bun), [Node.js MIT dan komponen terkait](https://github.com/nodejs/node/blob/main/LICENSE), [Rust MIT atau Apache-2.0](https://www.rust-lang.org/policies/licenses) |
| Debian dan Alpine | bookworm-slim dan tag Alpine di Dockerfile/Compose | [Debian](https://www.debian.org/legal/licenses/), [Alpine](https://pkgs.alpinelinux.org/), lisensi tiap paket mengikuti distribusi |
| MAGMA Indonesia, PVMBG | API v2, CAP dan geohazard publik sesuai koleksi panitia | [Koleksi](../collection/magma-openapi-v2.postman_collection.json), penggunaan terbatas sesuai ketentuan kompetisi. Akses tidak mengalihkan hak atas data. |
| Peta KRB PVMBG | Merapi 2010, Semeru 2021, edisi wilayah lain sesuai metadata GeoJSON | [Berkas sumber dan metadata](../../backend/src/hazard/krb_data/). Tim menyampaikan adanya izin. Bukti dan cakupan persetujuan panitia untuk endpoint VSI dan distribusi ulang belum dilampirkan. |
| OpenStreetMap dan Overpass | Graf 2026.12.1 serta kueri dinamis | © [kontributor OpenStreetMap](https://www.openstreetmap.org/copyright), ODbL 1.0. [Kebijakan tile](https://operations.osmfoundation.org/policies/tiles/). |
| Protomaps dan go-pmtiles | Build peta sesuai tanggal unduhan, CLI 1.31.2 | [Atribusi data](https://protomaps.com/basemaps), [CLI BSD-3-Clause](https://github.com/protomaps/go-pmtiles). Simpan tanggal build dan atribusi layer ketika memasang arsip. |

## Pemeriksaan yang masih memerlukan tim

- Arsipkan jawaban panitia dan cek apakah mencakup distribusi ulang KRB di repositori publik sebelum mengimpor ulang. Flag `--approved-source` hanya mencatat konfirmasi operator. Jangan gunakan tanpa persetujuan.
- Contoh pertanyaan untuk kanal resmi panitia — Apakah tim diizinkan memakai endpoint unduh vektor KRB di portal VSI ESDM di luar koleksi Postman MAGMA, menyimpan GeoJSON hasil konversi di repo publik, serta menyertakannya dalam aplikasi dan video? Apa kewajiban lisensi serta atribusinya?
- Cek pendaftaran tiap anggota, penunjukan ketua, dan dokumen pengalihan hak ekonomi yang ditandatangani seluruh anggota. Pisahkan hak atas komponen pihak ketiga.
- Sertakan MP4 demonstrasi secara terpisah. Uji tautan HTTPS, kesesuaian status dengan MAGMA dan waktu pembaruan sebelum menyerahkan. Hentikan pemakaian kredensial sesuai jadwal panitia.
