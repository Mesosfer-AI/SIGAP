import type { MapTheme } from "../map/basemapStyle";
import type { RegionDefinition } from "../types/models";
import { formatTimestampId } from "../utils/format";
import { SimulatorIcon, ThemeModeIcon } from "./Icons";

export interface TopStatusBarProps {
  regions: RegionDefinition[];
  selectedRegionId: string;
  onSelectRegion: (regionId: string) => void;
  isOffline: boolean;
  forcedOffline: boolean;
  snapshotUpdatedAt: string | null;
  theme: MapTheme;
  onToggleTheme: () => void;
  simulatorOpen: boolean;
  activeSimulationCount: number;
  onToggleSimulator: () => void;
  onOpenPosko: () => void;
  onOpenLanding?: () => void;
}

export function TopStatusBar({
  regions,
  selectedRegionId,
  onSelectRegion,
  isOffline,
  forcedOffline,
  snapshotUpdatedAt,
  theme,
  onToggleTheme,
  simulatorOpen,
  activeSimulationCount,
  onToggleSimulator,
  onOpenPosko,
  onOpenLanding,
}: TopStatusBarProps) {
  const simActive = activeSimulationCount > 0 || forcedOffline;

  return (
    <header className="shrink-0 w-full border-b-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 py-2.5 sm:px-4 text-[var(--ink-primary)]">
      <div className="flex flex-wrap items-center justify-between gap-2.5 sm:gap-3">
        <div className="flex min-w-0 items-center gap-3">
          <div className="flex items-center gap-2">
            <span
              aria-hidden="true"
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[#141413] text-xs font-extrabold tracking-tight text-[#F5F3EE]"
            >
              SR
            </span>
            <div className="leading-tight">
              <h1 className="text-sm sm:text-base font-extrabold tracking-tight text-[var(--ink-primary)]">
                SIGAP-Rute
              </h1>
              <p className="hidden sm:block text-[11px] font-medium text-[var(--ink-secondary)]">
                Navigasi Evakuasi MAGMA PVMBG
              </p>
            </div>
          </div>

          <div className="h-6 w-px bg-[var(--border-subtle)] hidden sm:block" aria-hidden="true" />

          <label className="sr-only" htmlFor="region-selector">
            Pilih Kawasan Gunung Api
          </label>
          <div className="relative flex items-center">
            <select
              id="region-selector"
              value={selectedRegionId}
              onChange={(event) => onSelectRegion(event.target.value)}
              aria-label="Pilih kawasan gunung api"
              className="h-11 max-w-[148px] sm:max-w-[200px] appearance-none self-center truncate rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] py-0 pl-3.5 pr-9 text-xs sm:text-sm font-bold leading-normal text-[var(--ink-primary)]"
            >
              {regions.map((reg) => (
                <option key={reg.region_id} value={reg.region_id}>
                  {reg.region_id === "merapi"
                    ? "G. Merapi"
                    : reg.region_id === "semeru"
                      ? "G. Semeru"
                      : reg.name}
                </option>
              ))}
            </select>
            <svg
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2.5"
              strokeLinecap="square"
              strokeLinejoin="miter"
              aria-hidden="true"
              className="pointer-events-none absolute right-3 text-[var(--ink-primary)]"
            >
              <path d="M6 9L12 15L18 9" />
            </svg>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <span
            role="status"
            aria-live="polite"
            className={`inline-flex min-h-[34px] items-center gap-1.5 rounded-[4px] border px-2.5 py-1 text-[11px] font-extrabold tracking-wide ${
              isOffline
                ? "border-[var(--caution)] bg-[var(--caution-bg)] text-[var(--caution)]"
                : "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`h-2 w-2 rounded-full ${
                isOffline ? "bg-[var(--caution)]" : "bg-[var(--safe)]"
              }`}
            />
            {isOffline ? "OFFLINE · IndexedDB" : "ONLINE"}
          </span>

          <span className="hidden md:inline-flex items-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 py-1 font-telemetry text-[11px] text-[var(--ink-secondary)]">
            Snapshot: {formatTimestampId(snapshotUpdatedAt)}
          </span>

          {onOpenLanding && (
            <button
              type="button"
              onClick={onOpenLanding}
              aria-label="Kembali ke beranda SIGAP-Rute"
              className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
            >
              Beranda
            </button>
          )}

          <button type="button" onClick={onOpenPosko} aria-haspopup="dialog" className="min-h-[44px] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold">
            Posko
          </button>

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
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
          >
            <ThemeModeIcon theme={theme} size={17} />
            <span className="hidden sm:inline">
              {theme === "dark" ? "Terang" : "Gelap"}
            </span>
          </button>

          <button
            type="button"
            onClick={onToggleSimulator}
            aria-expanded={simulatorOpen}
            aria-label="Buka Simulator Bencana Demo Juri"
            className={`inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border-2 px-3.5 text-xs font-extrabold ${
              simActive
                ? "border-[var(--danger)] bg-[var(--danger-bg)] text-[var(--danger)]"
                : simulatorOpen
                  ? "border-[var(--border-strong)] bg-[var(--ink-primary)] text-[var(--bg-surface)]"
                  : "border-[var(--border-strong)] bg-[var(--bg-elevated)] text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
            }`}
          >
            <SimulatorIcon size={16} />
            <span>Sim{activeSimulationCount > 0 ? ` (${activeSimulationCount})` : ""}</span>
          </button>
        </div>
      </div>
    </header>
  );
}
