import { useState, type FormEvent } from "react";
import { fetchSitesForReview, reviewSite, type SiteForReview } from "../api/evacuationSites";
import { formatCoords, formatTimestampId } from "../utils/format";

export function SiteReviewPanel({ regionId, offline, onChanged }: {
  regionId: string;
  offline: boolean;
  onChanged: () => void;
}) {
  const [token, setToken] = useState("");
  const [sites, setSites] = useState<SiteForReview[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function load(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    setError(null);
    setSites(null);
    try {
      setSites(await fetchSitesForReview(regionId, token.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Gagal mengambil usulan pos.");
    } finally {
      setBusy(false);
    }
  }

  async function change(id: string, action: "verify" | "revoke") {
    setBusy(true);
    setError(null);
    try {
      await reviewSite(id, action, token.trim());
      onChanged();
      setSites(await fetchSitesForReview(regionId, token.trim()));
    } catch (err) {
      setError(err instanceof Error ? err.message : "Gagal memperbarui status pos.");
    } finally {
      setBusy(false);
    }
  }

  return (
    <details className="mt-4 space-y-3 rounded border border-[var(--border-subtle)] p-3 text-sm">
      <summary className="min-h-[44px] cursor-pointer pt-2 font-bold">Verifikasi Pos Evakuasi</summary>
      <form onSubmit={load} className="space-y-2">
        <label className="block">
          <span className="block text-xs font-bold">Token operator</span>
          <input type="password" autoComplete="off" required disabled={busy}
            value={token} onChange={(event) => { setToken(event.target.value); setSites(null); setError(null); }}
            className="min-h-[44px] w-full rounded border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2" />
        </label>
        <button type="submit" disabled={offline || busy || !token.trim()}
          className="min-h-[44px] rounded bg-[var(--ink-primary)] px-3 text-xs font-bold text-[var(--bg-surface)] disabled:opacity-60">
          {busy ? "Memproses…" : "Muat usulan wilayah"}
        </button>
      </form>
      {offline && <p className="text-xs">Verifikasi membutuhkan internet.</p>}
      {error && <p role="alert" className="text-xs">{error}</p>}
      {sites?.length === 0 && <p role="status" className="text-xs">Belum ada usulan pos di wilayah ini.</p>}
      {sites?.map((site) => (
        <div key={site.id} className="space-y-1 border-t border-[var(--border-subtle)] pt-2">
          <p className="font-bold">{site.name}</p>
          <p className="text-xs">{formatCoords(site.lat, site.lng)}{site.capacity ? ` · ${site.capacity} orang` : ""}</p>
          <p className="text-xs">{site.valid_until ? `Berlaku hingga ${formatTimestampId(site.valid_until)}` : "Menunggu verifikasi"}</p>
          <div className="flex flex-wrap gap-2">
            <button type="button" disabled={offline || busy} onClick={() => void change(site.id, "verify")}
              className="min-h-[44px] rounded border px-2 text-xs font-bold disabled:opacity-60">
              {site.status === "verified" ? "Perbarui verifikasi" : "Verifikasi sebagai pos aktif"}
            </button>
            <button type="button" disabled={offline || busy} onClick={() => void change(site.id, "revoke")}
              className="min-h-[44px] rounded border px-2 text-xs font-bold disabled:opacity-60">
              {site.status === "verified" ? "Tutup pos" : "Tolak usulan"}
            </button>
          </div>
        </div>
      ))}
    </details>
  );
}
