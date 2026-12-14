import type { RegionDefinition } from "../types/models";
import { GPS_ROUTE_MAX_AGE_MS, type MapCoordinate } from "./evacuationOrigin";
import { findContainingHazardIds, type ActiveHazard } from "./geometry";
import { isWithinNavigationBounds } from "./navigationProgress";

export type ZoneIndex = Record<string, RegionDefinition["bbox"]>;
export type GpsPoint = MapCoordinate & { acquiredAt: number };
export type ZoneCandidate = { code: string; zones: ActiveHazard[] };

export function validZoneIndex(index: ZoneIndex) {
  const entries = Object.entries(index);
  return entries.length > 0 && entries.every(([code, box]) =>
    /^[A-Z0-9]{2,12}$/.test(code) && Array.isArray(box) && box.length === 4 &&
    box.every(Number.isFinite) && box[0] < box[2] && box[1] < box[3]);
}

export function readZoneIndex(payload: unknown) {
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) return null;
  const limited = "krb_only" in payload;
  const bounds = (limited ? payload.krb_only : payload) as ZoneIndex;
  return bounds && typeof bounds === "object" && !Array.isArray(bounds) && validZoneIndex(bounds)
    ? { limited, bounds } : null;
}

export function freshPosition(point: GpsPoint, now: number) {
  const age = now - point.acquiredAt;
  return age >= 0 && age < GPS_ROUTE_MAX_AGE_MS &&
    Math.abs(point.lat) <= 90 && Math.abs(point.lng) <= 180;
}

export function candidateCodes(point: MapCoordinate, index: ZoneIndex, regions: readonly RegionDefinition[]) {
  const codes = new Set<string>();
  for (const [code, box] of Object.entries(index)) {
    if (isWithinNavigationBounds(point, box)) codes.add(code);
  }
  // Regional snapshots can contain additional zones beyond the VAR overlay.
  for (const region of regions) {
    if (isWithinNavigationBounds(point, region.bbox)) codes.add(region.volcano_code);
  }
  return [...codes].sort();
}

export function detectGpsZone(point: GpsPoint, candidates: readonly ZoneCandidate[], now: number) {
  if (!freshPosition(point, now)) return { status: "expired" } as const;
  const matches = candidates.filter(({ zones }) =>
    findContainingHazardIds(point.lat, point.lng, zones).length > 0);
  if (!matches.length) return { status: "outside" } as const;
  // A single-volcano router cannot verify a route through another volcano's zones.
  if (matches.length > 1) return { status: "overlap" } as const;
  return { status: "inside", code: matches[0].code } as const;
}
