import {
  type ZoneExitPlan,
} from "../types/models";
import { formatDistance, formatDuration } from "../utils/format";
import { isSpeechSupported } from "../utils/voice";
import { navigationProgress, type NavigationFix } from "../routing/navigationProgress";
import { formatStepInstruction } from "../routing/dijkstraAStar";
import { haversineDistanceM } from "../routing/geometry";
import {
  AshPlumeIcon,
  BackArrowIcon,
  HazardTriangleIcon,
  RouteSafeIcon,
  SpeakerIcon,
  TurnArrowIcon,
  VolunteerBarrierIcon,
} from "./Icons";

export interface ActiveNavigationPanelProps {
  plan: ZoneExitPlan | null;
  isOffline: boolean;
  gpsFix: NavigationFix | null;
  gpsStatus: string | null;
  routingLoading: boolean;
  routingError: string | null;
  destinationSiteName?: string;
  onSearchZoneExit?: () => void;
  voiceEnabled: boolean;
  onToggleVoice: () => void;
  onSpeakInstruction: (text: string) => void;
  onOpenReportFromNav: () => void;
  onEndNavigation: () => void;
  onOpenOfflinePacks: () => void;
  onOpenPosko: () => void;
}

export function ActiveNavigationPanel({
  plan,
  isOffline,
  gpsFix,
  gpsStatus,
  routingLoading,
  routingError,
  destinationSiteName,
  onSearchZoneExit,
  voiceEnabled,
  onToggleVoice,
  onSpeakInstruction,
  onOpenReportFromNav,
  onEndNavigation,
  onOpenOfflinePacks,
  onOpenPosko,
}: ActiveNavigationPanelProps) {
  const speechAvailable = isSpeechSupported();
  const selected = plan?.selected ?? null;
  const primaryStep = selected?.steps[0] ?? null;
  const initialStep =
    selected &&
    selected.steps.length > 2 &&
    selected.steps[1].maneuver !== "arrive"
      ? selected.steps[1]
      : primaryStep;
  const progress = selected && gpsFix
    ? (gpsFix.match?.route === selected ? gpsFix.match.progress : navigationProgress(selected, [gpsFix.lng, gpsFix.lat]))
    : null;
  const offRoute = progress && gpsFix && progress.nearestDistanceM > Math.max(45, gpsFix.accuracy * 1.5);
  const upcomingStep = progress?.step ?? initialStep;
  const approachingExit = upcomingStep?.maneuver === "arrive" && selected && gpsFix
    && (gpsFix.accuracy > 20 || haversineDistanceM(gpsFix.lat, gpsFix.lng, selected.destination.lat, selected.destination.lng) > 20);

  return (
    <section
      aria-label="Panduan Navigasi Evakuasi Aktif"
      className="pointer-events-none absolute inset-0 z-30 flex flex-col items-start gap-2 px-3 pt-[max(0.75rem,env(safe-area-inset-top))] pb-[max(1.75rem,env(safe-area-inset-bottom))]"
    >
      <div className="pointer-events-auto flex shrink-0 gap-2.5">
        <button
          type="button"
          onClick={onEndNavigation}
          autoFocus
          className="inline-flex min-h-[44px] shrink-0 items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)] shadow-sm hover:bg-[var(--bg-elevated)]"
        >
          <BackArrowIcon size={16} />
          Kembali ke Peta
        </button>
        {selected && speechAvailable && (
          <button
            type="button"
            onClick={onToggleVoice}
            aria-label="Panduan suara"
            aria-pressed={voiceEnabled}
            title={voiceEnabled ? "Matikan panduan suara" : "Aktifkan panduan suara"}
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)] shadow-sm hover:bg-[var(--bg-elevated)]"
          >
            <SpeakerIcon muted={!voiceEnabled} size={18} />
          </button>
        )}
      </div>

      <div className="pointer-events-auto w-full max-w-[28rem] max-h-[42dvh] space-y-2 overflow-y-auto overscroll-contain rounded-[6px]">
        {gpsStatus && <p role="status" className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2 text-xs font-semibold">{gpsStatus}</p>}
        {offRoute && <p role="status" className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2 text-xs font-semibold">Posisi Anda berada di luar jalur yang ditampilkan.</p>}
        {selected && upcomingStep && !offRoute && (
          <div aria-live="polite" className="rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--cta-safe)] p-3.5 text-[var(--cta-ink)] shadow-sm">
            <div className="flex items-start gap-3">
              <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-[4px] border-2 border-current/40 bg-black/15">
                <TurnArrowIcon maneuver={upcomingStep.maneuver} size={28} />
              </div>
              <div className="min-w-0 flex-1">
                <p className="text-[11px] font-bold uppercase tracking-wider opacity-90">
                  Instruksi berikutnya{isOffline ? " · Offline" : ""}
                </p>
                <p className="mt-0.5 text-[19px] font-extrabold leading-snug">
                  {approachingExit ? `Lanjut menuju ${selected.destination.name}`
                    : progress ? formatStepInstruction(upcomingStep.maneuver, upcomingStep.roadName)
                      : upcomingStep.instruction}
                </p>
                <p className="mt-1 font-telemetry text-xs font-semibold opacity-95">
                  {upcomingStep.roadName} · {formatDistance(progress?.nextDistanceM ?? upcomingStep.distanceM)}
                </p>
              </div>
            </div>
          </div>
        )}

        {plan?.rerouteReason && (
          <div role="alert" className="hazard-tier-hard rounded-[6px] p-3">
            <div className="flex items-start gap-2">
              <HazardTriangleIcon size={18} className="mt-0.5 shrink-0" />
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center justify-between gap-1">
                  <p className="text-xs font-extrabold uppercase tracking-wide">
                    PENGALIHAN JALUR OTOMATIS
                  </p>
                  <span className="rounded-[4px] border border-current px-1.5 py-0.5 font-telemetry text-[11px] font-bold">
                    {plan.blockedEdgesCount} ruas terblokir
                  </span>
                </div>
                <p className="mt-1 text-xs font-semibold leading-snug">
                  {plan.rerouteReason}
                </p>
              </div>
            </div>
          </div>
        )}

        {selected && (
          <div role="alert" className="hazard-tier-hard rounded-[6px] p-3">
            <div className="flex items-start gap-2">
              <HazardTriangleIcon size={18} className="mt-0.5 shrink-0" />
              <p className="text-xs font-bold leading-snug">
                {destinationSiteName
                  ? "Panduan berakhir di akses jalan terpetakan dekat pos. Ikuti arahan petugas untuk masuk ke pos."
                  : "Rute ini menuju luar zona yang dipetakan. Ikuti arahan petugas dan rambu evakuasi."}
              </p>
            </div>
          </div>
        )}

        {selected?.traversesSoftPenalty && (
          <div role="status" className="hazard-tier-soft rounded-[6px] p-3">
            <div className="flex items-start gap-2">
              <AshPlumeIcon size={18} className="mt-0.5 shrink-0" />
              <div className="text-xs font-bold leading-snug">
                <p>
                  Rute melintasi zona bahaya dengan penalti. Ikuti arahan petugas di lapangan.
                </p>
                {selected.softPenaltyHazardTitles.some((title) => /\bVONA\b/i.test(title)) && (
                  <p>Abu vulkanik VONA: gunakan masker dan pelindung mata.</p>
                )}
                {selected.softPenaltyHazardTitles.length > 0 && (
                  <p className="mt-1 font-medium opacity-90">
                    Zona dilintasi: {selected.softPenaltyHazardTitles.join(", ")}
                  </p>
                )}
              </div>
            </div>
          </div>
        )}

        {(routingLoading || (!plan && !routingError)) && (
          <div role="status" className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 text-xs font-semibold text-[var(--ink-secondary)]">
            {selected ? "Menghitung ulang rute evakuasi…" : "Menyiapkan rute evakuasi…"}
          </div>
        )}

        {routingError && (
          <div role="alert" className="hazard-tier-hard rounded-[6px] p-3 text-xs space-y-2.5">
            <div>
              <p className="font-extrabold">Gagal menghitung jalur evakuasi</p>
              <p className="mt-1 leading-relaxed">{routingError}</p>
            </div>
            <div className="flex flex-wrap gap-2.5 pt-1">
              <button
                type="button"
                onClick={onOpenOfflinePacks}
                className="inline-flex min-h-[44px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)]"
              >
                Buka Paket Offline
              </button>
            </div>
          </div>
        )}

        {plan?.status === "outside_zones" && (
          <p role="status" className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 text-xs font-semibold">
            Posisi terdeteksi di luar zona bahaya yang dipetakan. Tetap ikuti arahan petugas.
          </p>
        )}

        {plan?.status === "no_route" && (
          <div role="alert" className="hazard-tier-hard rounded-[6px] p-4 space-y-3">
            <div className="flex items-start gap-2">
              <HazardTriangleIcon size={20} className="mt-0.5 shrink-0" />
              <div>
                <h3 className="text-sm font-extrabold">
                  {destinationSiteName ? "Rute ke Pos Belum Ditemukan" : "Rute Keluar Zona Belum Ditemukan"}
                </h3>
                <p className="mt-1 text-xs font-medium leading-relaxed">
                  {destinationSiteName
                    ? "Data jalan, zona, dan penutupan yang tersedia belum menghasilkan rute yang dapat ditampilkan ke pos ini."
                    : "Data jalan, zona, dan penutupan yang tersedia belum menghasilkan rute keluar dari titik ini."}{" "}
                  Ikuti rambu evakuasi dan arahan petugas setempat.
                </p>
              </div>
            </div>

          </div>
        )}
        {onSearchZoneExit && (routingError || plan?.status === "no_route") && (
          <button type="button" onClick={onSearchZoneExit}
            className="min-h-[44px] rounded border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-extrabold">
            Cari rute keluar zona
          </button>
        )}
      </div>

      {selected && (
        <details className="pointer-events-auto mt-auto max-h-[36dvh] w-[calc(100%_-_3.25rem)] max-w-[28rem] overflow-y-auto overscroll-contain rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] shadow-md">
          <summary className="sticky top-0 z-10 flex min-h-[64px] cursor-pointer list-none items-center gap-3 bg-[var(--bg-surface)] px-3 py-2 [&::-webkit-details-marker]:hidden">
            <RouteSafeIcon size={20} className="shrink-0 text-[var(--ink-primary)]" />
            <div className="min-w-0 flex-1">
              <p className="text-sm font-extrabold leading-tight [overflow-wrap:anywhere]">{selected.destination.name}</p>
              <p className="mt-1 font-telemetry text-xs font-semibold text-[var(--ink-secondary)]">
                {formatDistance(selected.distanceM)} · {formatDuration(selected.etaSeconds)}
              </p>
            </div>
            <span className="shrink-0 text-xs font-bold underline">Rincian</span>
          </summary>

          <div className="space-y-2.5 border-t border-[var(--border-subtle)] p-2.5">
            <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 space-y-2.5">
              <details className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
                <summary className="min-h-[44px] flex items-center justify-between px-3 py-2 text-xs font-extrabold text-[var(--ink-primary)]">
                  <span>Daftar Belokan Lengkap ({selected.steps.length} langkah)</span>
                  <span className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                    Buka / Tutup
                  </span>
                </summary>
                <ol className="divide-y divide-[var(--border-subtle)] border-t border-[var(--border-subtle)] px-3 py-1">
                  {selected.steps.map((step, index) => (
                    <li
                      key={`${step.roadName}-${index}`}
                      className="flex items-start justify-between gap-2 py-2 text-xs"
                    >
                      <div className="flex items-start gap-2 min-w-0">
                        <TurnArrowIcon
                          maneuver={step.maneuver}
                          size={16}
                          className="mt-0.5 shrink-0 text-[var(--ink-primary)]"
                        />
                        <div className="min-w-0">
                          <p className="font-bold text-[var(--ink-primary)]">
                            {step.instruction}
                          </p>
                          <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                            {formatDistance(step.distanceM)}
                            {step.traversesSoftPenalty ? " · Zona Abu VONA" : ""}
                          </p>
                        </div>
                      </div>
                      {speechAvailable && voiceEnabled && (
                        <button
                          type="button"
                          onClick={() => onSpeakInstruction(step.instruction)}
                          aria-label={`Bacakan instruksi: ${step.instruction}`}
                          className="inline-flex min-h-[44px] min-w-[44px] shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] text-[var(--ink-primary)]"
                        >
                          <SpeakerIcon size={16} />
                        </button>
                      )}
                    </li>
                  ))}
                </ol>
              </details>
            </div>

            <div className="flex flex-wrap gap-2.5 pt-1">
              <button
                type="button"
                onClick={onOpenReportFromNav}
                className="inline-flex min-h-[44px] items-center justify-center gap-2 rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-3.5 text-xs font-extrabold text-[var(--caution)]"
              >
                <VolunteerBarrierIcon size={16} />
                <span>Lapor Jalan Terputus</span>
              </button>
              <button
                type="button"
                onClick={onOpenPosko}
                className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] px-3.5 text-xs font-bold"
              >
                Posko
              </button>
            </div>

            {!speechAvailable && (
              <p className="text-[11px] text-[var(--ink-secondary)]">
                Browser ini tidak mendukung Web Speech Synthesis untuk panduan suara Bahasa Indonesia.
              </p>
            )}
          </div>
        </details>
      )}
    </section>
  );
}
