import {
  PILOT_PRESET_LOCATIONS,
  type CandidateShelterRoute,
  type EvacuationPlanResponse,
  type PilotPresetLocation,
} from "../types/models";
import { formatDistance, formatDuration } from "../utils/format";
import { isSpeechSupported } from "../utils/voice";
import {
  AshPlumeIcon,
  HazardTriangleIcon,
  ShelterIcon,
  SpeakerIcon,
  TurnArrowIcon,
  VolunteerBarrierIcon,
} from "./Icons";

export interface ActiveNavigationPanelProps {
  plan: EvacuationPlanResponse | null;
  routingLoading: boolean;
  routingError: string | null;
  voiceEnabled: boolean;
  activeSimulationCount: number;
  selectedTargetShelterId: string | null;
  onToggleVoice: () => void;
  onSpeakInstruction: (text: string) => void;
  onSelectAlternativeShelter: (shelterId: string) => void;
  onOpenReportFromNav: () => void;
  onEndNavigation: () => void;
  onOpenOfflinePacks: () => void;
  onSelectPreset: (preset: PilotPresetLocation) => void;
  onResetSimulations: () => void;
}

export function ActiveNavigationPanel({
  plan,
  routingLoading,
  routingError,
  voiceEnabled,
  activeSimulationCount,
  selectedTargetShelterId,
  onToggleVoice,
  onSpeakInstruction,
  onSelectAlternativeShelter,
  onOpenReportFromNav,
  onEndNavigation,
  onOpenOfflinePacks,
  onSelectPreset,
  onResetSimulations,
}: ActiveNavigationPanelProps) {
  const speechAvailable = isSpeechSupported();
  const selected: CandidateShelterRoute | null = plan?.selected ?? null;
  const primaryStep = selected?.steps[0] ?? null;
  const upcomingStep =
    selected &&
    selected.steps.length > 2 &&
    selected.steps[1].maneuver !== "arrive"
      ? selected.steps[1]
      : primaryStep;

  return (
    <section aria-label="Panduan Navigasi Evakuasi Aktif" className="space-y-3 p-3">
      <div className="flex items-center justify-between gap-2">
        <div>
          <h2 className="text-sm font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
            Navigasi Evakuasi Aktif
          </h2>
          {plan && (
            <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
              {plan.mode === "escape_from_hazard"
                ? "Mode Keluar Zona Bahaya"
                : plan.mode === "single_target_astar"
                  ? "A* Target TES Terpilih"
                  : "Dijkstra Multi-TES"}{" "}
              · {plan.computeTimeMs.toFixed(1)} ms · {plan.blockedEdgesCount} ruas terblokir
            </p>
          )}
        </div>

        <button
          type="button"
          onClick={onEndNavigation}
          className="inline-flex min-h-[44px] shrink-0 items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
        >
          Akhiri Navigasi
        </button>
      </div>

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
                  Offline Reroute · {Math.max(1, Math.round(plan.computeTimeMs))} ms
                </span>
              </div>
              <p className="mt-1 text-xs font-semibold leading-snug">
                {plan.rerouteReason}
              </p>
            </div>
          </div>
        </div>
      )}

      {plan?.escapedFromHazard && (
        <div role="alert" className="hazard-tier-hard rounded-[6px] p-3">
          <div className="flex items-start gap-2">
            <HazardTriangleIcon size={18} className="mt-0.5 shrink-0" />
            <p className="text-xs font-bold leading-snug">
              Posisi Anda berada di dalam zona bahaya aktif: mengikuti jalur keluar tercepat menuju area aman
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

      {routingLoading && (
        <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 text-xs font-semibold text-[var(--ink-secondary)]">
          Menghitung ulang rute evakuasi aman secara lokal di perangkat...
        </div>
      )}

      {routingError && (
        <div role="alert" className="hazard-tier-hard rounded-[6px] p-3 text-xs space-y-2.5">
          <div>
            <p className="font-extrabold">Gagal menghitung jalur evakuasi</p>
            <p className="mt-1 leading-relaxed">{routingError}</p>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={onOpenOfflinePacks}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--ink-primary)]"
            >
              Buka Paket Offline
            </button>
            <button
              type="button"
              onClick={onEndNavigation}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3 text-xs font-bold text-[var(--ink-primary)]"
            >
              Kembali ke Peta
            </button>
          </div>
        </div>
      )}

      {!routingLoading && !routingError && !selected && (
        <div role="alert" className="hazard-tier-hard rounded-[6px] p-4 space-y-3">
          <div className="flex items-start gap-2">
            <HazardTriangleIcon size={20} className="mt-0.5 shrink-0" />
            <div>
              <h3 className="text-sm font-extrabold">
                Tidak Ada Jalur Aman ke TES dari Posisi Ini
              </h3>
              <p className="mt-1 text-xs font-medium leading-relaxed">
                Seluruh ruas keluar menuju Titik Evakuasi Sementara (TES) terhalang zona
                HARD_BLOCK atau hambatan jalan aktif. Segera cari lokasi aman terdekat atau
                hubungi petugas BPBD/Basarnas setempat.
              </p>
            </div>
          </div>

          <div className="flex flex-wrap gap-2">
            {PILOT_PRESET_LOCATIONS.map((preset) => (
              <button
                key={preset.id}
                type="button"
                onClick={() => onSelectPreset(preset)}
                className="min-h-[44px] rounded-[4px] border border-current bg-[var(--bg-surface)] px-3 text-xs font-bold text-[var(--ink-primary)]"
              >
                Ubah ke {preset.label}
              </button>
            ))}
            {activeSimulationCount > 0 && (
              <button
                type="button"
                onClick={onResetSimulations}
                className="min-h-[44px] rounded-[4px] border border-current bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--danger)]"
              >
                Reset Simulasi
              </button>
            )}
            <button
              type="button"
              onClick={onEndNavigation}
              className="min-h-[44px] rounded-[4px] border border-current bg-[var(--bg-surface)] px-3 text-xs font-bold text-[var(--ink-primary)]"
            >
              Kembali ke Peta
            </button>
          </div>
        </div>
      )}

      {selected && upcomingStep && (
        <>
          <div className="rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--safe)] p-3.5 text-[var(--ink-inverse)] shadow-sm">
            <div className="flex items-start gap-3">
              <div className="flex h-12 w-12 shrink-0 items-center justify-center rounded-[4px] border-2 border-current/40 bg-black/15">
                <TurnArrowIcon maneuver={upcomingStep.maneuver} size={28} />
              </div>
              <div className="min-w-0 flex-1">
                <p className="text-[11px] font-bold uppercase tracking-wider opacity-90">
                  Instruksi Berikutnya
                </p>
                <p className="mt-0.5 text-[19px] font-extrabold leading-snug">
                  {upcomingStep.instruction}
                </p>
                <p className="mt-1 font-telemetry text-xs font-semibold opacity-95">
                  {upcomingStep.roadName} · {formatDistance(upcomingStep.distanceM)}
                </p>
              </div>
            </div>
          </div>

          <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 space-y-2.5">
            <div className="flex items-start justify-between gap-2">
              <div className="flex items-start gap-2 min-w-0">
                <ShelterIcon size={18} className="mt-0.5 shrink-0 text-[var(--safe)]" />
                <div className="min-w-0">
                  <p className="text-[11px] font-bold uppercase tracking-wide text-[var(--ink-secondary)]">
                    Tujuan TES Aman Tervalidasi
                  </p>
                  <h3 className="text-sm font-extrabold text-[var(--ink-primary)]">
                    {selected.shelter.name}
                  </h3>
                  <p className="text-xs text-[var(--ink-secondary)]">
                    Kapasitas{" "}
                    <span className="font-telemetry font-bold">
                      {selected.shelter.capacity.toLocaleString("id-ID")}
                    </span>{" "}
                    jiwa · {selected.shelter.krb_status}
                  </p>
                </div>
              </div>
            </div>

            <div className="grid grid-cols-2 gap-2 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-2.5">
              <div>
                <p className="text-[11px] font-semibold text-[var(--ink-secondary)]">
                  Total Jarak
                </p>
                <p className="font-telemetry text-base font-extrabold text-[var(--ink-primary)]">
                  {formatDistance(selected.distanceM)}
                </p>
              </div>
              <div>
                <p className="text-[11px] font-semibold text-[var(--ink-secondary)]">
                  Estimasi Waktu
                </p>
                <p className="font-telemetry text-base font-extrabold text-[var(--ink-primary)]">
                  {formatDuration(selected.etaSeconds)}
                </p>
              </div>
            </div>

            {selected.shelter.facilities.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {selected.shelter.facilities.map((facility) => (
                  <span
                    key={facility}
                    className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 py-0.5 text-[11px] font-semibold text-[var(--ink-secondary)]"
                  >
                    {facility}
                  </span>
                ))}
              </div>
            )}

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

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
            <button
              type="button"
              onClick={onToggleVoice}
              disabled={!speechAvailable}
              aria-pressed={voiceEnabled && speechAvailable}
              className={`inline-flex min-h-[44px] items-center justify-center gap-2 rounded-[4px] border px-3 text-xs font-extrabold ${
                voiceEnabled && speechAvailable
                  ? "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
                  : "border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)]"
              } disabled:opacity-60`}
            >
              <SpeakerIcon muted={!voiceEnabled || !speechAvailable} size={16} />
              <span>
                {!speechAvailable
                  ? "Suara Tidak Didukung"
                  : voiceEnabled
                    ? "Suara: ON"
                    : "Suara: OFF"}
              </span>
            </button>

            <button
              type="button"
              onClick={onOpenReportFromNav}
              className="inline-flex min-h-[44px] items-center justify-center gap-2 rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-3 text-xs font-extrabold text-[var(--caution)]"
            >
              <VolunteerBarrierIcon size={16} />
              <span>Lapor Jalan Terputus</span>
            </button>
          </div>

          {!speechAvailable && (
            <p className="text-[11px] text-[var(--ink-secondary)]">
              Browser ini tidak mendukung Web Speech Synthesis untuk panduan suara Bahasa Indonesia.
            </p>
          )}

          {plan && plan.candidates.length > 0 && (
            <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
                  Ganti TES Alternatif (Top {Math.min(3, plan.candidates.length)})
                </h3>
                {selectedTargetShelterId && (
                  <button
                    type="button"
                    onClick={() => onSelectAlternativeShelter("")}
                    className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2.5 text-xs font-bold text-[var(--ink-primary)] underline"
                  >
                    Otomatis Terdekat
                  </button>
                )}
              </div>

              <div className="space-y-1.5">
                {plan.candidates.slice(0, 3).map((candidate, idx) => {
                  const isCurrent =
                    candidate.shelter.shelter_id === selected.shelter.shelter_id;
                  return (
                    <button
                      key={candidate.shelter.shelter_id}
                      type="button"
                      onClick={() =>
                        onSelectAlternativeShelter(candidate.shelter.shelter_id)
                      }
                      aria-pressed={isCurrent}
                      className={`flex min-h-[48px] w-full items-center justify-between gap-2 rounded-[4px] border px-3 py-2 text-left ${
                        isCurrent
                          ? "border-2 border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
                          : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-primary)] hover:border-[var(--border-strong)]"
                      }`}
                    >
                      <div className="min-w-0">
                        <p className="text-xs font-extrabold truncate">
                          {idx + 1}. {candidate.shelter.name}
                        </p>
                        <p className="text-[11px] opacity-85">
                          Kapasitas {candidate.shelter.capacity.toLocaleString("id-ID")} jiwa
                          {candidate.traversesSoftPenalty ? " · Melintasi Abu VONA" : ""}
                        </p>
                      </div>
                      <div className="shrink-0 text-right font-telemetry text-xs font-bold">
                        <p>{formatDistance(candidate.distanceM)}</p>
                        <p className="text-[11px] font-medium opacity-85">
                          {formatDuration(candidate.etaSeconds)}
                        </p>
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </>
      )}
    </section>
  );
}
