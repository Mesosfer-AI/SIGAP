# 04 — Alur Pengguna, Wireframe & Prinsip UX Darurat (SIGAP-Rute)

Dalam situasi darurat letusan gunung api atau tanah longsor, pengguna berada di bawah tekanan panik, pencahayaan buruk (hujan abu/malam hari), dan keterbatasan sinyal. Dokumen ini merancang alur interaksi paling singkat (*minimum taps to safety*) beserta wireframe 6 layar utama **SIGAP-Rute**.

---

## 1. Alur Pengguna Utama (*User Flows*)

```mermaid
flowchart LR
    subgraph FLOW1["1. Persiapan Offline (Saat Ada Sinyal)"]
        F1A["Buka PWA SIGAP-Rute"] --> F1B["Pilih Wilayah Rawan (mis. Merapi / Semeru)"]
        F1B --> F1C["Klik Unduh Paket Offline"]
        F1C --> F1D["Simpan PMTiles, Graf OSM, TES & Snapshot MAGMA ke IndexedDB"]
        F1D --> F1E["Status: Siap Offline 100%"]
    end

    subgraph FLOW2["2. Evakuasi Darurat & Auto-Reroute (Online atau Airplane Mode)"]
        F2A["Buka Aplikasi / Deteksi Posisi GPS"] --> F2B["Cek Keamanan Lokasi + Zona Bahaya Aktif"]
        F2B --> F2C["Klik 1 Tombol: EVAKUASI SEKARANG"]
        F2C --> F2D["Web Worker: Dijkstra Multi-Target (TES) & A* (Reroute)"]
        F2D --> F2E{"Ada Blokir Baru? (Longsor / VONA / Simulator)"}
        F2E -->|"Ya"| F2F["Hitung Ulang Rute Alternatif (< 500ms) + Banner & Suara"]
        F2F --> F2D
        F2E -->|"Tidak"| F2G["Tiba di Titik Kumpul Aman (TES)"]
    end

    subgraph FLOW3["3. Laporan Jalur Putus Relawan"]
        F3A["Relawan Klik Lapor Jalur Putus"] --> F3B["Pin Lokasi + Pilih Kategori (Longsor/Lahar/Jembatan)"]
        F3B --> F3C["Blokir Rute Lokal Langsung + Masuk Antrean Outbox"]
        F3C --> F3D{"Sinyal Tersedia?"}
        F3D -->|"Ya"| F3E["Kirim ke BFF (Sync Selesai)"]
        F3D -->|"Tidak"| F3F["Tunggu Background Sync Otomatis"]
    end
```

---

## 2. Inventaris & Wireframe 6 Layar Utama

### Layar 1: Peta Evakuasi Utama (*Home / Situation Map*)
Tampilan default saat PWA dibuka: langsung menampilkan peta, posisi pengguna, lapisan bahaya aktif, status jaringan, dan satu tombol aksi darurat yang dominan.

```text
+-------------------------------------------------------+
| [SIGAP-Rute]    (•) ONLINE | Snapshot 10:15   [Sim]   |
+-------------------------------------------------------+
| STATUS LOKASI ANDA: [!] KRB II G. MERAPI (SIAGA III)  |
| Zona Gerakan Tanah: Kerentanan Menengah               |
| *Pemodelan Lahar (Provisional): survei deliniasi...*  |
+-------------------------------------------------------+
|                                                       |
|        /\  G. MERAPI (Level III · VONA ORANGE)        |
|       /  \    ((( Radius Bahaya 3 km - BLOKIR )))     |
|      /    \       \  Kerucut Abu VONA -> Selatan /    |
|     (      )       \  (Penalti Rute)            /     |
|      `----'         \                          /      |
|                      \    [x] Titik Longsor   /       |
|         (O) Posisi Anda                      /        |
|              \                              /         |
|               `-- - - - -> [H] TES Pakem (4.8 km)     |
|                                                       |
|  [Layer]  [CCTV/Info]  [Lapor Putus]   [Paket Offline]|
+-------------------------------------------------------+
|          [  >>>  EVAKUASI SEKARANG  <<<  ]            |
|        Arahkan ke Titik Kumpul Aman Terdekat          |
+-------------------------------------------------------+
```

**Elemen Kunci:**
- **Top Status Bar:** Indikator `ONLINE` (hijau) / `OFFLINE (IndexedDB)` (oranye gelap), stempel waktu snapshot MAGMA terakhir, dan tombol akses cepat `[Sim]` untuk Mode Simulator Demo.
- **Kartu Status Lokasi:** Hasil `my-location` (atau polygon lookup lokal saat offline). Memisahkan tegas `KRB` resmi vs catatan `volcano_advisory` (*disclaimer* wajib).
- **CTA Utama:** Tombol besar kontras tinggi `EVAKUASI SEKARANG` di bagian bawah (area jangkauan ibu jari).

