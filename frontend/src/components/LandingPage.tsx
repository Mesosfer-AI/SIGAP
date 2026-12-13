import type { UseDisasterAlertsResult } from "../hooks/useDisasterAlerts";
import type { UsePwaInstallResult } from "../hooks/usePwaInstall";
import type { MapTheme } from "../map/basemapStyle";
import { VolcanoSelector, type VolcanoSelectorProps } from "./VolcanoSelector";
import { formatBytes } from "../utils/format";
import { DisasterAlertBanner } from "./DisasterAlertBanner";
import { HazardCredit } from "./HazardCredit";
import {
  AshPlumeIcon,
  CheckCircleIcon,
  DownloadPackIcon,
  HazardTriangleIcon,
  InfoFeedIcon,
  LayersIcon,
  RouteSafeIcon,
  ThemeModeIcon,
  VolcanoIcon,
  VolunteerBarrierIcon,
} from "./Icons";

export interface LandingPageProps extends VolcanoSelectorProps {
  gpsStatus?: string | null;
  updatedAt: string | null;
  theme: MapTheme;
  onToggleTheme: () => void;
  isOffline: boolean;
  onEnterApp: (initialScreen?: "situation" | "packs" | "info" | "report") => void;
  pwaInstall: UsePwaInstallResult;
  disasterAlerts: UseDisasterAlertsResult;
  onStartEvacuation: () => void;
}

