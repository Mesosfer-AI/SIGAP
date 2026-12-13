import { useEffect, useRef, useState } from "react";
import type { MapTheme } from "../map/basemapStyle";
import { VolcanoSelector, type VolcanoSelectorProps } from "./VolcanoSelector";
import { CloseIcon, MenuIcon, ThemeModeIcon } from "./Icons";

export interface TopStatusBarProps extends VolcanoSelectorProps {
  isOffline: boolean;
  theme: MapTheme;
  onToggleTheme: () => void;
  onOpenPosko: () => void;
  onOpenLanding?: () => void;
}

export function TopStatusBar({
  isOffline,
  theme,
  onToggleTheme,
  onOpenPosko,
  onOpenLanding,
  ...selectorProps
}: TopStatusBarProps) {
  const { selectedVolcanoCode } = selectorProps;
  const [menuOpen, setMenuOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!menuOpen) return;
    const handlePointerDown = (event: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(event.target as Node)) {
        setMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMenuOpen(false);
      }
    };
    document.addEventListener("pointerdown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [menuOpen]);

  return (
    <header className="w-full border-b-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-2.5 sm:px-4 lg:px-5 text-[var(--ink-primary)]">
      <div className="flex flex-wrap items-center justify-between gap-x-2.5 gap-y-2 sm:flex-nowrap">
        <div className="order-1 flex min-w-0 items-center gap-2">
          <img src="/icons/sigap-rute.svg" alt="" className="h-8 w-8 shrink-0" />
          <div className="min-w-0 leading-tight">
            <h1 className="truncate text-sm sm:text-base font-extrabold tracking-tight text-[var(--primary)]">
              SIGAP-RUTE
            </h1>
            <p className="hidden lg:block text-[11px] font-medium text-[var(--ink-secondary)]">
              Navigasi Evakuasi MAGMA PVMBG
            </p>
          </div>
        </div>

        <div className="order-3 flex w-full items-center gap-3 sm:order-2 sm:mr-auto sm:w-auto">
          <div className="hidden h-6 w-px bg-[var(--border-subtle)] sm:block" aria-hidden="true" />
          <VolcanoSelector {...selectorProps} />
        </div>

        <div className="order-2 flex shrink-0 items-center sm:order-3">
          <div className="hidden lg:flex items-center gap-2.5">
            <span
              role="status"
              aria-live="polite"
              title={isOffline ? "OFFLINE · IndexedDB" : "ONLINE"}
              className={`group inline-flex min-h-[36px] items-center rounded-[4px] border px-2.5 py-1 text-[11px] tracking-wide ${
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

            {!selectedVolcanoCode && (
              <button
                type="button"
                onClick={onOpenPosko}
                aria-haspopup="dialog"
                className="min-h-[44px] rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
              >
                Posko
              </button>
            )}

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

          <div ref={menuRef} className="relative lg:hidden">
            <button
              type="button"
              onClick={() => setMenuOpen((prev) => !prev)}
              aria-expanded={menuOpen}
              aria-haspopup="menu"
              aria-label={menuOpen ? "Tutup menu navigasi" : "Buka menu navigasi"}
              className="relative inline-flex min-h-[40px] min-w-[40px] items-center justify-center rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
            >
              {menuOpen ? <CloseIcon size={18} /> : <MenuIcon size={18} />}
              {isOffline && (
                <span
                  aria-hidden="true"
                  className="absolute -right-1 -top-1 h-2.5 w-2.5 rounded-full border border-[var(--bg-surface)] bg-[var(--caution)]"
                />
              )}
            </button>

            {menuOpen && (
              <div
                role="menu"
                aria-label="Menu navigasi"
                className="absolute right-0 top-full z-40 mt-2 w-56 rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] p-2 shadow-lg space-y-1.5"
              >
                <div
                  role="status"
                  aria-live="polite"
                  className={`flex min-h-[36px] items-center gap-2 rounded-[4px] border px-2.5 py-1 text-[11px] font-extrabold ${
                    isOffline
                      ? "border-[var(--caution)]/65 bg-[var(--caution-bg)] text-[var(--caution)]"
                      : "border-[var(--border-subtle)] bg-[var(--bg-surface)] text-[var(--ink-secondary)]"
                  }`}
                >
                  <span
                    aria-hidden="true"
                    className={`h-2.5 w-2.5 shrink-0 rounded-full ${
                      isOffline ? "bg-[var(--caution)]" : "bg-[var(--safe)]"
                    }`}
                  />
                  <span>{isOffline ? "OFFLINE · IndexedDB" : "ONLINE"}</span>
                </div>

                {onOpenLanding && (
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenLanding();
                    }}
                    className="flex min-h-[42px] w-full items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-left text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
                  >
                    Beranda
                  </button>
                )}

                {!selectedVolcanoCode && (
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => {
                      setMenuOpen(false);
                      onOpenPosko();
                    }}
                    className="flex min-h-[42px] w-full items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-left text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
                  >
                    Posko
                  </button>
                )}

                <button
                  type="button"
                  role="menuitem"
                  onClick={() => {
                    onToggleTheme();
                    setMenuOpen(false);
                  }}
                  className="flex min-h-[42px] w-full items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-left text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
                >
                  <ThemeModeIcon theme={theme} size={16} />
                  <span>{theme === "dark" ? "Tema Terang" : "Tema Gelap"}</span>
                </button>
              </div>
            )}
          </div>
        </div>
      </div>
    </header>
  );
}