---

### Layar 2: Navigasi Evakuasi Aktif & Auto-Rerouting (*Active Guidance*)
Muncul setelah pengguna menekan `EVAKUASI SEKARANG`. Memandu belokan secara ringkas dan menonjolkan banner perubahan rute saat jalur utama terblokir.

```text
+-------------------------------------------------------+
| [<] Kembali       NAVIGASI EVAKUASI      [Suara: ON]  |
+-------------------------------------------------------+
| [!] RUTE DIALIHKAN OTOMATIS (Offline Reroute · 0.2s)  |
| Jalur Jl. Kaliurang KM 14 terpotong longsor/radius.   |
| Dialihkan via Jalur Alternatif Timur -> TES Pakem.    |
+-------------------------------------------------------+
|  [->] BELOK KIRI KE JL. CANGKRINGAN (dalam 250 m)     |
|  Tujuan: TES Lapangan Pakem (Aman · Luar KRB)         |
|  Sisa Jarak: 5.4 km · Estimasi: 11 menit              |
+-------------------------------------------------------+
|                                                       |
|     (Rute Lama X - Merah Putus)                       |
|            \                                          |
|      (Posisi) ====> Rute Aman Baru (Hijau Tebal)      |
|                        `===> [H] TES Pakem           |
|                                                       |
|  [!] Peringatan Abu VONA: Gunakan masker & kacamata   |
+-------------------------------------------------------+
|   [ Ganti TES Lain ]         [ Lapor Jalan Terputus ] |
+-------------------------------------------------------+
```

---

### Layar 3: Manajer Paket Peta Offline (*Offline Region Pack*)
Memungkinkan warga/relawan menyiapkan data lokal wilayahnya saat masih ada Wi-Fi/sinyal.

```text
+-------------------------------------------------------+
| [<] Kembali            PAKET PETA OFFLINE             |
+-------------------------------------------------------+
| Penyimpanan Tersedia: 1.4 GB · Persistent Storage: ON |
| Filter Wilayah: [DI Yogyakarta v] [Kab. Sleman v]     |
+-------------------------------------------------------+
| [v] Kawasan G. Merapi (Sleman - Magelang - Boyolali)  |
|     Status : SIAP OFFLINE (Diunduh: 12 Des 09:40)     |
|     Isi    : Peta Vektor (22 MB) + Graf Jalan (3.4 MB)|
|              + 18 Titik TES + Snapshot MAGMA          |
|     [ Perbarui Snapshot (120 KB) ]      [ Hapus ]     |
+-------------------------------------------------------+
| [ ] Kawasan G. Semeru (Lumajang - Malang)             |
|     Status : Belum Diunduh (Estimasi: 28.5 MB)        |
|     Isi    : Peta Vektor + Graf Jalan + 14 Titik TES  |
|     [ Unduh Paket Offline ]                           |
+-------------------------------------------------------+
| Catatan: Paket ini memampukan peta, pencarian TES,    |
| dan hitung ulang rute saat sinyal seluler mati total. |
+-------------------------------------------------------+
```

---

### Layar 4: Panel Peringatan & Verifikasi Resmi PVMBG (*Hazard & Anti-Hoaks Feed*)
Sumber rujukan satu pintu dari API PVMBG untuk menghentikan kepanikan akibat hoaks di lapangan.

```text
+-------------------------------------------------------+
| [<] Kembali      INFO RESMI PVMBG / MAGMA             |
+-------------------------------------------------------+
| [VONA & VEN]   [Gerakan Tanah]   [CCTV]   [Anti-Hoaks]|
+-------------------------------------------------------+
| (ORANYE) VONA G. Semeru · 2026SMR2280                 |
| 12 Des 2026 · 08:59 WIB · Arah Abu: Selatan (800 m)   |
| "Eruption with volcanic ash cloud moving to south..." |
+-------------------------------------------------------+
| (MERAH) VEN Terkini · G. Semeru (Level III Siaga)     |
| Rekomendasi: Hindari sektor tenggara Besuk Kobokan    |
| sejauh 13-17 km dan radius puncak 5 km.                |
+-------------------------------------------------------+
| [CCTV Terbaru] Stasiun KRA:LV93 · 10:32 UTC           |
| [ Gambar Kamera Pemantauan ]                          |
+-------------------------------------------------------+
| [Laporan Khusus / Klarifikasi Resmi]                  |
| "KONFIRMASI VIDEO HOAKS G. ANAK KRAKATAU..."          |
| No. Surat: 1159.Lap/GL.03/BGL/2026  [Baca Ringkasan]  |
+-------------------------------------------------------+
```

---

### Layar 5: Lapor Jalur Terputus (*Volunteer Field Report*)
Dioptimalkan untuk pengisian cepat 10 detik di lapangan oleh relawan, bekerja penuh walau offline.

```text
+-------------------------------------------------------+
| [<] Batal           LAPOR JALUR TERPUTUS              |
+-------------------------------------------------------+
| Mode: OFFLINE (Akan langsung memblokir rute lokal &   |
|       terkirim otomatis ke posko saat sinyal kembali) |
+-------------------------------------------------------+
| 1. Lokasi Hambatan (Geser Pin di Peta)                |
|    Koordinat: -7.6142, 110.4218 (Jl. Boyong KM 12)    |
+-------------------------------------------------------+
| 2. Jenis Hambatan:                                    |
|    (•) Longsor / Gerakan Tanah   ( ) Banjir Lahar     |
|    ( ) Jembatan Putus            ( ) Abu Tebal/Pohon  |
+-------------------------------------------------------+
| 3. Catatan Singkat (Opsional):                        |
|    [ Tertutup material tanah 20m, tidak bisa dilalui ]|
+-------------------------------------------------------+
| [!] Label: Laporan Relawan (Bukan Zona Resmi PVMBG)   |
| [        BLOKIR JALUR & SIMPAN KE ANTREAN           ] |
+-------------------------------------------------------+
```

---

### Layar 6: Panel Simulator Skenario Bencana (*Demo Juri*)
Panel khusus untuk demonstrasi yang dapat diakses dari tombol `[Sim]` di header.

```text
+-------------------------------------------------------+
| [X] Tutup     MODE SIMULASI BENCANA (UNTUK DEMO)      |
+-------------------------------------------------------+
| [!] SKENARIO SIMULASI AKTIF — BUKAN DATA REAL-TIME    |
| Gunakan untuk menguji respons auto-reroute offline.   |
+-------------------------------------------------------+
| Skenario Cepat (1-Klik):                              |
| [1] Erupsi Naik Level IV (Perluas Radius Kawah 5 km)  |
| [2] VONA RED (Abu Mengarah ke Barat Daya / Rute Anda) |
| [3] Longsor Memutus Jembatan di Jalur Evakuasi Utama  |
+-------------------------------------------------------+
| Simulasi Jaringan: [•] Paksa Mode Offline (Simulasi)  |
| [ Reset ke Data Resmi MAGMA Asli ]                    |
+-------------------------------------------------------+
```

---

## 3. Prinsip Desain Antarmuka Darurat (*Disaster-Resilient UX*)

| Aspek Desain | Aturan Implementasi di SIGAP-Rute |
| :--- | :--- |
| **Kontras Tinggi & Keterbacaan** | Rasio kontras minimal `7:1` (WCAG AAA) pada tombol aksi & instruksi belokan agar tetap terbaca di bawah terik matahari maupun hujan abu. Ukuran font instruksi navigasi minimal `18px–22px` tebal. |
| **Standar Kode Warna Bahaya** | Mengikuti konvensi PVMBG & VONA: **Hijau** (`#16A34A`) = Aman / Normal / TES; **Kuning** (`#CA8A04`) = Waspada; **Oranye** (`#EA580C`) = Siaga / Kerucut Abu `SOFT_PENALTY`; **Merah** (`#DC2626`) = Awas / Radius Eksklusi `HARD_BLOCK`. |
| **Pemisahan Visual Sumber Data** | **Garis Solid Merah** = Zona Resmi PVMBG (VAR/VEN/Gerakan Tanah); **Garis Putus-Putus Ungu/Kuning** = Pemodelan Provisional (`volcano_advisory`); **Ikon Segitiga Kuning Berpinggir Hitam** = Laporan Relawan Lokal (*Belum Terverifikasi PVMBG*). |
| **Interaksi Minimal Saat Panik** | Dari membuka aplikasi hingga rute evakuasi tampil maksimal **1 ketukan tombol** (`EVAKUASI SEKARANG`). Menghindari modal pop-up bertingkat atau formulir login wajib bagi warga. |
| **Panduan Audio Hands-Free** | Memanfaatkan `window.speechSynthesis` berbahasa Indonesia (`id-ID`) untuk membacakan peringatan *reroute* dan belokan terdekat saat pengguna menyetir motor/mobil atau berjalan sambil memakai masker. |
| **Hemat Baterai** | Mendukung tema gelap opsional (*Battery Saver Map Style*), mematikan animasi berat saat baterai `< 20%`, serta mengatur interval GPS adaptif. |
