import {
  db,
  getCachedSnapshot,
  saveSnapshotCache,
  upsertOutboxReport,
} from "../db/database";
import {
  circlePolygon,
  haversineDistanceM,
  isInIndonesiaBbox,
  pointBufferPolygon,
  pointInPolygon,
  sectorWedgePolygon,
} from "../routing/geometry";
import type {
  AreaItem,
  CreateReportRequest,
  CreateReportResponse,
  GeoJsonFeature,
  HealthResponse,
  LocationCheckResponse,
  OfficialKrbZones,
  OutboxReport,
  Position,
  RegionDefinition,
  RegionPackManifest,
  ShelterItem,
  SimulationScenario,
  UnifiedHazardSnapshot,
  VolunteerReport,
} from "../types/models";

export class OfflineModeError extends Error {
  readonly code = "OFFLINE_MODE";

  constructor(message = "Perangkat sedang dalam mode offline. Menggunakan data lokal.") {
    super(message);
    this.name = "OfflineModeError";
  }
}

export class BffHttpError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, message: string, code = "HTTP_ERROR") {
    super(message);
    this.name = "BffHttpError";
    this.status = status;
    this.code = code;
  }
}

let forcedOffline = false;

export function setForcedOffline(enabled: boolean): void {
  forcedOffline = enabled;
}

export function getForcedOffline(): boolean {
  return forcedOffline;
}

export function isEffectivelyOffline(): boolean {
  if (forcedOffline) {
    return true;
  }
  if (typeof navigator !== "undefined" && navigator.onLine === false) {
    return true;
  }
  return false;
}

function getBffBaseUrl(): string {
  const env = (import.meta as { env?: Record<string, string | undefined> }).env;
  const raw = env?.VITE_BFF_BASE_URL ?? "";
  return raw.endsWith("/") ? raw.slice(0, -1) : raw;
}

function buildUrl(path: string): string {
  if (/^https?:\/\//i.test(path)) {
    return path;
  }
  const normalized = path.startsWith("/") ? path : `/${path}`;
  return `${getBffBaseUrl()}${normalized}`;
}

