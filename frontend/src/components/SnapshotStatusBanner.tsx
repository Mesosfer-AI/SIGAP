import { useEffect, useState } from "react";
import { formatTimestampId } from "../utils/format";
import { getSnapshotFreshness, SNAPSHOT_MAX_AGE_MS } from "../utils/snapshotFreshness";

interface SnapshotStatusBannerProps {
  snapshotUpdatedAt: string | null;
  statusLevel?: number;
  isCached?: boolean;
  isLoading: boolean;
  isOffline: boolean;
}

export function SnapshotStatusBanner({
  snapshotUpdatedAt,
  statusLevel,
  isCached,
  isLoading,
  isOffline,
}: SnapshotStatusBannerProps) {
  const [now, setNow] = useState(Date.now);
  const freshness = getSnapshotFreshness(snapshotUpdatedAt, now);
  const statusUnavailable = statusLevel === 0;

  useEffect(() => {
    let timeoutId: number | undefined;
    const update = () => {
      window.clearTimeout(timeoutId);
      const time = Date.now();
      setNow(time);

      if (snapshotUpdatedAt && getSnapshotFreshness(snapshotUpdatedAt, time) === "recent") {
        const expiresAt = Date.parse(snapshotUpdatedAt) + SNAPSHOT_MAX_AGE_MS;
        timeoutId = window.setTimeout(update, expiresAt - time);
      }
    };

    update();
    document.addEventListener("visibilitychange", update);
    return () => {
      window.clearTimeout(timeoutId);
      document.removeEventListener("visibilitychange", update);
    };
  }, [snapshotUpdatedAt]);

  if (freshness === "recent" && !statusUnavailable && !isCached && !isOffline) return null;

  if (isLoading && !snapshotUpdatedAt) {
    return (
      <p role="status" className="shrink-0 px-4 py-2 text-xs text-[var(--ink-secondary)]">
        Memuat data bahaya MAGMA…
      </p>
    );
  }

  return (
    <p role="status" className="shrink-0 border-b border-[var(--caution)] bg-[var(--caution-bg)] px-4 py-2 text-xs text-[var(--ink-primary)]">
      <strong>
        {freshness === "stale" &&
          `Data bahaya perlu diperbarui. Data terakhir ${formatTimestampId(snapshotUpdatedAt)}.`}
        {freshness === "unavailable" && "Data bahaya belum tersedia."}
        {freshness === "recent" && (isCached || isOffline
          ? `Pembaruan langsung belum tersedia. Menampilkan salinan data MAGMA ${formatTimestampId(snapshotUpdatedAt)}.`
          : "Status aktivitas gunung api belum tersedia.")}
      </strong>{" "}
      Ikuti arahan petugas posko.
    </p>
  );
}
