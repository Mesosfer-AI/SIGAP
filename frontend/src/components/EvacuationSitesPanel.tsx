import { useRef, useState, type FormEvent } from "react";
import { submitEvacuationSite } from "../api/evacuationSites";
import type { EvacuationSiteProposal, VerifiedEvacuationSite } from "../types/models";
import type { MapCoordinate } from "../routing/evacuationOrigin";
import { formatCoords, formatTimestampId } from "../utils/format";

const CARD = "space-y-3 rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4";
const FIELD = "min-h-[44px] w-full rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-canvas)] px-3";

export function EvacuationSitesPanel({ sites, status, disabled, hasCurrentHazards, onSelect }: {
  sites: VerifiedEvacuationSite[];
  status: "loading" | "ready" | "error" | "offline";
  disabled: boolean;
  hasCurrentHazards: boolean;
  onSelect: (id: string) => void;
}) {
  const message = status === "offline" ? "Sambungkan internet untuk memeriksa status pos."
    : status === "error" ? "Status pos belum bisa diperiksa."
      : status === "loading" ? "Memeriksa pos yang aktif…"
        : sites.length === 0 ? "Belum ada pos yang aktif dan terverifikasi di wilayah ini." : null;

  return (
    <section className={CARD} aria-labelledby="evacuation-sites-heading">
      <h2 id="evacuation-sites-heading" className="text-sm font-extrabold">Pos Evakuasi Terverifikasi</h2>
      {message && <p role="status" className="text-xs text-[var(--ink-secondary)]">{message}</p>}
      {sites.length > 0 && !hasCurrentHazards && (
        <p role="status" className="text-xs text-[var(--ink-secondary)]">Rute ke pos memerlukan data bahaya terbaru.</p>
      )}
      {sites.length > 0 && <ul className="space-y-2">
        {sites.map((site) => (
          <li key={site.id} className="space-y-1 rounded border border-[var(--border-subtle)] p-2">
            <button type="button" disabled={disabled || !hasCurrentHazards} onClick={() => onSelect(site.id)}
              className="min-h-[44px] w-full px-2 text-left text-sm font-bold underline disabled:opacity-60">
              Rute ke {site.name}
            </button>
            <p className="px-2 text-xs text-[var(--ink-secondary)]">
              {site.capacity ? `Kapasitas tercatat ${site.capacity.toLocaleString("id-ID")} orang · ` : ""}
              Verifikasi berlaku hingga {formatTimestampId(site.valid_until)}
            </p>
          </li>
        ))}
      </ul>}
    </section>
  );
}

export function SiteProposalForm({ regionId, pin, offline }: {
  regionId: string;
  pin: MapCoordinate | null;
  offline: boolean;
}) {
  const [name, setName] = useState("");
  const [capacity, setCapacity] = useState("");
  const [pending, setPending] = useState(false);
  const [feedback, setFeedback] = useState<{ error: boolean; message: string } | null>(null);
  const lastAttempt = useRef<{ fingerprint: string; id: string } | null>(null);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!pin || pending || offline || !name.trim()) return;
    const fields = { ...pin, region_id: regionId, name: name.trim(), capacity: capacity ? Number(capacity) : null };
    const fingerprint = JSON.stringify(fields);
    if (lastAttempt.current?.fingerprint !== fingerprint) {
      const id = globalThis.crypto?.randomUUID?.();
      if (!id) {
        setFeedback({ error: true, message: "Buka aplikasi lewat HTTPS untuk mengirim usulan." });
        return;
      }
      lastAttempt.current = { fingerprint, id };
    }
    const proposal: EvacuationSiteProposal = { ...fields, id: lastAttempt.current.id };
    setPending(true);
    setFeedback(null);
    try {
      await submitEvacuationSite(proposal);
      setFeedback({ error: false, message: "Usulan pos dikirim untuk diperiksa operator." });
      setName("");
      setCapacity("");
      lastAttempt.current = null;
    } catch (err) {
      setFeedback({ error: true, message: err instanceof Error ? err.message : "Usulan pos gagal dikirim." });
    } finally {
      setPending(false);
    }
  }

  return (
    <form className={CARD} onSubmit={submit}>
      <h2 className="text-sm font-extrabold">Usulkan Pos Evakuasi</h2>
      <p className="text-xs text-[var(--ink-secondary)]">
        {pin ? `Titik di peta ${formatCoords(pin.lat, pin.lng)}. Geser dengan memilih lokasi lain di peta.`
          : "Pilih titik pos di peta."} Pos tampil setelah diverifikasi operator.
      </p>
      <label className="block space-y-1 text-xs font-semibold">
        <span>Nama pos</span>
        <input className={FIELD} value={name} onChange={(event) => setName(event.target.value)} maxLength={100} required />
      </label>
      <label className="block space-y-1 text-xs font-semibold">
        <span>Kapasitas orang (opsional)</span>
        <input className={FIELD} type="number" min={1} max={100_000} step={1}
          value={capacity} onChange={(event) => setCapacity(event.target.value)} />
      </label>
      {offline && <p className="text-xs text-[var(--ink-secondary)]">Pengiriman usulan pos membutuhkan internet.</p>}
      {feedback && <p role={feedback.error ? "alert" : "status"} className="text-xs">{feedback.message}</p>}
      <button type="submit" disabled={!pin || !name.trim() || pending || offline}
        className="min-h-[44px] rounded bg-[var(--ink-primary)] px-3 text-xs font-extrabold text-[var(--bg-surface)] disabled:opacity-60">
        {pending ? "Mengirim…" : "Kirim usulan pos"}
      </button>
    </form>
  );
}
