import type { DisasterAlertEvent } from "../utils/disasterAlert";
import { formatTimestampId } from "../utils/format";
import { HazardTriangleIcon, RouteSafeIcon } from "./Icons";

export interface DisasterAlertBannerProps {
  alert: DisasterAlertEvent;
  onEvacuate: () => void;
  onDismiss: () => void;
}

export function DisasterAlertBanner({
  alert,
  onEvacuate,
  onDismiss,
}: DisasterAlertBannerProps) {
  const tierClass = alert.severity === "critical" ? "hazard-tier-hard" : "hazard-tier-soft";

  return (
    <div
      role="alert"
      aria-live="assertive"
      className={`${tierClass} w-full border-x-0 border-t-0 px-4 py-3 sm:px-6`}
    >
      <div className="mx-auto flex max-w-6xl flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex items-start gap-2.5 min-w-0">
          <HazardTriangleIcon size={20} className="mt-0.5 shrink-0" />
          <div className="min-w-0 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <span className="rounded-[4px] border border-current px-2 py-0.5 text-[11px] font-extrabold uppercase tracking-wider">
                {alert.offline ? "PERINGATAN BENCANA · OFFLINE" : "PERINGATAN BENCANA"}
              </span>
              <span className="font-telemetry text-[11px] font-bold opacity-90">
                {alert.source === "posko" ? "Deteksi posko" : alert.source === "test" ? "Simulasi" : "Data aplikasi"} · {formatTimestampId(alert.timestamp)}
              </span>
            </div>
            <p className="text-sm font-extrabold leading-snug text-[var(--ink-primary)]">
              {alert.title}
            </p>
            <p className="text-xs leading-relaxed text-[var(--ink-primary)]">
              {alert.body}
            </p>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2.5 shrink-0">
          <button
            type="button"
            onClick={onEvacuate}
            className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-danger)] px-3.5 text-xs font-extrabold text-[var(--cta-ink)]"
          >
            <RouteSafeIcon size={16} />
            <span>Lihat rute keluar zona</span>
          </button>
          <button
            type="button"
            onClick={onDismiss}
            className="inline-flex min-h-[38px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3.5 text-xs font-extrabold text-[var(--ink-primary)]"
          >
            Tutup
          </button>
        </div>
      </div>
    </div>
  );
}
