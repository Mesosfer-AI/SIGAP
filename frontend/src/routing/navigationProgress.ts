import type { CandidateShelterRoute, Position } from "../types/models";
import { haversineDistanceM } from "./geometry";

export interface NavigationFix {
  lat: number;
  lng: number;
  accuracy: number;
  match?: {
    route: CandidateShelterRoute;
    progress: ReturnType<typeof navigationProgress>;
  };
}

export function isWithinNavigationBounds(
  { lat, lng }: Pick<NavigationFix, "lat" | "lng">,
  [minLng, minLat, maxLng, maxLat]: readonly [number, number, number, number],
): boolean {
  return lng >= minLng && lng <= maxLng && lat >= minLat && lat <= maxLat;
}

export function navigationProgress(
  route: Pick<CandidateShelterRoute, "geometry" | "steps">,
  position: Position,
  previousAlongRouteM?: number,
) {
  const [lng, lat] = position;
  const coordinates = route.geometry.coordinates;
  const longitudeScale = Math.cos(lat * Math.PI / 180);
  const offsets = [0];
  let nearestDistanceM = Infinity;
  let positionAlongRouteM = 0;
  const nearbySegments: { distanceM: number; alongM: number }[] = [];

  for (let i = 1; i < coordinates.length; i += 1) {
    const [ax, ay] = coordinates[i - 1];
    const [bx, by] = coordinates[i];
    const dx = (bx - ax) * longitudeScale;
    const dy = by - ay;
    const lengthSquared = dx * dx + dy * dy;
    const projection = lengthSquared === 0 ? 0
      : (((lng - ax) * longitudeScale) * dx + (lat - ay) * dy) / lengthSquared;
    const fraction = Math.max(0, Math.min(1, projection));
    const lengthM = haversineDistanceM(ay, ax, by, bx);
    const distanceM = haversineDistanceM(lat, lng, ay + fraction * (by - ay), ax + fraction * (bx - ax));
    if (distanceM < nearestDistanceM) {
      nearestDistanceM = distanceM;
      positionAlongRouteM = offsets[i - 1] + fraction * lengthM;
    }
    if (previousAlongRouteM !== undefined && distanceM <= 30) {
      nearbySegments.push({ distanceM, alongM: offsets[i - 1] + fraction * lengthM });
    }
    offsets.push(offsets[i - 1] + lengthM);
  }

  // At crossings, a small GPS error can make a distant leg appear closer than the current leg.
  if (previousAlongRouteM !== undefined && Math.abs(positionAlongRouteM - previousAlongRouteM) > 30) {
    let closestToPrevious = Math.abs(positionAlongRouteM - previousAlongRouteM);
    for (const { distanceM, alongM } of nearbySegments) {
      const difference = Math.abs(alongM - previousAlongRouteM);
      if (distanceM <= nearestDistanceM + 8 && difference < closestToPrevious) {
        positionAlongRouteM = alongM;
        closestToPrevious = difference;
      }
    }
  }

  const step = route.steps.find((item) => item.maneuver !== "depart"
    && (offsets[item.coordinateIndex] ?? -1) >= positionAlongRouteM - 8)
    ?? route.steps.at(-1);
  const nextDistanceM = step ? Math.max(0, (offsets[step.coordinateIndex] ?? 0) - positionAlongRouteM) : 0;
  return { step, nextDistanceM, nearestDistanceM, positionAlongRouteM };
}