export async function fetchJsonWithTimeout<T>(
  path: string,
  init: RequestInit = {},
  timeoutMs = 3500,
): Promise<T> {
  if (isEffectivelyOffline()) {
    throw new OfflineModeError();
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const externalSignal = init.signal;
  const onExternalAbort = () => controller.abort();
  if (externalSignal) {
    if (externalSignal.aborted) {
      clearTimeout(timer);
      controller.abort();
    } else {
      externalSignal.addEventListener("abort", onExternalAbort, { once: true });
    }
  }

  try {
    const response = await fetch(buildUrl(path), {
      ...init,
      signal: controller.signal,
      headers: {
        Accept: "application/json",
        ...(init.headers ?? {}),
      },
    });

    if (!response.ok) {
      let detail = `Permintaan BFF gagal (HTTP ${response.status}).`;
      let code = "HTTP_ERROR";
      try {
        const body = (await response.json()) as {
          message?: string;
          error?: string;
          code?: string;
        };
        if (typeof body.message === "string" && body.message.trim().length > 0) {
          detail = body.message;
        } else if (typeof body.error === "string" && body.error.trim().length > 0) {
          detail = body.error;
        }
        if (typeof body.code === "string") {
          code = body.code;
        }
      } catch {
        // Keep generic HTTP error message when response body is not JSON.
      }
      throw new BffHttpError(response.status, detail, code);
    }

    return (await response.json()) as T;
  } catch (err) {
    if (err instanceof OfflineModeError || err instanceof BffHttpError) {
      throw err;
    }
    if (err instanceof DOMException && err.name === "AbortError") {
      throw new OfflineModeError("Koneksi ke server BFF melebihi batas waktu.");
    }
    throw new OfflineModeError(
      err instanceof Error
        ? `Gagal terhubung ke server BFF: ${err.message}`
        : "Gagal terhubung ke server BFF.",
    );
  } finally {
    clearTimeout(timer);
    if (externalSignal) {
      externalSignal.removeEventListener("abort", onExternalAbort);
    }
  }
}

export const FALLBACK_REGIONS: readonly RegionDefinition[] = [
  {
    region_id: "merapi",
    name: "Kawasan G. Merapi (Sleman - Magelang - Boyolali - Klaten)",
    volcano_code: "MER",
    smithsonian_id: 263250,
    center_lat: -7.542,
    center_lng: 110.446,
    bbox: [110.1, -7.85, 110.75, -7.25],
    version: "2026.12.1",
    pmtiles_bytes: 24_500_000,
    graph_bytes: 3_800_000,
    shelters_count: 15,
  },
  {
    region_id: "semeru",
    name: "Kawasan G. Semeru (Lumajang - Malang)",
    volcano_code: "SMR",
    smithsonian_id: 263300,
    center_lat: -8.108,
    center_lng: 112.92,
    bbox: [112.6, -8.45, 113.3, -7.8],
    version: "2026.12.1",
    pmtiles_bytes: 22_400_000,
    graph_bytes: 3_400_000,
    shelters_count: 15,
  },
];

export function getFallbackSimulations(regionId: string): SimulationScenario[] {
  const id = regionId.trim().toLowerCase() === "semeru" ? "semeru" : "merapi";
  const isMerapi = id === "merapi";
  const centerLat = isMerapi ? -7.542 : -8.108;
  const centerLng = isMerapi ? 110.446 : 112.92;
  const volcanoCode = isMerapi ? "MER" : "SMR";

  const sectorBearing = isMerapi ? 210.0 : 135.0;
  const sectorHalfAngle = isMerapi ? 25.0 : 20.0;
  const sectorRadiusKm = isMerapi ? 8.0 : 15.0;
  const sectorLabel = isMerapi
    ? "Selatan-Barat Daya (Kali Boyong - Bebeng)"
    : "Tenggara (Besuk Kobokan)";

  const ashBearing = isMerapi ? 180.0 : 150.0;
  const ashRadiusKm = isMerapi ? 16.0 : 18.0;
  const ashDir = isMerapi ? "south" : "south-southeast";
  const ashSummitM = isMerapi ? 2000.0 : 2500.0;
  const ashAslM = isMerapi ? 4930.0 : 6176.0;

  const bridgeLat = isMerapi ? -7.624 : -8.21;
  const bridgeLng = isMerapi ? 110.427 : 113.005;
  const bridgeName = isMerapi
    ? "Jembatan Kali Kuning (Jl. Kaliurang KM 18)"
    : "Jembatan Gladak Perak (Jalur Lintas Selatan)";

  return [
    {
      scenario_id: `${id}-eruption-lv4`,
      region_id: id,
      title: "Erupsi Level IV & Perluasan Aliran Lahar",
      description: `Menyimulasikan kenaikan status ke Level IV (Awas) dengan perluasan radius eksklusi puncak 5 km dan koridor lahar sektor ${sectorLabel}.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-eruption-radius-5km`,
            geometry: circlePolygon(centerLat, centerLng, 5.0, 32),
            properties: {
              hazard_type: "VOLCANO_EXCLUSION_RADIUS",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Level IV: Radius Eksklusi 5 km (${volcanoCode})`,
              radius_km: 5.0,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
          {
            type: "Feature",
            id: `sim-${id}-eruption-lahar-sector`,
            geometry: sectorWedgePolygon(
              centerLat,
              centerLng,
              sectorBearing,
              sectorHalfAngle,
              sectorRadiusKm,
              16,
            ),
            properties: {
              hazard_type: "VOLCANO_SECTOR_HAZARD",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Aliran Lahar & Awan Panas Sektor ${sectorLabel}`,
              sector_label: sectorLabel,
              bearing_deg: sectorBearing,
              half_angle_deg: sectorHalfAngle,
              radius_km: sectorRadiusKm,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
    {
      scenario_id: `${id}-vona-red-shift`,
      region_id: id,
      title: "Pergeseran Sebaran Abu Vulkanik VONA RED",
      description: `Menyimulasikan kolom abu VONA RED mengarah ke ${ashDir} melintasi koridor evakuasi utama dengan penalti rute 5x.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-vona-red-plume`,
            geometry: sectorWedgePolygon(
              centerLat,
              centerLng,
              ashBearing,
              30.0,
              ashRadiusKm,
              16,
            ),
            properties: {
              hazard_type: "VONA_ASH_PLUME",
              routing_action: "SOFT_PENALTY",
              penalty_multiplier: 5.0,
              severity: "HIGH",
              vona_color: "RED",
              title: `Simulasi VONA RED: Sebaran Abu Vulkanik ke Arah ${ashDir}`,
              ash_direction: ashDir,
              ash_height_above_summit_m: ashSummitM,
              ash_height_asl_m: ashAslM,
              bearing_deg: ashBearing,
              reach_km: ashRadiusKm,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
    {
      scenario_id: `${id}-bridge-landslide`,
      region_id: id,
      title: `Longsor Memutus ${bridgeName}`,
      description: `Menyimulasikan longsor aktif beradius 400 m yang memblokir total akses ${bridgeName} dan memicu pengalihan jalur otomatis.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-bridge-landslide-400m`,
            geometry: pointBufferPolygon(bridgeLat, bridgeLng, 400.0, 24),
            properties: {
              hazard_type: "GROUND_MOVEMENT",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Longsor Memutus ${bridgeName}`,
              buffer_radius_m: 400.0,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
  ];
}

export async function fetchHealth(): Promise<HealthResponse> {
  return fetchJsonWithTimeout<HealthResponse>("/bff/v1/health");
}

export async function fetchRegions(): Promise<RegionDefinition[]> {
  try {
    return await fetchJsonWithTimeout<RegionDefinition[]>("/bff/v1/regions");
  } catch (err) {
    if (err instanceof OfflineModeError) {
      return [...FALLBACK_REGIONS];
    }
    throw err;
  }
}

export async function fetchRegionPack(regionId: string): Promise<RegionPackManifest> {
  return fetchJsonWithTimeout<RegionPackManifest>(
    `/bff/v1/regions/${encodeURIComponent(regionId)}/pack`,
    {},
    15000,
  );
}

export async function downloadPmtilesBlob(
  pmtilesUrl: string,
  onProgress?: (loadedBytes: number, totalBytes: number | null) => void,
): Promise<Blob> {
  if (isEffectivelyOffline()) {
    throw new OfflineModeError(
      "Tidak dapat mengunduh peta vektor PMTiles saat mode offline.",
    );
  }

  if (typeof navigator !== "undefined" && navigator.storage?.persist) {
    navigator.storage.persist().catch(() => {
      // Best-effort storage persistence request.
    });
  }

  const response = await fetch(buildUrl(pmtilesUrl), {
    headers: { Accept: "application/vnd.pmtiles, application/octet-stream" },
  });

  if (!response.ok) {
    throw new BffHttpError(
      response.status,
      `Gagal mengunduh arsip peta vektor PMTiles (HTTP ${response.status}).`,
    );
  }

  const headerLen = response.headers.get("Content-Length");
  const totalBytes =
    headerLen && /^\d+$/.test(headerLen.trim()) ? Number(headerLen.trim()) : null;

  if (!response.body) {
    const blob = await response.blob();
    onProgress?.(blob.size, totalBytes ?? blob.size);
    return blob;
  }

  const reader = response.body.getReader();
  const chunks: Uint8Array<ArrayBuffer>[] = [];
  let loadedBytes = 0;

  for (;;) {
    const { done, value } = await reader.read();
    if (done) {
      break;
    }
    if (value && value.byteLength > 0) {
      const copy = new Uint8Array(value.byteLength);
      copy.set(value);
      chunks.push(copy);
      loadedBytes += copy.byteLength;
      onProgress?.(loadedBytes, totalBytes);
    }
  }

  return new Blob(chunks, { type: "application/vnd.pmtiles" });
}

export async function fetchHazardSnapshot(
  regionId: string,
): Promise<UnifiedHazardSnapshot> {
  try {
    const snapshot = await fetchJsonWithTimeout<UnifiedHazardSnapshot>(
      `/bff/v1/hazards/snapshot?region=${encodeURIComponent(regionId)}`,
    );
    try {
      await saveSnapshotCache(snapshot);
    } catch {
      // Ignore IndexedDB unavailability in headless or restricted environments.
    }
    return snapshot;
  } catch (err) {
    try {
      const cached = await getCachedSnapshot(regionId);
      if (cached) {
        return cached;
      }
    } catch {
      // Fall through to rethrow original error if local cache is unreachable.
    }
    throw err;
  }
}

export async function fetchSimulations(
  regionId: string,
): Promise<SimulationScenario[]> {
  try {
    return await fetchJsonWithTimeout<SimulationScenario[]>(
      `/bff/v1/hazards/simulations?region=${encodeURIComponent(regionId)}`,
    );
  } catch {
    return getFallbackSimulations(regionId);
  }
}

function featureContainsPoint(
  feature: GeoJsonFeature,
  lat: number,
  lng: number,
): boolean {
  const geom = feature.geometry;
  if (!geom) {
    return false;
  }
  if (geom.type === "Polygon") {
    return pointInPolygon(lat, lng, geom.coordinates as Position[][]);
  }
  if (geom.type === "MultiPolygon") {
    for (const poly of geom.coordinates as Position[][][]) {
      if (pointInPolygon(lat, lng, poly)) {
        return true;
      }
    }
  }
  return false;
}

export function checkLocationOffline(
  lat: number,
  lng: number,
  fallbackSnapshot?: UnifiedHazardSnapshot | null,
  fallbackShelters?: readonly ShelterItem[],
  officialKrbZones?: OfficialKrbZones,
): LocationCheckResponse {
  if (!isInIndonesiaBbox(lat, lng)) {
    throw new BffHttpError(
      400,
      "Koordinat berada di luar batas wilayah Indonesia (lat -11.5..6.5, lng 94.5..141.5).",
      "BAD_REQUEST",
    );
  }

  const matchedTitles: string[] = [];
  let matchedGroundMovementTitle: string | null = null;
  let officialKrb: LocationCheckResponse["official_krb"] = null;
  for (const feature of officialKrbZones?.features ?? []) {
    const { krb_level, volcano_name, title } = feature.properties;
    if (
      (krb_level === 1 || krb_level === 2 || krb_level === 3) &&
      krb_level > (officialKrb?.indga ?? 0) &&
      featureContainsPoint(feature, lat, lng)
    ) {
      officialKrb = {
        indga: krb_level,
        namobj: typeof volcano_name === "string" ? volcano_name : null,
        remark: typeof title === "string" ? title : null,
      };
    }
  }

  const features = fallbackSnapshot?.hazard_polygons?.features ?? [];
  for (const feature of features) {
    if (!featureContainsPoint(feature, lat, lng)) {
      continue;
    }
    const props = feature.properties ?? {};
    const title =
      typeof props.title === "string" && props.title.trim().length > 0
        ? props.title.trim()
        : String(props.hazard_type ?? "Zona Bahaya");
    matchedTitles.push(title);

    const hType = String(props.hazard_type ?? "");
    if (hType === "GROUND_MOVEMENT" && !matchedGroundMovementTitle) {
      matchedGroundMovementTitle = title;
    }
  }

  let nearestShelter: LocationCheckResponse["nearest_shelter"] = null;
  if (fallbackShelters && fallbackShelters.length > 0) {
    let bestDist = Number.POSITIVE_INFINITY;
    let best: ShelterItem | null = null;
    for (const shelter of fallbackShelters) {
      const dist = haversineDistanceM(lat, lng, shelter.lat, shelter.lng);
      if (dist < bestDist) {
        bestDist = dist;
        best = shelter;
      }
    }
    if (best) {
      nearestShelter = {
        shelter_id: best.shelter_id,
        name: best.name,
        distance_m: Math.round(bestDist),
      };
    }
  }

  return {
    lat,
    lng,
    provinsi: null,
    kab_kota: null,
    official_krb: officialKrb,
    provisional_advisory: null,
    ground_movement: matchedGroundMovementTitle
      ? {
          unsur: "Tinggi",
          keterangan: `${matchedGroundMovementTitle} (snapshot offline)`,
          wilayah: fallbackSnapshot?.region_id ?? null,
          zona: null,
        }
      : null,
    earthquake: null,
    tsunami: null,
    offline_fallback: true,
    offline_has_official_krb: Boolean(officialKrbZones),
    offline_matching_hazards: matchedTitles,
    nearest_shelter: nearestShelter,
  };
}

export async function checkLocation(
  lat: number,
  lng: number,
  fallbackSnapshot?: UnifiedHazardSnapshot | null,
  fallbackShelters?: readonly ShelterItem[],
  officialKrbZones?: OfficialKrbZones,
): Promise<LocationCheckResponse> {
  if (!isInIndonesiaBbox(lat, lng)) {
    throw new BffHttpError(
      400,
      "Koordinat berada di luar batas wilayah Indonesia (lat -11.5..6.5, lng 94.5..141.5).",
      "BAD_REQUEST",
    );
  }

  try {
    return await fetchJsonWithTimeout<LocationCheckResponse>(
      `/bff/v1/location/check?lat=${encodeURIComponent(lat)}&lng=${encodeURIComponent(lng)}`,
    );
  } catch (err) {
    if (err instanceof BffHttpError && err.status === 400) {
      throw err;
    }
    return checkLocationOffline(lat, lng, fallbackSnapshot, fallbackShelters, officialKrbZones);
  }
}

export async function fetchProvinces(): Promise<AreaItem[]> {
  return fetchJsonWithTimeout<AreaItem[]>("/bff/v1/areas/provinces");
}

export async function fetchCities(provinceId: string): Promise<AreaItem[]> {
  return fetchJsonWithTimeout<AreaItem[]>(
    `/bff/v1/areas/provinces/${encodeURIComponent(provinceId)}/cities`,
  );
}

export async function fetchReports(regionId: string): Promise<VolunteerReport[]> {
  return fetchJsonWithTimeout<VolunteerReport[]>(
    `/bff/v1/reports?region=${encodeURIComponent(regionId)}`,
  );
}

export interface SubmitReportResult {
  queuedOffline: boolean;
  outbox: OutboxReport;
  response: CreateReportResponse | null;
}

export async function submitOrQueueReport(
  req: CreateReportRequest,
): Promise<SubmitReportResult> {
  if (!isInIndonesiaBbox(req.lat, req.lng)) {
    throw new BffHttpError(
      400,
      "Koordinat laporan berada di luar wilayah Indonesia.",
      "BAD_REQUEST",
    );
  }

  const now = new Date().toISOString();
  const pendingOutbox: OutboxReport = {
    ...req,
    sync_status: "pending",
    server_report_id: null,
    server_status: null,
    last_error: null,
    updated_at: now,
  };

  try {
    await upsertOutboxReport(pendingOutbox);
  } catch {
    // Allow submission attempt even if IndexedDB is restricted.
  }

  if (isEffectivelyOffline()) {
    return {
      queuedOffline: true,
      outbox: pendingOutbox,
      response: null,
    };
  }

  try {
    const response = await fetchJsonWithTimeout<CreateReportResponse>(
      "/bff/v1/reports",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(req),
      },
      5000,
    );

    const syncedOutbox: OutboxReport = {
      ...pendingOutbox,
      sync_status: "synced",
      server_report_id: response.report_id,
      server_status: response.status,
      last_error: null,
      updated_at: new Date().toISOString(),
    };
    try {
      await upsertOutboxReport(syncedOutbox);
    } catch {
      // Ignore IndexedDB error after successful server sync.
    }

    return {
      queuedOffline: false,
      outbox: syncedOutbox,
      response,
    };
  } catch (err) {
    if (err instanceof BffHttpError && err.status >= 400 && err.status < 500) {
      const failedOutbox: OutboxReport = {
        ...pendingOutbox,
        sync_status: "failed",
        last_error: err.message,
        updated_at: new Date().toISOString(),
      };
      try {
        await upsertOutboxReport(failedOutbox);
      } catch {
        // Ignore IndexedDB error.
      }
      throw err;
    }

    const queuedOutbox: OutboxReport = {
      ...pendingOutbox,
      sync_status: "pending",
      last_error: err instanceof Error ? err.message : "Menunggu koneksi internet.",
      updated_at: new Date().toISOString(),
    };
    try {
      await upsertOutboxReport(queuedOutbox);
    } catch {
      // Ignore IndexedDB error.
    }

    return {
      queuedOffline: true,
      outbox: queuedOutbox,
      response: null,
    };
  }
}

export interface OutboxFlushResult {
  synced: number;
  failed: number;
  remaining: number;
}

export async function flushOutboxReports(): Promise<OutboxFlushResult> {
  const pendingRows = await db.volunteerReportsOutbox
    .where("sync_status")
    .anyOf(["pending", "failed"])
    .toArray();

  if (pendingRows.length === 0) {
    return { synced: 0, failed: 0, remaining: 0 };
  }

  if (isEffectivelyOffline()) {
    return { synced: 0, failed: 0, remaining: pendingRows.length };
  }

  let synced = 0;
  let failed = 0;

  for (const row of pendingRows) {
    const payload: CreateReportRequest = {
      local_id: row.local_id,
      region_id: row.region_id,
      lat: row.lat,
      lng: row.lng,
      category: row.category,
      note: row.note,
      reported_at: row.reported_at,
    };
    try {
      const response = await fetchJsonWithTimeout<CreateReportResponse>(
        "/bff/v1/reports",
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(payload),
        },
        5000,
      );
      await upsertOutboxReport({
        ...row,
        sync_status: "synced",
        server_report_id: response.report_id,
        server_status: response.status,
        last_error: null,
        updated_at: new Date().toISOString(),
      });
      synced += 1;
    } catch (err) {
      failed += 1;
      await upsertOutboxReport({
        ...row,
        sync_status:
          err instanceof BffHttpError && err.status >= 400 && err.status < 500
            ? "failed"
            : "pending",
        last_error: err instanceof Error ? err.message : "Sinkronisasi gagal.",
        updated_at: new Date().toISOString(),
      });
    }
  }

  const remaining = await db.volunteerReportsOutbox
    .where("sync_status")
    .anyOf(["pending", "failed"])
    .count();

  return { synced, failed, remaining };
}