export function LandingPage({
  gpsStatus,
  updatedAt,
  theme,
  onToggleTheme,
  isOffline,
  onEnterApp,
  pwaInstall,
  disasterAlerts,
  onStartEvacuation,
  ...selectorProps
}: LandingPageProps) {
  const { isInstalled, installing, isIos, installOutcome, promptInstall } = pwaInstall;

  const selectedVolcano = selectorProps.catalog.find((item) => item.code === selectorProps.selectedVolcanoCode);
  const selectedRegion = selectedVolcano ? null : selectorProps.regions.find(
    (region) => region.region_id === selectorProps.selectedRegionId,
  );
  const latitude = selectedVolcano?.latitude ?? selectedRegion?.center_lat;
  const longitude = selectedVolcano?.longitude ?? selectedRegion?.center_lng;

  const showInstallNote = !isInstalled && installOutcome === "manual";

  return (
    <div className="min-h-screen bg-[var(--bg-canvas)] text-[var(--ink-primary)] flex flex-col">
      <header className="sticky top-0 z-20 w-full border-b-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-4 py-3 sm:px-6 lg:px-8">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 sm:gap-4">
          <div className="flex items-center gap-2.5">
            <img src="/icons/sigap-rute.svg" alt="" className="h-9 w-9 shrink-0" />
            <div className="leading-tight">
              <p className="text-sm sm:text-base font-extrabold tracking-tight text-[var(--ink-primary)]">
                SIGAP-Rute
              </p>
              <p className="text-[11px] font-medium text-[var(--ink-secondary)]">
                Navigasi Evakuasi MAGMA PVMBG
              </p>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <span
              role="status"
              aria-live="polite"
              title={isOffline ? "OFFLINE · IndexedDB" : "ONLINE"}
              className={`group inline-flex min-h-[36px] items-center rounded-[4px] border px-2.5 py-1 text-[11px] tracking-wide ${
                isOffline
                  ? "gap-1.5 border-[var(--caution)]/65 bg-[var(--caution-bg)] font-extrabold text-[var(--caution)]"
                  : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] font-bold text-[var(--ink-secondary)]"
              }`}
            >
              <span
                aria-hidden="true"
                className={`h-2.5 w-2.5 shrink-0 rounded-full ${
                  isOffline ? "bg-[var(--caution)]" : "bg-[var(--safe)]"
                }`}
              />
              {isOffline ? (
                <span>OFFLINE · IndexedDB</span>
              ) : (
                <span className="max-w-0 overflow-hidden whitespace-nowrap opacity-0 transition-all duration-150 group-hover:ml-1.5 group-hover:max-w-[64px] group-hover:opacity-100">
                  ONLINE
                </span>
              )}
            </span>

            <button
              type="button"
              onClick={onToggleTheme}
              aria-pressed={theme === "dark"}
              aria-label={
                theme === "dark"
                  ? "Aktifkan tema terang Field Paper"
                  : "Aktifkan tema gelap Ashfall Hemat Baterai"
              }
              title={
                theme === "dark"
                  ? "Tema Terang (Field Paper)"
                  : "Tema Gelap (Ashfall Hemat Baterai)"
              }
              className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-[var(--ink-primary)] transition-colors duration-150"
            >
              <ThemeModeIcon theme={theme} size={18} />
            </button>

            <button
              type="button"
              onClick={() => onEnterApp("situation")}
              className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border border-[var(--cta-primary)] bg-[var(--cta-primary)] px-4 py-2 text-xs sm:text-sm font-extrabold text-[var(--cta-ink)] transition-colors duration-150"
            >
              <RouteSafeIcon size={18} />
              <span>Buka Peta</span>
            </button>
          </div>
        </div>
        <HazardCredit updatedAt={updatedAt} catalog={!!selectedVolcano} />
      </header>

      {!selectedVolcano && disasterAlerts.activeAlert && (
        <DisasterAlertBanner
          alert={disasterAlerts.activeAlert}
          onEvacuate={() => {
            disasterAlerts.dismissAlert();
            onStartEvacuation();
          }}
          onDismiss={disasterAlerts.dismissAlert}
        />
      )}

      <main className="mx-auto w-full max-w-6xl flex-1 px-4 py-8 sm:px-6 sm:py-12 lg:px-8 lg:py-14 space-y-12 lg:space-y-16">
        <section
          aria-labelledby="landing-hero-heading"
          className="grid gap-8 lg:grid-cols-12 lg:gap-12 lg:items-center"
        >
          <div className="space-y-6 lg:col-span-7">
            <div className="inline-flex items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-1.5 text-[11px] font-extrabold tracking-wider text-[var(--ink-primary)]">
              <VolcanoIcon size={16} className="text-[var(--primary)]" />
              <span>SISTEM NAVIGASI EVAKUASI OFFLINE-FIRST · PVMBG</span>
            </div>

            <div className="space-y-4">
              <h1
                id="landing-hero-heading"
                className="text-2xl sm:text-4xl font-extrabold tracking-tight leading-tight text-[var(--ink-primary)]"
              >
                Rute Evakuasi Gunung Api
              </h1>
              <p className="max-w-xl text-sm sm:text-base leading-relaxed text-[var(--ink-secondary)]">
                Izinkan GPS untuk memeriksa lokasi Anda. Jika Anda berada di dalam zona yang dipetakan,
                SIGAP-Rute otomatis mencari jalan keluar. Anda juga bisa memilih titik di peta.
              </p>
              {gpsStatus && <p role="status" className="text-sm font-semibold">{gpsStatus}</p>}
            </div>

            <div className="flex flex-col sm:flex-row items-stretch sm:items-center gap-3.5 pt-2">
              <button
                id="pwa-install-btn"
                type="button"
                disabled={isInstalled || installing}
                onClick={() => {
                  void promptInstall();
                }}
                className={`inline-flex min-h-[56px] sm:min-w-[216px] items-center justify-center gap-2.5 rounded-[4px] border-2 px-5 py-3 text-sm sm:text-base font-extrabold transition-colors duration-150 ${
                  isInstalled
                    ? "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
                    : "border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)] disabled:opacity-65"
                }`}
              >
                <DownloadPackIcon size={20} />
                <span>
                  {isInstalled
                    ? "Aplikasi Terpasang (PWA)"
                    : installing
                      ? "Menyiapkan Instalasi..."
                      : "Pasang Aplikasi (PWA)"}
                </span>
              </button>

              <button
                type="button"
                onClick={() => onEnterApp("situation")}
                className="inline-flex min-h-[56px] sm:min-w-[216px] items-center justify-center gap-2.5 rounded-[4px] border-2 border-[var(--cta-primary)] bg-[var(--cta-primary)] px-6 py-3 text-sm sm:text-base font-extrabold text-[var(--cta-ink)] transition-colors duration-150"
              >
                <RouteSafeIcon size={20} />
                <span>Buka Peta Evakuasi</span>
              </button>
            </div>

            {showInstallNote && (
              <p
                role="status"
                aria-live="polite"
                className="rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 py-2.5 text-xs text-[var(--ink-secondary)]"
              >
                {isIos
                  ? "iOS Safari: ketuk ikon Bagikan lalu pilih Tambah ke Layar Utama untuk memasang aplikasi."
                  : "Instalasi PWA otomatis memerlukan HTTPS atau localhost dengan Service Worker aktif."}
              </p>
            )}
          </div>

          <aside
            aria-label="Ringkasan kawasan dan telemetri"
            className="lg:col-span-5 rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-5 sm:p-6 space-y-4"
          >
            <div className="flex items-center justify-between gap-3 border-b border-[var(--border-subtle)] pb-3.5">
              <div className="space-y-0.5">
                <p className="text-[11px] font-extrabold uppercase tracking-wider text-[var(--ink-secondary)]">
                  Cakupan Peta Evakuasi
                </p>
                <h2 className="text-base font-extrabold text-[var(--ink-primary)]">
                  Pilih Gunung Api
                </h2>
              </div>
              <span
                aria-hidden="true"
                className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--safe)]"
              >
                <VolcanoIcon size={18} />
              </span>
            </div>

            <VolcanoSelector {...selectorProps} />

            <div className="grid grid-cols-2 gap-3">
              <div className="flex min-h-[88px] flex-col justify-between gap-1 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3.5">
                <p className="text-[11px] font-bold text-[var(--ink-secondary)]">
                  Tujuan Rute
                </p>
                <p className="font-telemetry text-base font-extrabold leading-snug text-[var(--ink-primary)]">
                  Titik keluar zona
                </p>
                <p className="text-[11px] text-[var(--ink-secondary)]">Berdasarkan peta dan graf jalan</p>
              </div>

              <div className="flex min-h-[88px] flex-col justify-between gap-1 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3.5">
                <p className="text-[11px] font-bold text-[var(--ink-secondary)]">
                  Komputasi Rute Lokal
                </p>
                <p className="font-telemetry text-base font-extrabold leading-snug text-[var(--ink-primary)]">
                  Di perangkat
                </p>
                <p className="text-[11px] text-[var(--ink-secondary)]">Pencarian rute Dijkstra</p>
              </div>

              <div className="flex min-h-[88px] flex-col justify-between gap-1 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3.5">
                <p className="text-[11px] font-bold text-[var(--ink-secondary)]">
                  Penyimpanan Offline
                </p>
                <p className="font-telemetry text-base font-extrabold leading-snug text-[var(--ink-primary)]">
                  {selectedRegion ? "IndexedDB" : "Perlu internet"}
                </p>
                <p className="text-[11px] text-[var(--ink-secondary)]">
                  {selectedRegion && selectedRegion.pmtiles_bytes > 0 && selectedRegion.graph_bytes > 0
                    ? formatBytes(selectedRegion.pmtiles_bytes + selectedRegion.graph_bytes)
                    : selectedRegion ? "PMTiles + Graf Jalan" : "Pencarian rute online"}
                </p>
              </div>

              <div className="flex min-h-[88px] flex-col justify-between gap-1 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3.5">
                <p className="text-[11px] font-bold text-[var(--ink-secondary)]">
                  Koordinat Pusat
                </p>
                <p className="font-telemetry text-sm font-extrabold leading-snug text-[var(--ink-primary)]">
                  {latitude != null && longitude != null
                    ? `${latitude.toFixed(3)}, ${longitude.toFixed(3)}`
                    : "Belum tersedia"}
                </p>
                <p className="text-[11px] text-[var(--ink-secondary)]">
                  {selectedRegion ? `Versi ${selectedRegion.version}` : selectedVolcano?.name}
                </p>
              </div>
            </div>

            <button
              type="button"
              onClick={() => onEnterApp("packs")}
              className="flex min-h-[44px] w-full items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 py-2.5 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
            >
              Kelola Paket Peta
            </button>
          </aside>
        </section>

        <section aria-labelledby="hazard-grammar-heading" className="space-y-5">
          <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[var(--border-subtle)] pb-3">
            <div className="space-y-1.5">
              <h2
                id="hazard-grammar-heading"
                className="text-lg sm:text-xl font-extrabold tracking-tight text-[var(--ink-primary)]"
              >
                Tata Bahasa Bahaya 3-Tingkat (MAGMA PVMBG)
              </h2>
              <p className="text-xs sm:text-sm text-[var(--ink-secondary)]">
                Setiap zona bahaya dikodekan lewat ketebalan dan pola garis tepi agar terbaca jelas di bawah terik matahari maupun gelap malam.
              </p>
            </div>
          </div>

          <div className="grid gap-4 sm:gap-5 md:grid-cols-3">
            <article className="hazard-tier-hard rounded-[6px] p-5 space-y-3">
              <div className="flex items-center justify-between gap-2">
                <span className="font-telemetry text-[11px] font-extrabold uppercase tracking-wider">
                  TIER 1 · HARD_BLOCK
                </span>
                <HazardTriangleIcon size={20} />
              </div>
              <h3 className="text-sm sm:text-base font-extrabold">
                KRB III / Aliran Lahar / Longsor
              </h3>
              <p className="text-xs sm:text-sm leading-relaxed text-[var(--ink-primary)]">
                Garis solid 3px merah tua. Ditutup total bagi algoritma rute kecuali Mode 3 Evakuasi Darurat Keluar Bahaya diaktifkan.
              </p>
            </article>

            <article className="hazard-tier-soft rounded-[6px] p-5 space-y-3">
              <div className="flex items-center justify-between gap-2">
                <span className="font-telemetry text-[11px] font-extrabold uppercase tracking-wider">
                  TIER 2 · SOFT_PENALTY
                </span>
                <AshPlumeIcon size={20} />
              </div>
              <h3 className="text-sm sm:text-base font-extrabold">
                Abu Vulkanik VONA (Penalti 5x)
              </h3>
              <p className="text-xs sm:text-sm leading-relaxed text-[var(--ink-primary)]">
                Garis putus-putus 2px oker. Tetap dapat dilalui dengan penalti bobot 5x dan peringatan wajib masker serta jarak pandang rendah.
              </p>
            </article>

            <article className="hazard-tier-info rounded-[6px] p-5 space-y-3">
              <div className="flex items-center justify-between gap-2">
                <span className="font-telemetry text-[11px] font-extrabold uppercase tracking-wider">
                  TIER 3 · INFO_ONLY
                </span>
                <InfoFeedIcon size={20} />
              </div>
              <h3 className="text-sm sm:text-base font-extrabold">
                Pemodelan Sementara CF-04
              </h3>
              <p className="text-xs sm:text-sm leading-relaxed text-[var(--ink-secondary)]">
                Garis titik-titik 1.5px netral. Informasi prakiraan sementara non-resmi untuk kewaspadaan dini; tidak pernah memblokir rute.
              </p>
            </article>
          </div>
        </section>

        <section aria-labelledby="capabilities-heading" className="space-y-5">
          <div className="border-b border-[var(--border-subtle)] pb-3">
            <h2
              id="capabilities-heading"
              className="text-lg sm:text-xl font-extrabold tracking-tight text-[var(--ink-primary)]"
            >
              Kemampuan Operasional Lapangan
            </h2>
          </div>

          <div className="grid gap-4 sm:gap-5 sm:grid-cols-2 lg:grid-cols-4">
            <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-5 space-y-2.5">
              <div className="flex items-center gap-2.5 text-[var(--ink-primary)]">
                <LayersIcon size={18} />
                <h3 className="text-sm font-extrabold">Paket Peta Offline (PMTiles + OSM)</h3>
              </div>
              <p className="text-xs leading-relaxed text-[var(--ink-secondary)]">
                Unduh peta vektor dan graf jalan ke IndexedDB sekali saja untuk navigasi penuh dalam mode pesawat.
              </p>
            </article>

            <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-5 space-y-2.5">
              <div className="flex items-center gap-2.5 text-[var(--ink-primary)]">
                <RouteSafeIcon size={18} />
                <h3 className="text-sm font-extrabold">Rute Keluar Zona</h3>
              </div>
              <p className="text-xs leading-relaxed text-[var(--ink-secondary)]">
                Memilih titik keluar yang terjangkau lewat graf jalan, dengan panduan suara berbahasa Indonesia.
              </p>
            </article>

            <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-5 space-y-2.5">
              <div className="flex items-center gap-2.5 text-[var(--ink-primary)]">
                <VolunteerBarrierIcon size={18} />
                <h3 className="text-sm font-extrabold">Laporan Relawan &amp; Outbox</h3>
              </div>
              <p className="text-xs leading-relaxed text-[var(--ink-secondary)]">
                Catat jalan putus, jembatan rusak, atau aliran lahar saat offline; antrean outbox tersinkron otomatis saat koneksi pulih.
              </p>
            </article>

            <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-5 space-y-2.5">
              <div className="flex items-center gap-2.5 text-[var(--ink-primary)]">
                <CheckCircleIcon size={18} />
                <h3 className="text-sm font-extrabold">Verifikasi Posko LAN/QR</h3>
              </div>
              <p className="text-xs leading-relaxed text-[var(--ink-secondary)]">
                Terima paket pembaruan tervalidasi dari Posko BPBD melalui jaringan lokal atau pemindaian QR tanpa internet publik.
              </p>
            </article>
          </div>
        </section>
      </main>

      <footer className="border-t-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-4 py-6 sm:px-6 lg:px-8">
        <div className="mx-auto flex max-w-6xl flex-col sm:flex-row items-start sm:items-center justify-between gap-5">
          <div className="space-y-1.5">
            <p className="text-xs font-extrabold text-[var(--ink-primary)]">
              SIGAP-Rute · Instrumen Navigasi Evakuasi Vulkanik Offline-First
            </p>
            <p className="text-[11px] text-[var(--ink-secondary)]">
              Menggunakan data MAGMA Indonesia (PVMBG) dan graf jalan OpenStreetMap. Ikuti arahan petugas saat evakuasi.
            </p>
          </div>

          <nav aria-label="Aksi cepat aplikasi" className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              onClick={() => onEnterApp("situation")}
              className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 py-2 text-xs font-extrabold text-[var(--ink-primary)]"
            >
              Buka Peta
            </button>
            <button
              type="button"
              onClick={() => onEnterApp("info")}
              className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 py-2 text-xs font-extrabold text-[var(--ink-primary)]"
            >
              Info Resmi PVMBG
            </button>
          </nav>
        </div>
      </footer>
    </div>
  );
}
