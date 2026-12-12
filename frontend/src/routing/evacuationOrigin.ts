import type { RegionDefinition } from "../types/models";
import { isWithinNavigationBounds } from "./navigationProgress";

export interface MapCoordinate {
  lat: number;
  lng: number;
}

export const MAX_GPS_ACCURACY_M = 60;
export const GPS_ROUTE_MAX_AGE_MS = 2 * 60 * 1000;
export const MAX_START_SNAP_DISTANCE_M = 100;

export function isUsableGpsFix(
  { latitude, longitude, accuracy }: Pick<GeolocationCoordinates, "latitude" | "longitude" | "accuracy">,
): boolean {
  return (
    Number.isFinite(latitude) && Math.abs(latitude) <= 90 &&
    Number.isFinite(longitude) && Math.abs(longitude) <= 180 &&
    Number.isFinite(accuracy) && accuracy >= 0 && accuracy <= MAX_GPS_ACCURACY_M
  );
}

export function gpsErrorMessage(code: number): string {
  switch (code) {
    case 1:
      return "Izin lokasi ditolak. Izinkan lokasi di pengaturan browser atau pilih titik di peta.";
    case 3:
      return "Waktu pencarian lokasi habis. Coba GPS lagi atau pilih titik di peta.";
    default:
      return "Perangkat belum bisa mendapatkan lokasi. Coba GPS lagi atau pilih titik di peta.";
  }
}

export function suggestedEvacuationRegion(
  origin: MapCoordinate | null,
  region: RegionDefinition,
  regions: readonly RegionDefinition[],
): RegionDefinition | undefined {
  if (!origin || isWithinNavigationBounds(origin, region.bbox)) return;
  return regions.find((candidate) => isWithinNavigationBounds(origin, candidate.bbox));
}

export function isRoutableSnapDistance(distanceM: number): boolean {
  return Number.isFinite(distanceM) && distanceM >= 0 && distanceM <= MAX_START_SNAP_DISTANCE_M;
}
