import { pointBufferPolygon } from "../routing/geometry";
import type {
  GeoJsonFeature,
  GeoJsonFeatureCollection,
  OutboxReport,
  ReportCategory,
  VolunteerReport,
} from "../types/models";

export const CATEGORY_LABELS: Record<ReportCategory, string> = {
  longsor: "Longsor",
  aliran_lahar: "Aliran Lahar",
  jembatan_putus: "Jembatan Putus",
  pohon_tumbang_abu_tebal: "Pohon Tumbang / Abu Tebal",
};

export const REPORT_CATEGORIES: readonly ReportCategory[] = [
  "longsor",
  "aliran_lahar",
  "jembatan_putus",
  "pohon_tumbang_abu_tebal",
];

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatDistance(meters: number): string {
  if (!Number.isFinite(meters) || meters < 0) {
    return "0 m";
  }
  if (meters < 1000) {
    return `${Math.round(meters)} m`;
  }
  return `${(meters / 1000).toFixed(2)} km`;
}

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) {
    return "< 1 menit";
  }
  const minutes = Math.round(seconds / 60);
  if (minutes < 1) {
    return "< 1 menit";
  }
  if (minutes < 60) {
    return `${minutes} menit`;
  }
  const hours = Math.floor(minutes / 60);
  const rem = minutes % 60;
  return rem > 0 ? `${hours} jam ${rem} menit` : `${hours} jam`;
}

export function formatCoords(lat: number, lng: number): string {
  return `${lat.toFixed(4)}, ${lng.toFixed(4)}`;
}

export function formatTimestampId(iso: string | null | undefined): string {
  if (!iso) {
    return "Belum tersedia";
  }
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return iso;
  }
  try {
    return new Intl.DateTimeFormat("id-ID", {
      day: "2-digit",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
    }).format(date);
  } catch {
    return date.toISOString().slice(0, 16).replace("T", " ");
  }
}

export interface MergedVolunteerMarker {
  id: string;
  localId: string;
  lat: number;
  lng: number;
  category: ReportCategory;
  categoryLabel: string;
  note: string;
  synced: boolean;
  reportedAt: string;
}

export function mergeVolunteerReports(
  outbox: readonly OutboxReport[],
  serverReports: readonly VolunteerReport[],
  regionId: string,
): MergedVolunteerMarker[] {
  const byLocalId = new Map<string, MergedVolunteerMarker>();

  for (const row of outbox) {
    if (row.region_id !== regionId) {
      continue;
    }
    byLocalId.set(row.local_id, {
      id: row.local_id,
      localId: row.local_id,
      lat: row.lat,
      lng: row.lng,
      category: row.category,
      categoryLabel: CATEGORY_LABELS[row.category] ?? row.category,
      note: row.note,
      synced: row.sync_status === "synced",
      reportedAt: row.reported_at,
    });
  }

  for (const row of serverReports) {
    if (row.region_id !== regionId) {
      continue;
    }
    if (byLocalId.has(row.local_id)) {
      continue;
    }
    byLocalId.set(row.local_id, {
      id: row.report_id,
      localId: row.local_id,
      lat: row.lat,
      lng: row.lng,
      category: row.category,
      categoryLabel: CATEGORY_LABELS[row.category] ?? row.category,
      note: row.note,
      synced: true,
      reportedAt: row.reported_at,
    });
  }

  return Array.from(byLocalId.values()).sort((a, b) =>
    b.reportedAt.localeCompare(a.reportedAt),
  );
}

export function buildVolunteerHazardCollection(
  markers: readonly MergedVolunteerMarker[],
): GeoJsonFeatureCollection {
  const features: GeoJsonFeature[] = markers.map((item) => ({
    type: "Feature",
    id: `volunteer-block-${item.localId}`,
    geometry: pointBufferPolygon(item.lat, item.lng, 100, 24),
    properties: {
      hazard_type: "VOLUNTEER_VERIFIED_BLOCK",
      routing_action: "HARD_BLOCK",
      penalty_multiplier: null,
      severity: "HIGH",
      title: `Laporan Relawan: ${item.categoryLabel}${item.note ? ` (${item.note})` : ""}`,
      buffer_radius_m: 100,
      source_endpoint: item.synced ? "volunteer_report" : "volunteer_local_outbox",
      is_simulated: false,
    },
  }));

  return {
    type: "FeatureCollection",
    features,
  };
}
