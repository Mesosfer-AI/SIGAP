import { useEffect, useState } from "react";
import { fetchCities, fetchProvinces } from "../api/bffClient";
import type { OfflinePackStatus } from "../db/database";
import type { AreaItem, RegionDefinition } from "../types/models";
import { formatBytes, formatTimestampId } from "../utils/format";
import { CheckCircleIcon, DownloadPackIcon } from "./Icons";

export interface PackDownloadProgress {
  regionId: string;
  stage: string;
  loadedBytes: number;
  totalBytes: number | null;
  percent: number;
}

export interface OfflinePackPanelProps {
  regions: RegionDefinition[];
  selectedRegionId: string;
  packStatuses: Record<string, OfflinePackStatus>;
  downloadProgress: PackDownloadProgress | null;
  packError: string | null;
  isOffline: boolean;
  onDownloadPack: (region: RegionDefinition) => void;
  onRefreshSnapshotOnly: (regionId: string) => void;
  onDeletePack: (regionId: string) => void;
  onSelectRegion: (regionId: string) => void;
}

interface StorageInfo {
  supported: boolean;
  usage: number | null;
  quota: number | null;
  persisted: boolean | null;
}

export function OfflinePackPanel({
  regions,
  selectedRegionId,
  packStatuses,
  downloadProgress,
  packError,
  isOffline,
  onDownloadPack,
  onRefreshSnapshotOnly,
  onDeletePack,
  onSelectRegion,
}: OfflinePackPanelProps) {
  const [storageInfo, setStorageInfo] = useState<StorageInfo>({
    supported: false,
    usage: null,
    quota: null,
    persisted: null,
  });

  const [provinces, setProvinces] = useState<AreaItem[]>([]);
  const [cities, setCities] = useState<AreaItem[]>([]);
  const [selectedProvinceId, setSelectedProvinceId] = useState("");
  const [selectedCityId, setSelectedCityId] = useState("");
  const [areasLoading, setAreasLoading] = useState(false);
  const [areasError, setAreasError] = useState<string | null>(null);

  const readStorageEstimate = async () => {
    if (typeof navigator === "undefined" || !navigator.storage) {
      setStorageInfo({ supported: false, usage: null, quota: null, persisted: null });
      return;
    }
    try {
      const estimate = navigator.storage.estimate
        ? await navigator.storage.estimate()
        : null;
      const persisted = navigator.storage.persisted
        ? await navigator.storage.persisted()
        : null;
      setStorageInfo({
        supported: Boolean(estimate),
        usage: typeof estimate?.usage === "number" ? estimate.usage : null,
        quota: typeof estimate?.quota === "number" ? estimate.quota : null,
        persisted,
      });
    } catch {
      setStorageInfo({ supported: false, usage: null, quota: null, persisted: null });
    }
  };

  useEffect(() => {
    void readStorageEstimate();
  }, [packStatuses]);

  useEffect(() => {
    if (isOffline) {
      setAreasError(null);
      return;
    }
    let cancelled = false;
    setAreasLoading(true);
    setAreasError(null);
    fetchProvinces()
      .then((list) => {
        if (!cancelled) {
          setProvinces(list);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setAreasError(
            err instanceof Error ? err.message : "Gagal memuat daftar provinsi.",
          );
        }
      })
      .finally(() => {
        if (!cancelled) {
          setAreasLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [isOffline]);

  useEffect(() => {
    if (!selectedProvinceId || isOffline) {
      setCities([]);
      setSelectedCityId("");
      return;
    }
    let cancelled = false;
    setAreasLoading(true);
    fetchCities(selectedProvinceId)
      .then((list) => {
        if (!cancelled) {
          setCities(list);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setAreasError(
            err instanceof Error ? err.message : "Gagal memuat daftar kabupaten/kota.",
          );
        }
      })
      .finally(() => {
        if (!cancelled) {
          setAreasLoading(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [selectedProvinceId, isOffline]);

  const handleRequestPersist = async () => {
    if (typeof navigator === "undefined" || !navigator.storage?.persist) {
      return;
    }
    try {
      await navigator.storage.persist();
      await readStorageEstimate();
    } catch {
      // Browser may deny persistence silently.
    }
  };

  const selectedProvinceName =
    provinces.find((p) => p.id === selectedProvinceId)?.name ?? "";
  const selectedCityName = cities.find((c) => c.id === selectedCityId)?.name ?? "";

  const filteredRegions = regions.filter((region) => {
    const query = `${selectedProvinceName} ${selectedCityName}`.toLowerCase().trim();
    if (!query) {
      return true;
    }
    if (query.includes("yogyakarta") || query.includes("jawa tengah") || query.includes("sleman") || query.includes("magelang") || query.includes("boyolali") || query.includes("klaten")) {
      return region.region_id === "merapi";
    }
    if (query.includes("jawa timur") || query.includes("lumajang") || query.includes("malang")) {
      return region.region_id === "semeru";
    }
    return false;
  });

  return (
    <section aria-label="Pengelola Paket Peta dan Routing Offline" className="space-y-4 p-4">
      <div>
        <h2 className="text-sm font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
          Paket Wilayah Offline (IndexedDB)
        </h2>
        <p className="mt-1 text-xs text-[var(--ink-secondary)]">
          Unduh peta vektor PMTiles, graf jalan OSM, dan snapshot MAGMA agar
          evakuasi berjalan penuh saat Airplane Mode.
        </p>
      </div>

      <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
            Penyimpanan Perangkat
          </h3>
          <span
            className={`rounded-[4px] border px-2 py-0.5 text-[11px] font-bold ${
              storageInfo.persisted
                ? "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
                : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-secondary)]"
            }`}
          >
            Persistent Storage: {storageInfo.persisted ? "Aktif" : "Belum Aktif"}
          </span>
        </div>

        <p className="font-telemetry text-xs text-[var(--ink-secondary)]">
          {storageInfo.supported && storageInfo.usage !== null && storageInfo.quota !== null
            ? `Terpakai ${formatBytes(storageInfo.usage)} dari kuota ${formatBytes(storageInfo.quota)}`
            : "Estimasi penyimpanan tidak tersedia di browser ini"}
        </p>

        {storageInfo.persisted === false &&
          typeof navigator !== "undefined" &&
          Boolean(navigator.storage?.persist) && (
            <button
              type="button"
              onClick={handleRequestPersist}
              className="mt-1 inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)]"
            >
              Minta Penyimpanan Persisten
            </button>
          )}
      </div>

      <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3">
        <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
          Filter Wilayah Administratif
        </h3>

        {isOffline ? (
          <p className="rounded-[4px] bg-[var(--caution-bg)] p-3 text-xs font-semibold text-[var(--caution)]">
            Filter provinsi/kabupaten memerlukan koneksi online. Kedua paket pilot Merapi dan
            Semeru tetap ditampilkan di bawah ini.
          </p>
        ) : (
          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            <div>
              <label
                htmlFor="filter-province"
                className="mb-1 block text-[11px] font-bold text-[var(--ink-secondary)]"
              >
                Provinsi
              </label>
              <div className="relative flex items-center">
                <select
                  id="filter-province"
                  value={selectedProvinceId}
                  onChange={(e) => {
                    setSelectedProvinceId(e.target.value);
                    setSelectedCityId("");
                  }}
                  disabled={areasLoading && provinces.length === 0}
                  className="min-h-[44px] w-full appearance-none rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] pl-3 pr-9 text-xs font-semibold text-[var(--ink-primary)] disabled:opacity-60"
                >
                  <option value="">Semua Provinsi Pilot</option>
                  {provinces.map((prov) => (
                    <option key={prov.id} value={prov.id}>
                      {prov.name}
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
                  className={`pointer-events-none absolute right-3 text-[var(--ink-primary)] ${
                    areasLoading && provinces.length === 0 ? "opacity-60" : ""
                  }`}
                >
                  <path d="M6 9L12 15L18 9" />
                </svg>
              </div>
            </div>

            <div>
              <label
                htmlFor="filter-city"
                className="mb-1 block text-[11px] font-bold text-[var(--ink-secondary)]"
              >
                Kabupaten / Kota
              </label>
              <div className="relative flex items-center">
                <select
                  id="filter-city"
                  value={selectedCityId}
                  onChange={(e) => setSelectedCityId(e.target.value)}
                  disabled={!selectedProvinceId || cities.length === 0}
                  className="min-h-[44px] w-full appearance-none rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] pl-3 pr-9 text-xs font-semibold text-[var(--ink-primary)] disabled:opacity-60"
                >
                  <option value="">Semua Kab / Kota</option>
                  {cities.map((city) => (
                    <option key={city.id} value={city.id}>
                      {city.name}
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
                  className={`pointer-events-none absolute right-3 text-[var(--ink-primary)] ${
                    !selectedProvinceId || cities.length === 0 ? "opacity-60" : ""
                  }`}
                >
                  <path d="M6 9L12 15L18 9" />
                </svg>
              </div>
            </div>
          </div>
        )}

        {areasError && (
          <p role="alert" className="text-xs font-semibold text-[var(--danger)]">
            {areasError}
          </p>
        )}
      </div>

      {packError && (
        <div role="alert" className="hazard-tier-hard rounded-[6px] p-3 text-xs">
          <p className="font-extrabold">Gagal memproses paket offline</p>
          <p className="mt-1">{packError}</p>
        </div>
      )}

      {filteredRegions.length === 0 ? (
        <div className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs text-[var(--ink-secondary)]">
          Belum ada paket pilot untuk wilayah terpilih. Ubah filter ke Semua Provinsi Pilot untuk
          melihat paket G. Merapi dan G. Semeru.
        </div>
      ) : (
        <div className="space-y-3">
          {filteredRegions.map((region) => {
            const status = packStatuses[region.region_id];
            const isDownloading = downloadProgress?.regionId === region.region_id;
            const isActiveRegion = region.region_id === selectedRegionId;
            const tileBytes = status?.hasVectorTiles ? status.vectorTilesBytes : region.pmtiles_bytes;
            const graphBytes = status?.pack?.graph_bytes ?? region.graph_bytes;
            const totalBytes = tileBytes > 0 && graphBytes > 0 ? tileBytes + graphBytes : 0;

            return (
              <article
                key={region.region_id}
                className={`rounded-[6px] border bg-[var(--bg-surface)] p-4 space-y-3 ${
                  isActiveRegion
                    ? "border-2 border-[var(--border-strong)]"
                    : "border-[var(--border-subtle)]"
                }`}
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <h3 className="text-sm font-extrabold text-[var(--ink-primary)]">
                      {region.name}
                    </h3>
                    <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                      Kode {region.volcano_code} · Versi {region.version}
                    </p>
                  </div>

                  {status?.installed && !status.hasRegionRoadGraph ? (
                    <span className="shrink-0 rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-2 py-1 text-[11px] font-bold text-[var(--caution)]">
                      Perlu Unduh Ulang
                    </span>
                  ) : status?.installed && status.hasVectorTiles ? (
                    <span className="inline-flex shrink-0 items-center gap-1 rounded-[4px] border border-[var(--safe)] bg-[var(--safe-bg)] px-2 py-1 text-[11px] font-extrabold text-[var(--safe)]">
                      <CheckCircleIcon size={13} />
                      {status.pack?.official_krb_zones ? "SIAP OFFLINE" : "PETA OFFLINE"}
                    </span>
                  ) : (
                    <span className="shrink-0 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 py-1 text-[11px] font-bold text-[var(--ink-secondary)]">
                      Belum Diunduh
                    </span>
                  )}
                </div>

                <dl className="grid grid-cols-2 gap-2 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-3 text-[11px]">
                  <div>
                    <dt className="text-[var(--ink-secondary)]">Peta Vektor PMTiles</dt>
                    <dd className="font-telemetry font-bold text-[var(--ink-primary)]">
                      {tileBytes > 0 ? formatBytes(tileBytes) : "Belum tersedia"}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[var(--ink-secondary)]">Graf Jalan OSM</dt>
                    <dd className="font-telemetry font-bold text-[var(--ink-primary)]">
                      {graphBytes > 0 ? formatBytes(graphBytes) : "Belum tersedia"}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-[var(--ink-secondary)]">Ukuran Paket</dt>
                    <dd className="font-telemetry font-bold text-[var(--ink-primary)]">
                      {totalBytes > 0 ? formatBytes(totalBytes) : "Belum tersedia"}
                    </dd>
                  </div>
                </dl>

                {status?.installed && (
                  <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                    Diunduh: {formatTimestampId(status.pack?.downloaded_at)} · Snapshot:{" "}
                    {formatTimestampId(status.snapshotGeneratedAt)}
                  </p>
                )}
                {status?.installed && (
                  <p className="text-xs text-[var(--ink-secondary)]">
                    {status.pack?.official_krb_zones
                      ? `Zonasi KRB PVMBG ${status.pack.official_krb_zones.edition} tersimpan`
                      : "Zonasi KRB PVMBG belum tersimpan"}
                  </p>
                )}

                {isDownloading && downloadProgress && (
                  <div className="space-y-1.5">
                    <div className="flex flex-wrap items-center justify-between gap-1 text-[11px] font-bold text-[var(--ink-primary)]">
                      <span>{downloadProgress.stage}</span>
                      <span className="font-telemetry">
                        {downloadProgress.percent}% (
                        {formatBytes(downloadProgress.loadedBytes)}
                        {downloadProgress.totalBytes
                          ? ` / ${formatBytes(downloadProgress.totalBytes)}`
                          : ""}
                        )
                      </span>
                    </div>
                    <div
                      role="progressbar"
                      aria-label={`Progres unduh paket ${region.name}`}
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={downloadProgress.percent}
                      className="h-2.5 w-full overflow-hidden rounded-[2px] border border-[var(--border-strong)] bg-[var(--bg-elevated)]"
                    >
                      <div
                        className="h-full bg-[var(--safe)] transition-all duration-150"
                        style={{ width: `${downloadProgress.percent}%` }}
                      />
                    </div>
                  </div>
                )}

                <div className="flex flex-wrap gap-2.5 pt-1">
                  <button
                    type="button"
                    disabled={isOffline || Boolean(downloadProgress)}
                    onClick={() => onDownloadPack(region)}
                    className="inline-flex min-h-[44px] flex-1 items-center justify-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--cta-safe)] px-4 text-xs font-extrabold text-[var(--cta-ink)] disabled:opacity-55"
                  >
                    <DownloadPackIcon size={15} />
                    <span>
                      {isDownloading
                        ? "Mengunduh..."
                        : status?.installed
                          ? "Unduh Ulang Paket"
                          : "Unduh Paket Offline"}
                    </span>
                  </button>

                  {status?.installed && (
                    <>
                      <button
                        type="button"
                        disabled={isOffline || Boolean(downloadProgress)}
                        onClick={() => onRefreshSnapshotOnly(region.region_id)}
                        className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] disabled:opacity-55"
                      >
                        Perbarui Snapshot
                      </button>

                      <button
                        type="button"
                        disabled={Boolean(downloadProgress)}
                        onClick={() => onDeletePack(region.region_id)}
                        className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--danger)] bg-[var(--danger-bg)] px-3.5 text-xs font-bold text-[var(--danger)] disabled:opacity-55"
                      >
                        Hapus Paket
                      </button>
                    </>
                  )}

                  {!isActiveRegion && (
                    <button
                      type="button"
                      onClick={() => onSelectRegion(region.region_id)}
                      className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 text-xs font-bold text-[var(--ink-primary)]"
                    >
                      Pilih Wilayah
                    </button>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
}
