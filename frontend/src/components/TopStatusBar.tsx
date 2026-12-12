import type { MapTheme } from "../map/basemapStyle";
import { VolcanoSelector, type VolcanoSelectorProps } from "./VolcanoSelector";
import { formatTimestampId } from "../utils/format";
import { ThemeModeIcon } from "./Icons";

export interface TopStatusBarProps extends VolcanoSelectorProps {
  isOffline: boolean;
  snapshotUpdatedAt: string | null;
  theme: MapTheme;
  onToggleTheme: () => void;
  onOpenPosko: () => void;
  onOpenLanding?: () => void;
}

export function TopStatusBar({
  isOffline,
  snapshotUpdatedAt,
  theme,
  onToggleTheme,
  onOpenPosko,
  onOpenLanding,
  ...selectorProps
}: TopStatusBarProps) {
  const { selectedVolcanoCode } = selectorProps;
  return (
    <header className="shrink-0 w-full border-b-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 py-2.5 sm:px-4 text-[var(--ink-primary)]">
      <div className="flex flex-wrap items-center justify-between gap-2.5 sm:gap-3">
        <div className="flex min-w-0 items-center gap-3">
          <div className="flex items-center gap-2">
            <img src="/icons/sigap-rute.svg" alt="" className="h-8 w-8 shrink-0" />
            <div className="leading-tight">
              <h1 className="text-sm sm:text-base font-extrabold tracking-tight text-[var(--primary)]">
                SIGAP-RUTE
              </h1>
              <p className="hidden sm:block text-[11px] font-medium text-[var(--ink-secondary)]">
                Navigasi Evakuasi MAGMA PVMBG
              </p>
            </div>
          </div>

          <div className="h-6 w-px bg-[var(--border-subtle)] hidden sm:block" aria-hidden="true" />

          <VolcanoSelector {...selectorProps} />
        </div>

        <div className="flex flex-wrap items-center gap-2.5">
          <span
            role="status"
            aria-live="polite"
            title={isOffline ? "OFFLINE · IndexedDB" : "ONLINE"}
            className={`group inline-flex min-h-[34px] items-center rounded-[4px] border px-2.5 py-1 text-[11px] tracking-wide ${
              isOffline
                ? "gap-1.5 border-[var(--caution)]/65 bg-[var(--caution-bg)] font-extrabold text-[var(--caution)]"
                : "border-[var(--border-subtle)] bg-[var(--bg-surface)] font-bold text-[var(--ink-secondary)]"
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

          <span className="hidden md:inline-flex items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-2 py-1 font-telemetry text-[11px] font-bold text-[var(--ink-secondary)]">
            {selectedVolcanoCode ? "Katalog" : "Snapshot"}: {formatTimestampId(snapshotUpdatedAt)}
          </span>

          {onOpenLanding && (
            <button
              type="button"
              onClick={onOpenLanding}
              aria-label="Kembali ke beranda SIGAP-Rute"
              className="min-h-[44px] rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
            >
              Beranda
            </button>
          )}

          {!selectedVolcanoCode && <button type="button" onClick={onOpenPosko} aria-haspopup="dialog" className="min-h-[44px] rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)]">
            Posko
          </button>}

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
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
          >
            <ThemeModeIcon theme={theme} size={18} />
          </button>

        </div>
      </div>
    </header>
  );
}
