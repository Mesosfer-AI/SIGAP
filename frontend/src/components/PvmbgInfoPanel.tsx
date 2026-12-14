import { useState, type KeyboardEvent } from "react";
import type { UnifiedHazardSnapshot, VisualCameraSummary } from "../types/models";
import { formatTimestampId } from "../utils/format";
import { AshPlumeIcon, HazardTriangleIcon, InfoFeedIcon, VolcanoIcon } from "./Icons";
import { VolcanoCatalogPanel, type VolcanoCatalogPanelProps } from "./VolcanoCatalogPanel";

type InfoTabId = "vona" | "landslide" | "cctv" | "antihoaks" | "catalog";

const TABS: readonly { id: InfoTabId; label: string }[] = [
  { id: "vona", label: "VONA & VEN" },
  { id: "landslide", label: "Gerakan Tanah" },
  { id: "cctv", label: "CCTV Visual" },
  { id: "antihoaks", label: "Anti-Hoaks" },
  { id: "catalog", label: "Semua Gunung" },
];

export interface PvmbgInfoPanelProps {
  snapshot: UnifiedHazardSnapshot | null;
  loading: boolean;
  error: string | null;
  isOffline: boolean;
  onRefresh: () => void;
  onOpenOfflinePacks: () => void;
  catalogPanel: Omit<VolcanoCatalogPanelProps, "isOffline">;
}

function CctvCard({
  camera,
  regionId,
  isOffline,
}: {
  camera: VisualCameraSummary;
  regionId: string;
  isOffline: boolean;
}) {
  const [imgFailed, setImgFailed] = useState(false);
  const isInactive = !camera.captured_at || !camera.image_url;

  return (
    <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 space-y-2">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="text-xs font-extrabold text-[var(--ink-primary)]">
            Pos {camera.station} · {camera.volcano_name}
          </h3>
          <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
            Sensor: {camera.sensor}
          </p>
        </div>
        <span
          className={`shrink-0 rounded-[4px] border px-2 py-0.5 text-[11px] font-bold ${
            isInactive
              ? "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-secondary)]"
              : "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
          }`}
        >
          {camera.captured_at ? camera.status_label : "Kamera tidak aktif"}
        </span>
      </div>

      {!isInactive && !isOffline && !imgFailed && camera.image_url ? (
        <div className="overflow-hidden rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
          <img
            src={`/bff/v1/cameras/${encodeURIComponent(regionId)}/${encodeURIComponent(camera.id)}?at=${encodeURIComponent(camera.captured_at ?? "")}`}
            alt={`Tangkapan CCTV visual ${camera.station} (${camera.volcano_name})`}
            width={640}
            height={360}
            loading="lazy"
            onError={() => setImgFailed(true)}
            className="aspect-video w-full object-cover"
          />
        </div>
      ) : (
        <div className="flex aspect-video w-full flex-col items-center justify-center rounded-[4px] border border-dashed border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3 text-center text-xs text-[var(--ink-secondary)]">
          <p className="font-bold text-[var(--ink-primary)]">
            {isInactive
              ? "Kamera tidak aktif"
              : isOffline
                ? "Pratinjau gambar CCTV memerlukan koneksi online"
                : "Gambar CCTV tidak dapat dimuat saat ini"}
          </p>
          <p className="mt-1 font-telemetry text-[11px]">
            Tangkapan terakhir: {camera.captured_at ? formatTimestampId(camera.captured_at) : "Tidak tersedia"}
          </p>
        </div>
      )}
    </article>
  );
}

