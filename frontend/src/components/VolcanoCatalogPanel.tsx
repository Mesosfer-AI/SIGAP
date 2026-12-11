import { useState } from "react";
import type { VolcanoCatalog } from "../types/models";
import { formatTimestampId } from "../utils/format";

const ACTIVITY_LABELS = ["", "I · Normal", "II · Waspada", "III · Siaga", "IV · Awas"];

export interface VolcanoCatalogPanelProps {
  catalog: VolcanoCatalog | null;
  loading: boolean;
  error: string | null;
  isOffline: boolean;
  onRefresh: () => void;
  onOpenPack: (regionId: string) => void;
}

export function VolcanoCatalogPanel({ catalog, loading, error, isOffline, onRefresh, onOpenPack }: VolcanoCatalogPanelProps) {
  const [search, setSearch] = useState("");
  const query = search.trim().toLowerCase();
  const volcanoes = catalog?.volcanoes ?? [];
  const results = volcanoes.filter((item) =>
    [item.name, item.code, item.province, item.regency].some((field) => field?.toLowerCase().includes(query)),
  );

  return (
    <section id="panel-catalog" role="tabpanel" aria-labelledby="tab-catalog" className="space-y-2.5">
      <div className="flex items-start justify-between gap-2">
        <div>
          <h3 className="text-sm font-extrabold">Katalog Gunung Api MAGMA</h3>
          {catalog && (
            <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
              {isOffline ? "Salinan offline" : "Data PVMBG"} · {catalog.fetched_at ? formatTimestampId(catalog.fetched_at) : "Waktu sumber belum tersedia"}
            </p>
          )}
        </div>
        <button type="button" onClick={onRefresh} disabled={isOffline || loading} className="min-h-11 rounded border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 text-xs font-bold disabled:opacity-55">
          {loading ? "Memuat..." : "Segarkan katalog"}
        </button>
      </div>
      {error && <p role="status" className="hazard-tier-info rounded p-2 text-xs">{error}{catalog && " Menampilkan data terakhir tersimpan."}</p>}
      {!catalog && !error && !loading && (
        <p className="text-xs text-[var(--ink-secondary)]">Katalog belum tersimpan. Buka SIGAP-Rute dengan koneksi internet untuk mengunduhnya.</p>
      )}
      {catalog && (
        <>
          <label className="block text-xs font-bold" htmlFor="volcano-search">Cari nama, kode, atau wilayah</label>
          <input id="volcano-search" type="search" value={search} onChange={(event) => setSearch(event.target.value)} className="min-h-11 w-full rounded border border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 text-sm" />
          <p role="status" className="text-xs text-[var(--ink-secondary)]">{results.length} dari {volcanoes.length} gunung api</p>
          <ul className="space-y-2">
            {results.map((item) => (
              <li key={item.code} className="rounded border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-2.5">
                <div className="flex flex-wrap items-baseline justify-between gap-x-2">
                  <h4 className="text-sm font-extrabold">{item.name} <span className="font-telemetry text-[11px] text-[var(--ink-secondary)]">{item.code}</span></h4>
                  <span className="text-xs font-semibold">{ACTIVITY_LABELS[item.activity_level ?? 0] || "Level belum tersedia"}</span>
                </div>
                <p className="mt-0.5 text-xs text-[var(--ink-secondary)]">{[item.province, item.regency].filter(Boolean).join(" · ")}</p>
                {(item.latitude !== null && item.longitude !== null) && (
                  <p className="mt-0.5 font-telemetry text-[11px] text-[var(--ink-secondary)]">
                    {item.latitude.toFixed(4)}, {item.longitude.toFixed(4)}{item.elevation_m !== null && ` · ${item.elevation_m.toLocaleString("id-ID")} m`}
                  </p>
                )}
                {item.region_id ? (
                  <button type="button" onClick={() => item.region_id && onOpenPack(item.region_id)} className="mt-2 min-h-11 rounded border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-xs font-bold">Buka paket {item.name}</button>
                ) : (
                  <p className="mt-1 text-xs text-[var(--ink-secondary)]">Paket evakuasi belum tersedia</p>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}
