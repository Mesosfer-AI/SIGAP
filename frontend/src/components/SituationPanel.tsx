import type { ReactNode } from "react";
import type { OfflinePackStatus } from "../db/database";
import {
  type LocationCheckResponse,
  type RegionDefinition,
  type UnifiedHazardSnapshot,
} from "../types/models";
import { formatCoords, formatTimestampId } from "../utils/format";
import {
  CheckCircleIcon,
  GpsTargetIcon,
  HazardTriangleIcon,
  RouteSafeIcon,
  VolcanoIcon,
} from "./Icons";

export interface SituationPanelProps {
  region: RegionDefinition;
  snapshot: UnifiedHazardSnapshot | null;
  snapshotLoading: boolean;
  snapshotError: string | null;
  activeHazardCount: number;
  packStatus: OfflinePackStatus | null;
  graphReady: boolean;
  graphLoading: boolean;
  userLocation: { lat: number; lng: number; label: string } | null;
  locationCheck: LocationCheckResponse | null;
  locationLoading: boolean;
  locationError: string | null;
  gpsError: string | null;
  gpsSearching: boolean;
  approximateGpsLabel?: string;
  evacuationBlockedReason: string | null;
  evacuationSites?: ReactNode;
  manualLocationPicking: boolean;
  manualLocationPin: { lat: number; lng: number } | null;
  manualLocationError?: string | null;
  suggestedRegionName?: string;
  isOffline: boolean;
  onStartEvacuation: () => void;
  onUseGps: () => void;
  onSelectSuggestedRegion?: () => void;
  onBeginManualLocation: () => void;
  onConfirmManualLocation: () => void;
  onCancelManualLocation: () => void;
  onRecheckLocation: () => void;
  onOpenOfflinePacks: () => void;
  onRetrySnapshot: () => void;
}

