import { useEffect, useRef, useState, type FormEvent } from "react";
import { CloseIcon } from "../components/Icons";
import { SiteReviewPanel } from "../components/SiteReviewPanel";
import { formatTimestampId } from "../utils/format";
import { fetchPoskoMessages } from "./lan";
import { PoskoQrScanner } from "./PoskoQrScanner";
import type { PoskoUpdate } from "./updates";

interface PoskoPanelProps {
  regionId: string;
  isOffline: boolean;
  onSitesChanged: () => void;
  configured: boolean;
  graphId?: string;
  updates: readonly PoskoUpdate[];
  onMessages: (messages: string[]) => Promise<string>;
  onClose: () => void;
}

function initialPoskoAddress(): string {
  const configured = import.meta.env.VITE_POSKO_URL?.trim() ?? "";
  try {
    return localStorage.getItem("sigap-posko-url") || configured;
  } catch {
    return configured;
  }
}

export function PoskoPanel({ regionId, isOffline, onSitesChanged, configured, graphId, updates, onMessages, onClose }: PoskoPanelProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [address, setAddress] = useState(initialPoskoAddress);
  const [syncing, setSyncing] = useState(false);
  const [status, setStatus] = useState<{ message: string; error: boolean } | null>(null);
  const latest = updates.reduce((time, update) => Math.max(time, update.issuedAt), 0);
  const closed = updates.filter((update) => update.closed);
  const stale = closed.filter((update) => update.expiresAt <= Date.now() / 1000).length;

  useEffect(() => {
    if (dialog.current && !dialog.current.open) dialog.current.showModal();
  }, []);

  async function sync(event: FormEvent) {
    event.preventDefault();
    setSyncing(true);
    setStatus(null);
    try {
      const messages = await fetchPoskoMessages(address);
      const message = await onMessages(messages);
      setStatus({ message, error: false });
      try {
        localStorage.setItem("sigap-posko-url", address.trim());
      } catch {
        // A remembered address is optional in browsers with restricted storage.
      }
    } catch (error) {
      setStatus({ message: error instanceof Error ? error.message : "Gagal mengambil pembaruan posko.", error: true });
    } finally {
      setSyncing(false);
    }
  }

  return (
    <dialog
      ref={dialog}
      onClose={onClose}
      aria-labelledby="posko-title"
      className="m-auto max-h-[calc(100dvh-2rem)] w-[calc(100%-2rem)] max-w-md overflow-y-auto rounded-md border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 text-[var(--ink-primary)] backdrop:bg-black/55"
    >
      <header className="mb-3 flex items-center justify-between gap-2">
        <h2 id="posko-title" className="font-extrabold">Pembaruan Posko</h2>
        <button type="button" aria-label="Tutup panel posko" onClick={onClose} className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-primary)]">
          <CloseIcon size={16} />
        </button>
      </header>
      {!configured ? (
        <p role="status" className="text-sm">Kunci publik posko belum dikonfigurasi untuk aplikasi ini.</p>
      ) : !graphId ? (
        <p role="status" className="text-sm">Muat graf wilayah untuk menerima pembaruan posko.</p>
      ) : (
        <div className="space-y-4 text-sm">
          <p>
            {closed.length} ruas ditutup oleh posko.
            {latest > 0 && ` Pembaruan terakhir ${formatTimestampId(new Date(latest * 1000).toISOString())}.`}
          </p>
          {stale > 0 && (
            <p className="rounded bg-[var(--caution-bg)] p-2 text-[var(--caution)]">
              {stale} penutupan perlu konfirmasi terbaru. Ruas tetap dihindari hingga posko membuka kembali.
            </p>
          )}
          <form className="space-y-2" onSubmit={(event) => void sync(event)}>
            <label className="block font-semibold" htmlFor="posko-address">Alamat posko di Wi-Fi lokal</label>
            <input
              id="posko-address"
              type="url"
              required
              value={address}
              onChange={(event) => setAddress(event.target.value)}
              placeholder="http://192.168.4.1:8780"
              className="min-h-11 w-full rounded border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2"
            />
            <button type="submit" disabled={syncing} className="min-h-11 w-full rounded bg-[var(--ink-primary)] px-3 font-bold text-[var(--bg-surface)] disabled:opacity-60">
              {syncing ? "Mengambil pembaruan..." : "Sinkron dari Posko"}
            </button>
            {status && <p role={status.error ? "alert" : "status"}>{status.message}</p>}
          </form>
          <PoskoQrScanner onMessage={(message) => onMessages([message])} />
          <p className="break-all font-telemetry text-[11px] text-[var(--ink-secondary)]">ID graf {graphId}</p>
        </div>
      )}
      <SiteReviewPanel key={regionId} regionId={regionId} offline={isOffline} onChanged={onSitesChanged} />
    </dialog>
  );
}
