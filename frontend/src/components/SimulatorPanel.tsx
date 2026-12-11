import {
  PILOT_PRESET_LOCATIONS,
  type PilotPresetLocation,
  type SimulationScenario,
} from "../types/models";
import { CloseIcon, HazardTriangleIcon, SimulatorIcon } from "./Icons";

export interface SimulatorPanelProps {
  open: boolean;
  scenarios: SimulationScenario[];
  activeScenarioIds: string[];
  forcedOffline: boolean;
  userLocation: { lat: number; lng: number; label: string };
  onClose: () => void;
  onToggleScenario: (scenarioId: string) => void;
  onToggleForcedOffline: () => void;
  onSelectPreset: (preset: PilotPresetLocation) => void;
  onResetAll: () => void;
}

export function SimulatorPanel({
  open,
  scenarios,
  activeScenarioIds,
  forcedOffline,
  userLocation,
  onClose,
  onToggleScenario,
  onToggleForcedOffline,
  onSelectPreset,
  onResetAll,
}: SimulatorPanelProps) {
  if (!open) {
    return null;
  }

  return (
    <div
      role="dialog"
      aria-modal="false"
      aria-label="Simulator Bencana Demo Juri"
      className="fixed inset-y-0 right-0 z-40 flex w-full max-w-md flex-col border-l-2 border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)] shadow-2xl"
    >
      <div className="flex items-center justify-between gap-2 border-b-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] px-4 py-3">
        <div className="flex items-center gap-2">
          <SimulatorIcon size={18} className="text-[var(--danger)]" />
          <h2 className="text-sm font-extrabold uppercase tracking-wide">
            Simulator Bencana (Demo)
          </h2>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Tutup panel simulator bencana"
          className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
        >
          <CloseIcon size={16} />
        </button>
      </div>

      <div className="flex-1 overflow-y-auto p-4 space-y-4">
        <div role="status" className="hazard-tier-hard rounded-[6px] p-3">
          <div className="flex items-start gap-2">
            <HazardTriangleIcon size={18} className="mt-0.5 shrink-0" />
            <div>
              <p className="text-xs font-extrabold uppercase tracking-wide">
                MODE SIMULASI DEMO (BUKAN DATA REAL-TIME)
              </p>
              <p className="mt-1 text-xs font-medium">
                Gunakan kontrol di bawah ini untuk menguji auto-reroute offline, Mode Keluar Zona
                Bahaya, dan simulasi Airplane Mode di dalam ruangan.
              </p>
            </div>
          </div>
        </div>

        <div className="space-y-2">
          <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-secondary)]">
            1. Posisi Pilot Indoor Demo
          </h3>
          <div className="grid grid-cols-1 gap-2.5">
            {PILOT_PRESET_LOCATIONS.map((preset) => {
              const isCurrent =
                Math.abs(userLocation.lat - preset.lat) < 0.0005 &&
                Math.abs(userLocation.lng - preset.lng) < 0.0005;
              return (
                <button
                  key={preset.id}
                  type="button"
                  onClick={() => onSelectPreset(preset)}
                  aria-pressed={isCurrent}
                  className={`flex min-h-[48px] w-full items-center justify-between gap-2.5 rounded-[4px] border px-3.5 py-2.5 text-left ${
                    isCurrent
                      ? "border-2 border-[var(--border-strong)] bg-[var(--ink-primary)] text-[var(--bg-surface)]"
                      : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-primary)] hover:border-[var(--border-strong)]"
                  }`}
                >
                  <div>
                    <p className="text-xs font-extrabold">
                      {preset.label} ({preset.regionId === "merapi" ? "Merapi" : "Semeru"})
                    </p>
                    <p className="text-[11px] opacity-80">{preset.description}</p>
                  </div>
                  <span className="font-telemetry text-[10px] font-bold uppercase">
                    {isCurrent ? "Aktif" : "Pilih"}
                  </span>
                </button>
              );
            })}
          </div>
        </div>

        <div className="space-y-2">
          <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-secondary)]">
            2. Skenario Bencana Deterministik (1-Klik)
          </h3>
          {scenarios.length === 0 ? (
            <p className="rounded-[4px] bg-[var(--bg-elevated)] p-3 text-xs text-[var(--ink-secondary)]">
              Skenario simulasi belum tersedia untuk kawasan ini.
            </p>
          ) : (
            <div className="space-y-2.5">
              {scenarios.map((scenario) => {
                const active = activeScenarioIds.includes(scenario.scenario_id);
                const firstAction =
                  scenario.hazard_polygons.features[0]?.properties?.routing_action ??
                  "HARD_BLOCK";
                return (
                  <label
                    key={scenario.scenario_id}
                    className={`flex min-h-[52px] items-start gap-3 rounded-[6px] border p-3 ${
                      active
                        ? firstAction === "SOFT_PENALTY"
                          ? "hazard-tier-soft"
                          : "hazard-tier-hard"
                        : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-primary)]"
                    }`}
                  >
                    <input
                      type="checkbox"
                      checked={active}
                      onChange={() => onToggleScenario(scenario.scenario_id)}
                      className="mt-1 h-4 w-4 shrink-0 accent-[var(--danger)]"
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-extrabold">{scenario.title}</span>
                        <span className="rounded-[4px] border border-current px-1.5 py-0.5 font-telemetry text-[10px] font-bold">
                          {firstAction}
                        </span>
                      </div>
                      <p className="mt-1 text-[11px] leading-snug opacity-90">
                        {scenario.description}
                      </p>
                    </div>
                  </label>
                );
              })}
            </div>
          )}
        </div>

        <div className="space-y-2">
          <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-secondary)]">
            3. Simulasi Jaringan (Airplane Mode)
          </h3>
          <div className="flex items-center justify-between gap-3 rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3">
            <div className="min-w-0">
              <p className="text-xs font-extrabold text-[var(--ink-primary)]">
                Paksa Mode Offline (Simulasi Airplane Mode)
              </p>
              <p className="mt-0.5 text-[11px] text-[var(--ink-secondary)]">
                Memutus seluruh panggilan BFF & WMS menjadi 0 request secara instan.
              </p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={forcedOffline}
              aria-label="Paksa Mode Offline (Simulasi Airplane Mode)"
              onClick={onToggleForcedOffline}
              className="inline-flex min-h-[44px] min-w-[56px] shrink-0 items-center justify-center rounded-[4px]"
            >
              <span
                aria-hidden="true"
                className={`relative inline-flex h-8 w-14 items-center rounded-[4px] border-2 border-[var(--border-strong)] transition-colors ${
                  forcedOffline ? "bg-[var(--caution)]" : "bg-[var(--bg-surface)]"
                }`}
              >
                <span
                  className={`inline-block h-5 w-5 rounded-[2px] border border-[var(--border-strong)] bg-[var(--bg-surface)] transition-transform ${
                    forcedOffline ? "translate-x-7" : "translate-x-1"
                  }`}
                />
              </span>
            </button>
          </div>
        </div>
      </div>

      <div className="border-t-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] p-4">
        <button
          type="button"
          onClick={onResetAll}
          className="flex min-h-[48px] w-full items-center justify-center rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-4 text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
        >
          Reset ke Data Resmi MAGMA Asli
        </button>
      </div>
    </div>
  );
}