export function PvmbgInfoPanel({
  snapshot,
  loading,
  error,
  isOffline,
  onRefresh,
  onOpenOfflinePacks,
  catalogPanel,
}: PvmbgInfoPanelProps) {
  const [activeTab, setActiveTab] = useState<InfoTabId>("vona");

  const handleTabKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    if (event.key === "ArrowRight") {
      event.preventDefault();
      setActiveTab(TABS[(index + 1) % TABS.length].id);
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      setActiveTab(TABS[(index - 1 + TABS.length) % TABS.length].id);
    }
  };

  const features = snapshot?.hazard_polygons.features ?? [];
  const vonaFeatures = features.filter(
    (f) => f.properties?.hazard_type === "VONA_ASH_PLUME",
  );
  const activeLandslides = features.filter(
    (f) =>
      f.properties?.hazard_type === "GROUND_MOVEMENT" &&
      f.properties?.routing_action === "HARD_BLOCK",
  );
  const relocationInfos = features.filter(
    (f) =>
      f.properties?.hazard_type === "GROUND_MOVEMENT_RELOCATION_INFO" ||
      f.properties?.routing_action === "INFO_ONLY",
  );
  const cameras = snapshot?.advisories_and_press.visual_cameras ?? [];
  const pressReleases = snapshot?.advisories_and_press.press_releases ?? [];

  return (
    <section aria-label="Informasi Resmi PVMBG dan Anti-Hoaks" className="space-y-4 p-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h2 className="text-sm font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
            Info Resmi PVMBG & Anti-Hoaks
          </h2>
          {activeTab !== "catalog" && <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
            {isOffline ? "Cache Offline · " : "Snapshot MAGMA · "}
            {formatTimestampId(snapshot?.generated_at)}
          </p>}
        </div>

        {activeTab !== "catalog" && <button
          type="button"
          onClick={onRefresh}
          disabled={isOffline || loading}
          className="inline-flex min-h-[44px] shrink-0 items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] disabled:opacity-55"
        >
          {loading ? "Memuat..." : "Muat Ulang"}
        </button>}
      </div>

      <div
        role="tablist"
        aria-label="Kategori informasi resmi PVMBG"
        className="grid grid-cols-2 gap-2.5 sm:grid-cols-5"
      >
        {TABS.map((tab, idx) => {
          const selected = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              id={`tab-${tab.id}`}
              type="button"
              role="tab"
              aria-selected={selected}
              aria-controls={`panel-${tab.id}`}
              onClick={() => setActiveTab(tab.id)}
              onKeyDown={(e) => handleTabKeyDown(e, idx)}
              className={`min-h-[44px] rounded-[4px] border px-3 py-2 text-xs font-extrabold ${
                selected
                  ? "border-[var(--border-strong)] bg-[var(--ink-primary)] text-[var(--bg-surface)]"
                  : "border-[var(--border-subtle)] bg-[var(--bg-surface)] text-[var(--ink-primary)] hover:border-[var(--border-strong)]"
              }`}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      {activeTab === "catalog" && <VolcanoCatalogPanel {...catalogPanel} isOffline={isOffline} />}

      {activeTab !== "catalog" && loading && !snapshot && (
        <div className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-4 text-xs text-[var(--ink-secondary)]">
          Memuat informasi resmi MAGMA Indonesia (PVMBG)...
        </div>
      )}

      {activeTab !== "catalog" && error && !snapshot && (
        <div role="alert" className="hazard-tier-hard rounded-[6px] p-4 text-xs space-y-2.5">
          <p className="font-extrabold">Gagal memuat data PVMBG</p>
          <p>{error}</p>
          <div className="flex flex-wrap gap-2.5 pt-1">
            {!isOffline && (
              <button
                type="button"
                onClick={onRefresh}
                className="inline-flex min-h-[44px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3.5 font-bold"
              >
                Coba Lagi
              </button>
            )}
            <button
              type="button"
              onClick={onOpenOfflinePacks}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-current bg-[var(--bg-surface)] px-3.5 font-bold text-[var(--ink-primary)]"
            >
              Buka Paket Offline
            </button>
          </div>
        </div>
      )}

      {activeTab !== "catalog" && !loading && !error && !snapshot && (
        <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 text-xs space-y-2.5">
          <p className="font-extrabold text-[var(--ink-primary)]">
            Belum Ada Snapshot Resmi PVMBG Tersimpan
          </p>
          <p className="text-[var(--ink-secondary)] leading-relaxed">
            {isOffline
              ? "Perangkat sedang dalam mode offline dan snapshot MAGMA untuk kawasan ini belum tersimpan di IndexedDB."
              : "Data snapshot PVMBG untuk kawasan ini belum tersedia. Muat ulang data atau unduh paket wilayah offline."}
          </p>
          <div className="flex flex-wrap gap-2.5 pt-1">
            {!isOffline && (
              <button
                type="button"
                onClick={onRefresh}
                className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 font-bold text-[var(--ink-primary)]"
              >
                Muat Ulang Data PVMBG
              </button>
            )}
            <button
              type="button"
              onClick={onOpenOfflinePacks}
              className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 font-bold text-[var(--ink-primary)]"
            >
              Kelola Paket Offline
            </button>
          </div>
        </div>
      )}

      {snapshot && activeTab === "vona" && (
        <div
          id="panel-vona"
          role="tabpanel"
          aria-labelledby="tab-vona"
          className="space-y-3"
        >
          <article className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3">
            <div className="flex items-center gap-2">
              <VolcanoIcon size={18} className="shrink-0 text-[var(--danger)]" />
              <div>
                <h3 className="text-sm font-extrabold text-[var(--ink-primary)]">
                  G. {snapshot.volcano_summary.name.replace(/^G\.\s*/i, "")} (
                  {snapshot.volcano_summary.ga_code})
                </h3>
                <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                  No. VAR Terakhir:{" "}
                  {snapshot.volcano_summary.last_var_noticenumber || "Tidak tercatat"}
                </p>
              </div>
            </div>

            <div className="flex flex-wrap gap-2">
              <span className="rounded-[4px] border border-[var(--danger)] bg-[var(--danger-bg)] px-2.5 py-1 text-xs font-extrabold text-[var(--danger)]">
                {snapshot.volcano_summary.status_label}
              </span>
              <span className="rounded-[4px] border border-[var(--caution)] bg-[var(--caution-bg)] px-2.5 py-1 font-telemetry text-xs font-extrabold text-[var(--caution)]">
                VONA: {snapshot.volcano_summary.vona_color || "TIDAK AKTIF"}
              </span>
            </div>

            <div>
              <h4 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-secondary)]">
                Rekomendasi Resmi PVMBG
              </h4>
              {snapshot.volcano_summary.official_recommendations.length > 0 ? (
                <ul className="mt-1.5 list-disc space-y-1 pl-4 text-xs text-[var(--ink-primary)]">
                  {snapshot.volcano_summary.official_recommendations.map((rec, i) => (
                    <li key={i}>{rec}</li>
                  ))}
                </ul>
              ) : (
                <p className="mt-1 text-xs text-[var(--ink-secondary)]">
                  Belum ada rekomendasi tertulis tambahan pada snapshot saat ini.
                </p>
              )}
            </div>
          </article>

          <div className="space-y-2">
            <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
              Sebaran Abu Vulkanik VONA ({vonaFeatures.length})
            </h3>
            {vonaFeatures.length === 0 ? (
              <p className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--ink-secondary)]">
                Tidak ada poligon sebaran abu VONA aktif untuk kawasan ini pada snapshot terakhir.
              </p>
            ) : (
              vonaFeatures.map((feature, index) => {
                const props = feature.properties ?? {};
                return (
                  <article
                    key={String(feature.id ?? index)}
                    className="hazard-tier-soft rounded-[6px] p-4 text-xs space-y-2"
                  >
                    <div className="flex items-center gap-1.5 font-extrabold">
                      <AshPlumeIcon size={16} className="shrink-0" />
                      <h4>{props.title || "Zona Sebaran Abu Vulkanik VONA"}</h4>
                    </div>
                    <dl className="grid grid-cols-2 gap-1.5 font-telemetry text-[11px]">
                      <div>
                        <dt className="opacity-80">Arah Sebaran</dt>
                        <dd className="font-bold">{props.ash_direction || "Tidak tercatat"}</dd>
                      </div>
                      <div>
                        <dt className="opacity-80">Jangkauan</dt>
                        <dd className="font-bold">
                          {typeof props.reach_km === "number" ? `${props.reach_km} km` : "-"}
                        </dd>
                      </div>
                      <div>
                        <dt className="opacity-80">Tinggi di Atas Puncak</dt>
                        <dd className="font-bold">
                          {typeof props.ash_height_above_summit_m === "number"
                            ? `${Math.round(props.ash_height_above_summit_m)} m`
                            : "-"}
                        </dd>
                      </div>
                      <div>
                        <dt className="opacity-80">Ketinggian (mdpl / ASL)</dt>
                        <dd className="font-bold">
                          {typeof props.ash_height_asl_m === "number"
                            ? `${Math.round(props.ash_height_asl_m)} mdpl`
                            : "-"}
                        </dd>
                      </div>
                    </dl>
                  </article>
                );
              })
            )}
          </div>
        </div>
      )}

      {snapshot && activeTab === "landslide" && (
        <div
          id="panel-landslide"
          role="tabpanel"
          aria-labelledby="tab-landslide"
          className="space-y-3"
        >
          <div className="space-y-2">
            <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--danger)]">
              Kejadian Gerakan Tanah Aktif · HARD_BLOCK ({activeLandslides.length})
            </h3>
            {activeLandslides.length === 0 ? (
              <p className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--ink-secondary)]">
                Tidak ada kejadian longsor aktif (HARD_BLOCK) yang tercatat pada kawasan ini.
              </p>
            ) : (
              activeLandslides.map((feature, index) => (
                <article
                  key={String(feature.id ?? index)}
                  className="hazard-tier-hard rounded-[6px] p-3 text-xs space-y-1"
                >
                  <div className="flex items-center gap-1.5 font-extrabold">
                    <HazardTriangleIcon size={15} className="shrink-0" />
                    <h4>{feature.properties?.title || "Kejadian Gerakan Tanah Aktif"}</h4>
                  </div>
                  <p className="font-telemetry text-[11px]">
                    Radius blokir:{" "}
                    {typeof feature.properties?.buffer_radius_m === "number"
                      ? `${Math.round(feature.properties.buffer_radius_m)} m`
                      : "Zona poligon aktif"}
                  </p>
                </article>
              ))
            )}
          </div>

          <div className="space-y-2">
            <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
              Info Survei Relokasi · INFO_ONLY ({relocationInfos.length})
            </h3>
            <p className="text-[11px] text-[var(--ink-secondary)]">
              Titik lokasi layak relokasi bersifat informatif dan tidak memblokir jalur evakuasi.
            </p>
            {relocationInfos.length === 0 ? (
              <p className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--ink-secondary)]">
                Belum ada catatan survei relokasi pada snapshot wilayah ini.
              </p>
            ) : (
              relocationInfos.map((feature, index) => (
                <article
                  key={String(feature.id ?? index)}
                  className="hazard-tier-info rounded-[6px] p-3 text-xs space-y-1"
                >
                  <h4 className="font-extrabold text-[var(--ink-primary)]">
                    {feature.properties?.title || "Informasi Survei Relokasi PVMBG"}
                  </h4>
                  <p className="text-[11px] text-[var(--ink-secondary)]">
                    Status routing: INFO_ONLY (tidak memblokir ruas jalan)
                  </p>
                </article>
              ))
            )}
          </div>
        </div>
      )}

      {snapshot && activeTab === "cctv" && (
        <div
          id="panel-cctv"
          role="tabpanel"
          aria-labelledby="tab-cctv"
          className="space-y-2.5"
        >
          {cameras.length === 0 ? (
            <p className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--ink-secondary)]">
              Belum ada feed kamera pengamatan visual PVMBG pada snapshot wilayah ini.
            </p>
          ) : (
            cameras.map((cam) => (
              <CctvCard
                key={`${cam.id}-${cam.image_url ?? "none"}`}
                camera={cam}
                regionId={snapshot.region_id}
                isOffline={isOffline}
              />
            ))
          )}
        </div>
      )}

      {snapshot && activeTab === "antihoaks" && (
        <div
          id="panel-antihoaks"
          role="tabpanel"
          aria-labelledby="tab-antihoaks"
          className="space-y-2.5"
        >
          {pressReleases.length === 0 ? (
            <p className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--ink-secondary)]">
              Belum ada rilis pers resmi PVMBG terbaru pada snapshot wilayah ini.
            </p>
          ) : (
            pressReleases.map((item) => (
              <article
                key={item.id}
                className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-2.5"
              >
                <div className="flex items-start gap-2">
                  <InfoFeedIcon size={16} className="mt-0.5 shrink-0 text-[var(--ink-secondary)]" />
                  <div className="min-w-0">
                    <h3 className="text-xs font-extrabold leading-snug text-[var(--ink-primary)]">
                      {item.title}
                    </h3>
                    <p className="mt-0.5 font-telemetry text-[11px] text-[var(--ink-secondary)]">
                      {[item.letter_number, item.date].filter(Boolean).join(" · ") ||
                        "Rilis Resmi PVMBG"}
                    </p>
                  </div>
                </div>

                {item.sanitized_summary && (
                  <p className="text-xs leading-relaxed text-[var(--ink-primary)]">
                    {item.sanitized_summary}
                  </p>
                )}

                {item.detail_url && (
                  <a
                    href={item.detail_url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="mt-1 inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] underline"
                  >
                    Baca Sumber Resmi PVMBG
                  </a>
                )}
              </article>
            ))
          )}
        </div>
      )}
    </section>
  );
}