export function SituationPanel({
  region,
  snapshot,
  snapshotLoading,
  snapshotError,
  activeHazardCount,
  packStatus,
  graphReady,
  graphLoading,
  userLocation,
  locationCheck,
  locationLoading,
  locationError,
  gpsError,
  gpsSearching,
  approximateGpsLabel,
  evacuationBlockedReason,
  evacuationSites,
  manualLocationPicking,
  manualLocationPin,
  manualLocationError,
  suggestedRegionName,
  isOffline,
  onStartEvacuation,
  onUseGps,
  onSelectSuggestedRegion,
  onBeginManualLocation,
  onConfirmManualLocation,
  onCancelManualLocation,
  onRecheckLocation,
  onOpenOfflinePacks,
  onRetrySnapshot,
}: SituationPanelProps) {
  const volcano = snapshot?.volcano_summary ?? null;
  const isCriticalVolcano = (volcano?.status_level ?? 0) >= 3 || volcano?.vona_color === "RED";

  return (
    <section aria-label="Peta Situasi dan Pemeriksaan Lokasi" className="space-y-4 p-4">
      <div className="rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-4">
        <div className="flex items-start justify-between gap-2.5">
          <div className="flex items-center gap-2.5 min-w-0">
            <span
              aria-hidden="true"
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)]"
            >
              <VolcanoIcon size={16} className="text-[var(--danger)]" />
            </span>
            <div className="min-w-0">
              <h2 className="text-sm font-extrabold text-[var(--ink-primary)] truncate">
                {volcano ? `G. ${volcano.name.replace(/^G\.\s*/i, "")}` : region.name}
              </h2>
              <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                Update: {formatTimestampId(snapshot?.generated_at)}
              </p>
            </div>
          </div>

          {packStatus?.installed ? (
            <button
              type="button"
              onClick={onOpenOfflinePacks}
              className="inline-flex min-h-[44px] shrink-0 items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-safe)] px-3 py-1.5 text-[11px] font-extrabold text-[var(--cta-ink)]"
            >
              <CheckCircleIcon size={13} />
              <span>{!packStatus.hasRegionRoadGraph
                ? "Unduh Ulang Paket"
                : packStatus.pack?.official_krb_zones ? "SIAP OFFLINE" : "PETA OFFLINE"}</span>
            </button>
          ) : (
            <button
              type="button"
              onClick={onOpenOfflinePacks}
              className="inline-flex min-h-[44px] shrink-0 items-center rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-caution)] px-3 py-1.5 text-[11px] font-extrabold text-[var(--cta-ink)]"
            >
              Belum Unduh Paket
            </button>
          )}
        </div>

        {snapshotLoading && !snapshot && (
          <p className="mt-3 rounded-[4px] bg-[var(--bg-elevated)] p-2.5 text-xs text-[var(--ink-secondary)]">
            Memuat snapshot bahaya resmi MAGMA PVMBG...
          </p>
        )}

        {snapshotError && !snapshot && (
          <div
            role="alert"
            className="mt-3 rounded-[4px] border border-[var(--danger)]/45 border-l-4 border-l-[var(--danger)] bg-[var(--danger-bg)] p-3 text-xs"
          >
            <p className="font-extrabold text-[var(--danger)]">
              Snapshot bahaya belum tersedia.
            </p>
            <p className="mt-1 text-[var(--ink-primary)]">{snapshotError}</p>
            <button
              type="button"
              onClick={onRetrySnapshot}
              className="mt-3 inline-flex min-h-[40px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 font-bold text-[var(--ink-primary)]"
            >
              Coba Muat Ulang
            </button>
          </div>
        )}

        {volcano && (
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <span
              className={`rounded-[4px] border-2 border-[var(--border-strong)] px-2.5 py-1 text-xs font-extrabold ${
                isCriticalVolcano
                  ? "bg-[var(--cta-danger)] text-[var(--cta-ink)]"
                  : "bg-[var(--cta-caution)] text-[var(--cta-ink)]"
              }`}
            >
              {volcano.status_label}
            </span>
            {volcano.vona_color && (
              <span className="rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-caution)] px-2.5 py-1 font-telemetry text-xs font-extrabold text-[var(--cta-ink)]">
                VONA {volcano.vona_color}
              </span>
            )}
            <span className="rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 py-1 font-telemetry text-xs font-bold text-[var(--ink-primary)]">
              {activeHazardCount} zona aktif
            </span>
          </div>
        )}
      </div>

      <button
        type="button"
        onClick={onStartEvacuation}
        disabled={graphLoading || Boolean(evacuationBlockedReason)}
        aria-describedby={evacuationBlockedReason ? "evacuation-blocked-reason" : undefined}
        className="flex min-h-[56px] w-full items-center justify-center gap-2.5 rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--cta-primary)] px-4 py-3 text-base font-extrabold tracking-wide text-[var(--cta-ink)] shadow-[0_2px_0_var(--border-strong)] transition-opacity hover:opacity-95 disabled:opacity-60"
      >
        <RouteSafeIcon size={22} />
        <span>
          {graphLoading
            ? "MEMUAT GRAF JALAN..."
            : graphReady
              ? "CARI RUTE KELUAR ZONA"
              : "MUAT GRAF DAN CARI RUTE"}
        </span>
      </button>

      {evacuationBlockedReason && (
        <div className="rounded-[6px] border border-[var(--caution)] bg-[var(--caution-bg)] p-3 text-xs text-[var(--caution)]">
          <p id="evacuation-blocked-reason" role="status" className="font-bold">
            {evacuationBlockedReason}
          </p>
          {suggestedRegionName && onSelectSuggestedRegion && (
            <button
              type="button"
              onClick={onSelectSuggestedRegion}
              className="mt-2 inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--caution)] bg-[var(--bg-surface)] px-3.5 font-bold text-[var(--caution)]"
            >
              Pindah ke {suggestedRegionName}
            </button>
          )}
        </div>
      )}

      {evacuationSites}

      {!graphReady && !graphLoading && isOffline && (
        <div className="rounded-[6px] border border-[var(--caution)] bg-[var(--caution-bg)] p-3 text-xs text-[var(--caution)]">
          <p className="font-bold">Graf jalan wilayah ini belum tersimpan di perangkat.</p>
          <button
            type="button"
            onClick={onOpenOfflinePacks}
            className="mt-3 inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--caution)] bg-[var(--bg-surface)] px-3.5 font-bold text-[var(--caution)]"
          >
            Buka Paket Offline
          </button>
        </div>
      )}

      <div className="rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3.5">
        <div className="flex items-start justify-between gap-2">
          <div>
            <h2 className="text-sm font-extrabold text-[var(--ink-primary)]">
              Status Keamanan Lokasi Anda
            </h2>
            <p role="status" className="mt-0.5 text-xs text-[var(--ink-secondary)]">
              {gpsSearching ? "Mencari lokasi…" : userLocation ? (
                <>
                  {userLocation.label} ·{" "}
                  <span className="font-telemetry">
                    {formatCoords(userLocation.lat, userLocation.lng)}
                  </span>
                </>
              ) : "Lokasi belum ditentukan."}
            </p>
            {approximateGpsLabel && (
              <p className="mt-1 text-xs text-[var(--ink-secondary)]">
                {approximateGpsLabel}. Rute memerlukan lokasi yang lebih akurat.
              </p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap gap-2.5 pt-1">
          <button
            type="button"
            onClick={onUseGps}
            className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)] disabled:opacity-60"
          >
            <GpsTargetIcon size={15} />
            <span>{gpsSearching ? "Ulangi Pencarian GPS" : "Gunakan GPS"}</span>
          </button>
          {!manualLocationPicking && (
            <button
              type="button"
              onClick={onBeginManualLocation}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-bold text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)]"
            >
              Pilih Titik di Peta
            </button>
          )}
          {userLocation && (
            <button
              type="button"
              onClick={onRecheckLocation}
              disabled={locationLoading}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-bold text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)] disabled:opacity-60"
            >
              {locationLoading ? "Memeriksa..." : "Cek Ulang Lokasi"}
            </button>
          )}
        </div>

        {gpsError && (
          <p role="alert" className="rounded-[4px] bg-[var(--caution-bg)] px-2.5 py-1.5 text-xs font-semibold text-[var(--caution)]">
            {gpsError}
          </p>
        )}

        {manualLocationPicking && (
          <div className="space-y-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3 text-xs">
            <p role="status" className="text-[var(--ink-primary)]">
              {manualLocationPin ? (
                <>Titik dipilih · <span className="font-telemetry">{formatCoords(manualLocationPin.lat, manualLocationPin.lng)}</span></>
              ) : "Ketuk posisi Anda di peta untuk memilih titik."}
            </p>
            {manualLocationError && (
              <p role="alert" className="font-bold text-[var(--danger)]">{manualLocationError}</p>
            )}
            <div className="flex flex-wrap gap-2">
              <button
                type="button"
                onClick={onConfirmManualLocation}
                disabled={!manualLocationPin || Boolean(manualLocationError)}
                className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--ink-primary)] px-3.5 font-bold text-[var(--bg-surface)] disabled:opacity-60"
              >
                Konfirmasi Titik
              </button>
              <button
                type="button"
                onClick={onCancelManualLocation}
                className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 font-bold text-[var(--ink-primary)]"
              >
                Batal
              </button>
            </div>
          </div>
        )}

        {userLocation && locationLoading && (
          <div className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3 text-xs text-[var(--ink-secondary)]">
            Memeriksa posisi terhadap poligon KRB resmi PVMBG dan gerakan tanah...
          </div>
        )}

        {userLocation && !locationLoading && locationError && (
          <div
            role="alert"
            className="rounded-[4px] border border-[var(--danger)] bg-[var(--danger-bg)] p-3 text-xs text-[var(--danger)]"
          >
            <p className="font-bold">Gagal memeriksa keamanan lokasi</p>
            <p className="mt-0.5">{locationError}</p>
          </div>
        )}

        {userLocation && !locationLoading && !locationError && !locationCheck && (
          <div className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3 text-xs text-[var(--ink-secondary)]">
            Belum ada hasil pemeriksaan lokasi. Tekan Cek Ulang Lokasi untuk memeriksa zona bahaya.
          </div>
        )}

        {userLocation && !locationLoading && !locationError && locationCheck && (
          <div className="space-y-3">
            <div className="rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
                  Zona Resmi PVMBG
                </h3>
                {locationCheck.offline_fallback && (
                  <span className="rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-1.5 py-0.5 text-[10px] font-bold text-[var(--caution)]">
                    Evaluasi Poligon Snapshot Lokal (Offline)
                  </span>
                )}
              </div>

              <dl className="mt-2.5 grid grid-cols-1 gap-2 text-xs">
                <div className="flex items-baseline justify-between gap-2">
                  <dt className="text-[var(--ink-secondary)]">Status KRB Gunung Api</dt>
                  <dd
                    className={`font-bold text-right ${
                      locationCheck.official_krb
                        ? "text-[var(--danger)]"
                        : locationCheck.offline_fallback
                          ? "text-[var(--ink-secondary)]"
                          : "text-[var(--safe)]"
                    }`}
                  >
                    {locationCheck.official_krb
                      ? locationCheck.official_krb.remark ||
                        locationCheck.official_krb.namobj ||
                        `KRB Indeks ${locationCheck.official_krb.indga ?? "-"}`
                      : locationCheck.offline_fallback
                        ? locationCheck.offline_has_official_krb
                          ? "Di luar zonasi KRB tersimpan"
                          : "Data KRB resmi belum tersimpan"
                        : "Di Luar KRB Resmi"}
                  </dd>
                </div>

                <div className="flex items-baseline justify-between gap-2">
                  <dt className="text-[var(--ink-secondary)]">Kerentanan Gerakan Tanah</dt>
                  <dd className="font-bold text-right text-[var(--ink-primary)]">
                    {locationCheck.ground_movement?.unsur ||
                      locationCheck.ground_movement?.zona ||
                      "Tidak Terdeteksi Zona Aktif"}
                  </dd>
                </div>

                <div className="flex items-baseline justify-between gap-2">
                  <dt className="text-[var(--ink-secondary)]">Wilayah Administratif</dt>
                  <dd className="font-semibold text-right text-[var(--ink-primary)]">
                    {locationCheck.kab_kota || locationCheck.provinsi
                      ? [locationCheck.kab_kota, locationCheck.provinsi]
                          .filter(Boolean)
                          .join(", ")
                      : locationCheck.offline_fallback
                        ? "Evaluasi Poligon Snapshot Lokal (Offline)"
                        : "Tidak tersedia"}
                  </dd>
                </div>

              </dl>
            </div>

            {locationCheck.provisional_advisory && (
              <div className="hazard-tier-info rounded-[4px] p-3 text-xs">
                <div className="flex items-center gap-1.5 font-extrabold text-[var(--ink-primary)]">
                  <HazardTriangleIcon size={15} className="shrink-0 text-[var(--caution)]" />
                  <h3>Pemodelan Provisional (volcano_advisory)</h3>
                </div>
                <p className="mt-1 font-semibold text-[var(--ink-primary)]">
                  {locationCheck.provisional_advisory.remark}
                </p>
                <p className="mt-1.5 rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-2 py-1 text-[11px] font-extrabold text-[var(--caution)]">
                  Informasi pemodelan provisional (indga: 0) - BUKAN tingkat KRB resmi PVMBG
                </p>
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
