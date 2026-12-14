import type { OfficialKrbZones, VolcanoCatalogHazards, VolcanoCatalogItem } from "../types/models";
import { formatCoords, formatTimestampId } from "../utils/format";

const activityLabels = ["", "Level I · Normal", "Level II · Waspada", "Level III · Siaga", "Level IV · Awas"];
const krbLegend = [
  { level: 1, label: "KRB I", color: "#CA8A04" },
  { level: 2, label: "KRB II", color: "#EA580C" },
  { level: 3, label: "KRB III", color: "#DC2626" },
];

function formatReportDate(issuedAt: string): string {
  const isoDay = /^\d{4}-\d{2}-\d{2}/.exec(issuedAt)?.[0];
  if (!isoDay) return issuedAt;
  const day = new Date(isoDay);
  return Number.isNaN(day.getTime()) ? issuedAt
    : new Intl.DateTimeFormat("id-ID", { dateStyle: "long", timeZone: "UTC" }).format(day);
}

export function VolcanoOverview({ volcano, fetchedAt, cached, onRefresh, loading, error, isOffline, zones, children }: {
  children: React.ReactNode;
  volcano: VolcanoCatalogItem;
  fetchedAt: string | null;
  cached: boolean;
  onRefresh: () => void;
  loading: boolean;
  error: string | null;
  isOffline: boolean;
  zones: {
    response: VolcanoCatalogHazards | null;
    officialKrbZones: OfficialKrbZones | null;
    krbCached: boolean;
    loading: boolean;
  };
}) {
  const { response, officialKrbZones } = zones;
  const refreshing = loading || zones.loading;
  const legend = krbLegend.filter(({ level }) =>
    officialKrbZones?.features.some((feature) => feature.properties.krb_level === level),
  );

  return (
    <section className="space-y-4 p-4" aria-label="Informasi aktivitas gunung api">
      {children}
      <div className="space-y-2 rounded-md border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4">
        <h2 className="text-lg font-extrabold">{volcano.name}</h2>
        <p className="text-sm text-[var(--ink-secondary)]">{[volcano.regency, volcano.province].filter(Boolean).join(" · ")}</p>
        <p className="text-sm font-bold">{activityLabels[volcano.activity_level ?? 0] || "Status aktivitas belum tersedia"}</p>
        {volcano.latitude !== null && volcano.longitude !== null && (
          <p className="font-telemetry text-xs">{formatCoords(volcano.latitude, volcano.longitude)}
            {volcano.elevation_m !== null && ` · ${volcano.elevation_m.toLocaleString("id-ID")} m`}
          </p>
        )}
        <p className="text-xs text-[var(--ink-secondary)]">
          {fetchedAt || volcano.activity_level !== null ? <>{cached ? "Salinan katalog MAGMA" : "Katalog MAGMA PVMBG"} · {formatTimestampId(fetchedAt)}</> : "Data katalog terkini belum tersedia"}
        </p>
        {error && <p role="status" className="text-xs">Pembaruan katalog belum tersedia.</p>}
        <button type="button" onClick={onRefresh} disabled={isOffline || refreshing}
          className="min-h-11 rounded border border-[var(--border-strong)] px-3 text-xs font-bold disabled:opacity-60">
          {refreshing ? "Memperbarui data…" : "Segarkan status"}
        </button>
      </div>
      <section className="space-y-2 rounded-md border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 text-xs" aria-label="Zona bahaya">
        <h3 className="text-sm font-bold">Zona bahaya</h3>
        {officialKrbZones && (
          <>
            <p>{zones.krbCached ? "Salinan peta KRB PVMBG" : "Peta KRB resmi PVMBG"} · Edisi {officialKrbZones.edition}</p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1" aria-label="Legenda KRB">
              {legend.map(({ level, label, color }) => (
                <li key={level} className="flex items-center gap-1.5">
                  <span aria-hidden="true" className="size-2.5 rounded-sm" style={{ backgroundColor: color }} />
                  {label}
                </li>
              ))}
            </ul>
          </>
        )}
        {!officialKrbZones && response && <p>Peta KRB resmi belum tersedia di aplikasi untuk {volcano.name}.</p>}
        {zones.loading ? (
          <p role="status">Memuat zona bahaya…</p>
        ) : response?.recommendation_status === "available" ? (
          <p>Batas rekomendasi MAGMA
            {response.recommendation_issued_at && ` · Laporan ${formatReportDate(response.recommendation_issued_at)}`}.
            {" "}Garis ungu putus-putus menggambarkan perkiraan radius atau sektor dari laporan.
          </p>
        ) : response?.recommendation_status === "no_boundary" ? (
          <p>Laporan MAGMA tidak mencantumkan batas radius atau sektor yang bisa dipetakan.</p>
        ) : isOffline ? (
          <p>Zona rekomendasi MAGMA perlu koneksi internet.</p>
        ) : (
          <p>Pembaruan zona rekomendasi MAGMA belum tersedia.</p>
        )}
      </section>
      <a href="https://magma.esdm.go.id/" target="_blank" rel="noreferrer"
        className="inline-flex min-h-11 items-center text-sm font-bold underline">Lihat rekomendasi MAGMA</a>
      <a href="https://magma.esdm.go.id/v1/gunung-api/peta-kawasan-rawan-bencana" target="_blank" rel="noreferrer"
        className="block py-2 text-sm font-bold underline">Cari peta KRB resmi dari PVMBG</a>
    </section>
  );
}
