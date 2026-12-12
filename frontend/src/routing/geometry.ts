import type {
  GeoJsonFeatureCollection,
  GeoJsonGeometry,
  Position,
} from "../types/models";

export const EARTH_RADIUS_M = 6_371_008.8;
export const EARTH_RADIUS_KM = 6_371.0088;
export const OFFICIAL_VOLCANO_KRB = "OFFICIAL_VOLCANO_KRB";
export const INDONESIA_BBOX: readonly [number, number, number, number] = [
  94.5, -11.5, 141.5, 6.5,
];

const DEG_TO_RAD = Math.PI / 180;
const RAD_TO_DEG = 180 / Math.PI;
const DEFAULT_SOFT_PENALTY = 5.0;
const GRID_DIM = 64;
const RING_LATITUDE_BINS = 128;
const LARGE_RING_SEGMENTS = 96;
const MIN_CIRCLE_STEPS = 8;
const MIN_SECTOR_STEPS = 4;
const MIN_RADIUS_KM = 0.01;
const MIN_HALF_ANGLE_DEG = 0.1;
const MAX_HALF_ANGLE_DEG = 180.0;

export interface Aabb {
  minLng: number;
  minLat: number;
  maxLng: number;
  maxLat: number;
}

export interface IndexedPolygon {
  aabb: Aabb;
  rings: Position[][];
  latitudeIndexes: (RingLatitudeIndex | undefined)[];
}

export interface ActiveHazard {
  id: string;
  hazardType: string;
  krbLevel?: number;
  title: string;
  action: "HARD_BLOCK" | "SOFT_PENALTY";
  penaltyMultiplier: number;
  isSimulated: boolean;
  envelope: Aabb;
  polygons: IndexedPolygon[];
}

export interface PolylineHazardClassification {
  action: "CLEAR" | "SOFT_PENALTY" | "HARD_BLOCK" | "ESCAPE_DOWNGRADED";
  multiplier: number;
  primaryHazardId: string | null;
  primaryHazardTitle: string | null;
  egressDirections?: number;
}

function normalizeLng(lng: number): number {
  if (!Number.isFinite(lng)) {
    return 0;
  }
  if (lng >= -180 && lng <= 180) {
    return lng;
  }
  const wrapped = ((lng % 360) + 360) % 360;
  return wrapped > 180 ? wrapped - 360 : wrapped;
}

function sanitizeLat(lat: number): number {
  if (!Number.isFinite(lat)) {
    return 0;
  }
  return Math.max(-90, Math.min(90, lat));
}

export function isInIndonesiaBbox(lat: number, lng: number): boolean {
  if (!Number.isFinite(lat) || !Number.isFinite(lng)) {
    return false;
  }
  const [minLng, minLat, maxLng, maxLat] = INDONESIA_BBOX;
  return lat >= minLat && lat <= maxLat && lng >= minLng && lng <= maxLng;
}

export function haversineDistanceM(
  lat1: number,
  lng1: number,
  lat2: number,
  lng2: number,
): number {
  if (
    !Number.isFinite(lat1) ||
    !Number.isFinite(lng1) ||
    !Number.isFinite(lat2) ||
    !Number.isFinite(lng2)
  ) {
    return Number.NaN;
  }
  const phi1 = sanitizeLat(lat1) * DEG_TO_RAD;
  const phi2 = sanitizeLat(lat2) * DEG_TO_RAD;
  const dPhi = (sanitizeLat(lat2) - sanitizeLat(lat1)) * DEG_TO_RAD;
  const dLambda = (normalizeLng(lng2) - normalizeLng(lng1)) * DEG_TO_RAD;

  const sinDPhi = Math.sin(dPhi * 0.5);
  const sinDLambda = Math.sin(dLambda * 0.5);
  const a = Math.max(
    0,
    Math.min(
      1,
      sinDPhi * sinDPhi + Math.cos(phi1) * Math.cos(phi2) * sinDLambda * sinDLambda,
    ),
  );
  const c = 2 * Math.atan2(Math.sqrt(a), Math.sqrt(1 - a));
  return EARTH_RADIUS_M * c;
}

export function equirectangularDistanceM(
  lat1: number,
  lng1: number,
  lat2: number,
  lng2: number,
): number {
  const avgLatRad = ((lat1 + lat2) * 0.5) * DEG_TO_RAD;
  const x = (lng2 - lng1) * DEG_TO_RAD * Math.cos(avgLatRad);
  const y = (lat2 - lat1) * DEG_TO_RAD;
  return Math.hypot(x, y) * EARTH_RADIUS_M;
}

export function bearingDeg(
  lat1: number,
  lng1: number,
  lat2: number,
  lng2: number,
): number {
  const phi1 = sanitizeLat(lat1) * DEG_TO_RAD;
  const phi2 = sanitizeLat(lat2) * DEG_TO_RAD;
  const dLambda = (normalizeLng(lng2) - normalizeLng(lng1)) * DEG_TO_RAD;

  const y = Math.sin(dLambda) * Math.cos(phi2);
  const x =
    Math.cos(phi1) * Math.sin(phi2) -
    Math.sin(phi1) * Math.cos(phi2) * Math.cos(dLambda);
  const raw = Math.atan2(y, x) * RAD_TO_DEG;
  return ((raw % 360) + 360) % 360;
}

export function destinationPoint(
  lat: number,
  lng: number,
  bearingDegrees: number,
  distanceKm: number,
): [number, number] {
  const lat1 = sanitizeLat(lat) * DEG_TO_RAD;
  const lng1 = normalizeLng(lng) * DEG_TO_RAD;
  const bearing = Number.isFinite(bearingDegrees)
    ? ((((bearingDegrees % 360) + 360) % 360) * DEG_TO_RAD)
    : 0;
  const distance = Number.isFinite(distanceKm) ? Math.max(0, distanceKm) : 0;

  const angularDist = distance / EARTH_RADIUS_KM;
  const sinLat1 = Math.sin(lat1);
  const cosLat1 = Math.cos(lat1);
  const sinD = Math.sin(angularDist);
  const cosD = Math.cos(angularDist);

  const sinLat2 = Math.max(
    -1,
    Math.min(1, sinLat1 * cosD + cosLat1 * sinD * Math.cos(bearing)),
  );
  const lat2 = Math.asin(sinLat2);
  const y = Math.sin(bearing) * sinD * cosLat1;
  const x = cosD - sinLat1 * sinLat2;
  const lng2 = lng1 + Math.atan2(y, x);

  return [
    Math.max(-90, Math.min(90, lat2 * RAD_TO_DEG)),
    normalizeLng(lng2 * RAD_TO_DEG),
  ];
}

export function circlePolygon(
  lat: number,
  lng: number,
  radiusKm: number,
  steps = 32,
): { type: "Polygon"; coordinates: Position[][] } {
  const centerLat = sanitizeLat(lat);
  const centerLng = normalizeLng(lng);
  const clampedRadius = Number.isFinite(radiusKm)
    ? Math.max(MIN_RADIUS_KM, radiusKm)
    : MIN_RADIUS_KM;
  const count = Math.max(MIN_CIRCLE_STEPS, Math.floor(steps));

  // Decreasing bearings trace the exterior ring counter-clockwise in [lng, lat] space (RFC 7946).
  const ring: Position[] = [];
  for (let i = 0; i < count; i += 1) {
    const angle = i === 0 ? 0 : 360 - (360 * i) / count;
    const [ptLat, ptLng] = destinationPoint(centerLat, centerLng, angle, clampedRadius);
    ring.push([ptLng, ptLat]);
  }
  ring.push([ring[0][0], ring[0][1]]);
  return { type: "Polygon", coordinates: [ring] };
}

export function sectorWedgePolygon(
  lat: number,
  lng: number,
  centerBearingDeg: number,
  halfAngleDeg: number,
  radiusKm: number,
  steps = 16,
): { type: "Polygon"; coordinates: Position[][] } {
  const apexLat = sanitizeLat(lat);
  const apexLng = normalizeLng(lng);
  const clampedRadius = Number.isFinite(radiusKm)
    ? Math.max(MIN_RADIUS_KM, radiusKm)
    : MIN_RADIUS_KM;

  if (Number.isFinite(halfAngleDeg) && halfAngleDeg >= MAX_HALF_ANGLE_DEG) {
    return circlePolygon(apexLat, apexLng, clampedRadius, Math.max(steps, MIN_CIRCLE_STEPS));
  }

  const center = Number.isFinite(centerBearingDeg)
    ? ((centerBearingDeg % 360) + 360) % 360
    : 0;
  const halfAngle = Number.isFinite(halfAngleDeg)
    ? Math.max(MIN_HALF_ANGLE_DEG, halfAngleDeg)
    : 1.0;
  const count = Math.max(MIN_SECTOR_STEPS, Math.floor(steps));

  const startBearing = center + halfAngle;
  const totalSweep = 2 * halfAngle;
  const apex: Position = [apexLng, apexLat];
  const ring: Position[] = [apex];

  for (let i = 0; i <= count; i += 1) {
    const angle = startBearing - (totalSweep * i) / count;
    const [ptLat, ptLng] = destinationPoint(apexLat, apexLng, angle, clampedRadius);
    ring.push([ptLng, ptLat]);
  }
  ring.push([apexLng, apexLat]);

  return { type: "Polygon", coordinates: [ring] };
}

export function pointBufferPolygon(
  lat: number,
  lng: number,
  radiusM: number,
  steps = 24,
): { type: "Polygon"; coordinates: Position[][] } {
  const clampedMeters = Number.isFinite(radiusM) ? Math.max(10, radiusM) : 10;
  return circlePolygon(lat, lng, clampedMeters / 1000, steps);
}

export function pointInRing(
  lat: number,
  lng: number,
  ring: readonly Position[],
  latitudeIndex?: RingLatitudeIndex,
): boolean {
  if (!Number.isFinite(lat) || !Number.isFinite(lng) || ring.length < 3) {
    return false;
  }
  const x = lng;
  const y = lat;
  let inside = false;
  const candidates = latitudeIndex?.bins[latitudeBin(y, latitudeIndex)];
  const count = candidates?.length ?? ring.length;
  for (let k = 0; k < count; k += 1) {
    const i = candidates ? candidates[k] : k;
    const j = (i + 1) % ring.length;
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];
    if ((yi > y) !== (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) {
      inside = !inside;
    }
  }
  return inside;
}

export function pointInPolygon(
  lat: number,
  lng: number,
  rings: readonly (readonly Position[])[],
  latitudeIndexes?: readonly (RingLatitudeIndex | undefined)[],
): boolean {
  if (rings.length === 0) {
    return false;
  }
  if (!pointInRing(lat, lng, rings[0], latitudeIndexes?.[0])) {
    return false;
  }
  for (let i = 1; i < rings.length; i += 1) {
    if (pointInRing(lat, lng, rings[i], latitudeIndexes?.[i])) {
      return false;
    }
  }
  return true;
}

function cross2d(
  ox: number,
  oy: number,
  ax: number,
  ay: number,
  bx: number,
  by: number,
): number {
  return (ax - ox) * (by - oy) - (ay - oy) * (bx - ox);
}

function onSegment(
  px: number,
  py: number,
  qx: number,
  qy: number,
  rx: number,
  ry: number,
  slack: number,
): boolean {
  return (
    px >= Math.min(qx, rx) - slack &&
    px <= Math.max(qx, rx) + slack &&
    py >= Math.min(qy, ry) - slack &&
    py <= Math.max(qy, ry) + slack
  );
}

export function segmentsCross(
  a1: Position,
  a2: Position,
  b1: Position,
  b2: Position,
): boolean {
  const ax1 = a1[0];
  const ay1 = a1[1];
  const ax2 = a2[0];
  const ay2 = a2[1];
  const bx1 = b1[0];
  const by1 = b1[1];
  const bx2 = b2[0];
  const by2 = b2[1];

  const d1 = cross2d(bx1, by1, bx2, by2, ax1, ay1);
  const d2 = cross2d(bx1, by1, bx2, by2, ax2, ay2);
  const d3 = cross2d(ax1, ay1, ax2, ay2, bx1, by1);
  const d4 = cross2d(ax1, ay1, ax2, ay2, bx2, by2);

  if (
    ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) &&
    ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))
  ) {
    return true;
  }

  const scale = Math.max(
    Math.abs(ax2 - ax1),
    Math.abs(ay2 - ay1),
    Math.abs(bx2 - bx1),
    Math.abs(by2 - by1),
    1.0,
  );
  const tolerance = 1e-12 * scale * scale;
  const degreeSlack = Math.sqrt(tolerance);

  return (
    (Math.abs(d1) <= tolerance && onSegment(ax1, ay1, bx1, by1, bx2, by2, degreeSlack)) ||
    (Math.abs(d2) <= tolerance && onSegment(ax2, ay2, bx1, by1, bx2, by2, degreeSlack)) ||
    (Math.abs(d3) <= tolerance && onSegment(bx1, by1, ax1, ay1, ax2, ay2, degreeSlack)) ||
    (Math.abs(d4) <= tolerance && onSegment(bx2, by2, ax1, ay1, ax2, ay2, degreeSlack))
  );
}

/**
 * Tests a GeoJSON `[lng, lat]` polyline against a hole-aware GeoJSON Polygon (`rings`).
 */
export function polylineIntersectsPolygon(
  coords: readonly Position[],
  rings: readonly (readonly Position[])[],
  latitudeIndexes?: readonly (RingLatitudeIndex | undefined)[],
): boolean {
  if (coords.length === 0 || rings.length === 0) {
    return false;
  }
  for (let i = 0; i < coords.length; i += 1) {
    const lng = coords[i][0];
    const lat = coords[i][1];
    if (!Number.isFinite(lng) || !Number.isFinite(lat)) {
      return false;
    }
    if (pointInPolygon(lat, lng, rings, latitudeIndexes)) {
      return true;
    }
  }

  for (let i = 0; i < coords.length - 1; i += 1) {
    const a1 = coords[i];
    const a2 = coords[i + 1];
    if (a1[0] === a2[0] && a1[1] === a2[1]) {
      continue;
    }
    for (let r = 0; r < rings.length; r += 1) {
      const ring = rings[r];
      const latitudeIndex = latitudeIndexes?.[r];
      if (latitudeIndex) {
        const slack = 1e-6 * Math.max(
          latitudeIndex.maxSpan,
          Math.abs(a1[0] - a2[0]),
          Math.abs(a1[1] - a2[1]),
        );
        const first = latitudeBin(Math.min(a1[1], a2[1]) - slack, latitudeIndex);
        const last = latitudeBin(Math.max(a1[1], a2[1]) + slack, latitudeIndex);
        for (let bin = first; bin <= last; bin += 1) {
          const candidates = latitudeIndex.bins[bin];
          for (let k = 0; k < candidates.length; k += 1) {
            const segment = candidates[k];
            if (segmentsCross(a1, a2, ring[segment], ring[segment + 1])) {
              return true;
            }
          }
        }
        continue;
      }
      for (let k = 0; k < ring.length - 1; k += 1) {
        if (segmentsCross(a1, a2, ring[k], ring[k + 1])) {
          return true;
        }
      }
    }
  }
  return false;
}

interface RingLatitudeIndex {
  minLat: number;
  binHeight: number;
  maxSpan: number;
  bins: number[][];
}

function latitudeBin(lat: number, index: RingLatitudeIndex): number {
  return Math.min(RING_LATITUDE_BINS - 1, Math.max(0, Math.floor((lat - index.minLat) / index.binHeight)));
}

function indexRingByLatitude(ring: readonly Position[]): RingLatitudeIndex | undefined {
  // Keep the source coordinates intact. Each bin stores only the segments that overlap it.
  if (ring.length <= LARGE_RING_SEGMENTS) {
    return undefined;
  }
  const bounds = aabbFromRing(ring);
  if (!bounds || bounds.minLat === bounds.maxLat) {
    return undefined;
  }
  const index: RingLatitudeIndex = {
    minLat: bounds.minLat,
    binHeight: (bounds.maxLat - bounds.minLat) / RING_LATITUDE_BINS,
    maxSpan: Math.max(1, bounds.maxLng - bounds.minLng, bounds.maxLat - bounds.minLat),
    bins: Array.from({ length: RING_LATITUDE_BINS }, () => []),
  };
  for (let s = 0; s < ring.length - 1; s += 1) {
    const a = latitudeBin(ring[s][1], index);
    const b = latitudeBin(ring[s + 1][1], index);
    for (let bin = Math.min(a, b); bin <= Math.max(a, b); bin += 1) {
      index.bins[bin].push(s);
    }
  }
  return index;
}

export function aabbFromRing(ring: readonly Position[]): Aabb | null {
  return aabbFromPoints(ring);
}

export function aabbFromPoints(points: readonly Position[]): Aabb | null {
  if (points.length === 0) {
    return null;
  }
  const firstLng = points[0][0];
  const firstLat = points[0][1];
  if (!Number.isFinite(firstLng) || !Number.isFinite(firstLat)) {
    return null;
  }
  let minLng = firstLng;
  let maxLng = firstLng;
  let minLat = firstLat;
  let maxLat = firstLat;
  for (let i = 1; i < points.length; i += 1) {
    const lng = points[i][0];
    const lat = points[i][1];
    if (!Number.isFinite(lng) || !Number.isFinite(lat)) {
      return null;
    }
    if (lng < minLng) minLng = lng;
    if (lng > maxLng) maxLng = lng;
    if (lat < minLat) minLat = lat;
    if (lat > maxLat) maxLat = lat;
  }
  return { minLng, minLat, maxLng, maxLat };
}

export function aabbIntersects(a: Aabb, b: Aabb): boolean {
  return (
    a.minLng <= b.maxLng &&
    a.maxLng >= b.minLng &&
    a.minLat <= b.maxLat &&
    a.maxLat >= b.minLat
  );
}

export function aabbUnion(a: Aabb, b: Aabb): Aabb {
  return {
    minLng: Math.min(a.minLng, b.minLng),
    minLat: Math.min(a.minLat, b.minLat),
    maxLng: Math.max(a.maxLng, b.maxLng),
    maxLat: Math.max(a.maxLat, b.maxLat),
  };
}

function polygonAabb(rings: readonly Position[][]): Aabb | null {
  let bounds: Aabb | null = null;
  for (let i = 0; i < rings.length; i += 1) {
    if (rings[i].length === 0) {
      continue;
    }
    const ringBounds = aabbFromRing(rings[i]);
    if (!ringBounds) {
      return null;
    }
    bounds = bounds ? aabbUnion(bounds, ringBounds) : ringBounds;
  }
  return bounds;
}

function extractGeometryPolygons(geometry: GeoJsonGeometry | null | undefined): Position[][][] | null {
  if (!geometry) {
    return null;
  }
  if (geometry.type === "Polygon") {
    const rings = geometry.coordinates;
    if (!Array.isArray(rings) || rings.length === 0 || rings[0].length < 3) {
      return null;
    }
    return [rings];
  }
  if (geometry.type === "MultiPolygon") {
    if (!Array.isArray(geometry.coordinates)) {
      return null;
    }
    const valid: Position[][][] = [];
    for (const poly of geometry.coordinates) {
      if (Array.isArray(poly) && poly.length > 0 && poly[0].length >= 3) {
        valid.push(poly);
      }
    }
    return valid.length > 0 ? valid : null;
  }
  return null;
}

export function parseActiveHazards(
  input:
    | GeoJsonFeatureCollection
    | readonly (GeoJsonFeatureCollection | null | undefined)[]
    | null
    | undefined,
  includeInformationalKrb = false,
): ActiveHazard[] {
  if (!input) {
    return [];
  }
  const collections = Array.isArray(input) ? input : [input];
  const hazards: ActiveHazard[] = [];

  for (const collection of collections) {
    if (!collection || !Array.isArray(collection.features)) {
      continue;
    }
    for (let fIdx = 0; fIdx < collection.features.length; fIdx += 1) {
      const feature = collection.features[fIdx];
      const props = feature?.properties;
      if (!props) {
        continue;
      }
      const action = includeInformationalKrb && props.hazard_type === OFFICIAL_VOLCANO_KRB &&
        props.routing_action === "INFO_ONLY" ? "SOFT_PENALTY" : props.routing_action;
      if (action !== "HARD_BLOCK" && action !== "SOFT_PENALTY") {
        continue;
      }

      const rawPolygons = extractGeometryPolygons(feature.geometry);
      if (!rawPolygons) {
        continue;
      }

      const indexed: IndexedPolygon[] = [];
      let envelope: Aabb | null = null;
      for (const rings of rawPolygons) {
        const bounds = polygonAabb(rings);
        if (!bounds) {
          continue;
        }
        indexed.push({ aabb: bounds, rings, latitudeIndexes: rings.map(indexRingByLatitude) });
        envelope = envelope ? aabbUnion(envelope, bounds) : bounds;
      }
      if (!envelope || indexed.length === 0) {
        continue;
      }

      const rawPenalty = props.penalty_multiplier;
      const penaltyMultiplier =
        typeof rawPenalty === "number" && Number.isFinite(rawPenalty) && rawPenalty >= 1.0
          ? rawPenalty
          : DEFAULT_SOFT_PENALTY;
      const hazardType =
        typeof props.hazard_type === "string" && props.hazard_type.length > 0
          ? props.hazard_type
          : "HAZARD";
      const id =
        feature.id !== undefined && feature.id !== null && String(feature.id).length > 0
          ? String(feature.id)
          : `hazard-${hazards.length}-${fIdx}`;
      const title =
        typeof props.title === "string" && props.title.trim().length > 0
          ? props.title.trim()
          : hazardType;

      hazards.push({
        id,
        hazardType,
        krbLevel: hazardType === OFFICIAL_VOLCANO_KRB && typeof props.krb_level === "number"
          && Number.isInteger(props.krb_level) && props.krb_level >= 1 && props.krb_level <= 3
          ? props.krb_level
          : undefined,
        title,
        action,
        penaltyMultiplier,
        isSimulated: Boolean(props.is_simulated),
        envelope,
        polygons: indexed,
      });
    }
  }

  return hazards;
}

function cellCoord(value: number, min: number, span: number): number {
  if (span <= 0 || !Number.isFinite(span)) {
    return 0;
  }
  const scaled = ((value - min) / span) * GRID_DIM;
  if (!Number.isFinite(scaled) || scaled <= 0) {
    return 0;
  }
  return Math.min(GRID_DIM - 1, Math.floor(scaled));
}

export class HazardSpatialIndex {
  readonly bounds: Aabb;
  readonly hazards: readonly ActiveHazard[];
  private readonly cells: number[][];
  private readonly spanLng: number;
  private readonly spanLat: number;
  private readonly seenStamp: Uint32Array;
  private currentStamp = 0;

  private constructor(
    bounds: Aabb,
    hazards: readonly ActiveHazard[],
    cells: number[][],
  ) {
    this.bounds = bounds;
    this.hazards = hazards;
    this.cells = cells;
    this.spanLng = bounds.maxLng - bounds.minLng;
    this.spanLat = bounds.maxLat - bounds.minLat;
    this.seenStamp = new Uint32Array(hazards.length);
  }

  static build(hazards: readonly ActiveHazard[]): HazardSpatialIndex | null {
    if (hazards.length === 0) {
      return null;
    }
    let bounds = hazards[0].envelope;
    for (let i = 1; i < hazards.length; i += 1) {
      bounds = aabbUnion(bounds, hazards[i].envelope);
    }

    const spanLng = bounds.maxLng - bounds.minLng;
    const spanLat = bounds.maxLat - bounds.minLat;
    const cells: number[][] = Array.from({ length: GRID_DIM * GRID_DIM }, () => []);

    for (let hIdx = 0; hIdx < hazards.length; hIdx += 1) {
      const hazard = hazards[hIdx];
      for (let pIdx = 0; pIdx < hazard.polygons.length; pIdx += 1) {
        const polyAabb = hazard.polygons[pIdx].aabb;
        const x0 = cellCoord(polyAabb.minLng, bounds.minLng, spanLng);
        const x1 = cellCoord(polyAabb.maxLng, bounds.minLng, spanLng);
        const y0 = cellCoord(polyAabb.minLat, bounds.minLat, spanLat);
        const y1 = cellCoord(polyAabb.maxLat, bounds.minLat, spanLat);
        for (let cy = y0; cy <= y1; cy += 1) {
          const row = cy * GRID_DIM;
          for (let cx = x0; cx <= x1; cx += 1) {
            const cell = cells[row + cx];
            if (cell.length === 0 || cell[cell.length - 1] !== hIdx) {
              cell.push(hIdx);
            }
          }
        }
      }
    }

    return new HazardSpatialIndex(bounds, hazards, cells);
  }

  classifyPolylineCoords(
    coords: readonly Position[],
    minLng: number,
    minLat: number,
    maxLng: number,
    maxLat: number,
    downgradedHardBlockIds?: ReadonlySet<string>,
    escapePenaltyMultiplier = 100.0,
    strictEgress = false,
  ): PolylineHazardClassification {
    const b = this.bounds;
    if (
      minLng > b.maxLng ||
      maxLng < b.minLng ||
      minLat > b.maxLat ||
      maxLat < b.minLat
    ) {
      return {
        action: "CLEAR",
        multiplier: 1.0,
        primaryHazardId: null,
        primaryHazardTitle: null,
      };
    }

    const x0 = cellCoord(minLng, b.minLng, this.spanLng);
    const x1 = cellCoord(maxLng, b.minLng, this.spanLng);
    const y0 = cellCoord(minLat, b.minLat, this.spanLat);
    const y1 = cellCoord(maxLat, b.minLat, this.spanLat);

    const state: PolylineHazardClassification = {
      action: "CLEAR",
      multiplier: 1.0,
      primaryHazardId: null,
      primaryHazardTitle: null,
    };

    const multiCell = x0 !== x1 || y0 !== y1;
    let stamp = 0;
    if (multiCell) {
      this.currentStamp += 1;
      if (this.currentStamp === 0xffffffff) {
        this.seenStamp.fill(0);
        this.currentStamp = 1;
      }
      stamp = this.currentStamp;
    }

    const evaluateHazard = (hIdx: number): boolean => {
      const hazard = this.hazards[hIdx];
      const env = hazard.envelope;
      if (
        minLng > env.maxLng ||
        maxLng < env.minLng ||
        minLat > env.maxLat ||
        maxLat < env.minLat
      ) {
        return false;
      }
      let hit = false;
      let egressDirections = 3;
      const strictExit = strictEgress && downgradedHardBlockIds?.has(hazard.id);
      for (let pIdx = 0; pIdx < hazard.polygons.length; pIdx += 1) {
        const poly = hazard.polygons[pIdx];
        const pa = poly.aabb;
        if (
          minLng <= pa.maxLng &&
          maxLng >= pa.minLng &&
          minLat <= pa.maxLat &&
          maxLat >= pa.minLat &&
          polylineIntersectsPolygon(coords, poly.rings, poly.latitudeIndexes)
        ) {
          hit = true;
          if (!strictExit) break;
          egressDirections &= getOutwardDirections(coords, poly);
        }
      }
      if (!hit) {
        return false;
      }

      if (hazard.action === "HARD_BLOCK") {
        if (downgradedHardBlockIds && downgradedHardBlockIds.has(hazard.id)) {
          if (strictExit) {
            state.egressDirections = (state.egressDirections ?? 3) & egressDirections;
          } else if (hazard.hazardType === OFFICIAL_VOLCANO_KRB) {
            const [fromLng, fromLat] = coords[0];
            const [toLng, toLat] = coords[coords.length - 1];
            const fromInside = hazard.polygons.some((polygon) => containsPoint(polygon, fromLat, fromLng));
            const toInside = hazard.polygons.some((polygon) => containsPoint(polygon, toLat, toLng));
            state.egressDirections = (state.egressDirections ?? 3) & (Number(fromInside) | (Number(toInside) << 1));
          }
          if (state.action !== "HARD_BLOCK") {
            if (escapePenaltyMultiplier >= state.multiplier || state.action === "CLEAR") {
              state.multiplier = Math.max(state.multiplier, escapePenaltyMultiplier);
              state.action = "ESCAPE_DOWNGRADED";
              state.primaryHazardId = hazard.id;
              state.primaryHazardTitle = hazard.title;
            }
          }
          return false;
        }
        state.action = "HARD_BLOCK";
        state.multiplier = Number.POSITIVE_INFINITY;
        state.primaryHazardId = hazard.id;
        state.primaryHazardTitle = hazard.title;
        return true;
      }

      if (state.action !== "HARD_BLOCK") {
        const nextMult = hazard.penaltyMultiplier;
        if (state.action === "CLEAR") {
          state.action = "SOFT_PENALTY";
          state.multiplier = nextMult;
          state.primaryHazardId = hazard.id;
          state.primaryHazardTitle = hazard.title;
        } else if (state.action === "SOFT_PENALTY") {
          if (nextMult > state.multiplier) {
            state.multiplier = nextMult;
            state.primaryHazardId = hazard.id;
            state.primaryHazardTitle = hazard.title;
          }
        } else if (state.action === "ESCAPE_DOWNGRADED" && nextMult > state.multiplier) {
          state.multiplier = nextMult;
        }
      }
      return false;
    };

    if (!multiCell) {
      const cell = this.cells[y0 * GRID_DIM + x0];
      for (let i = 0; i < cell.length; i += 1) {
        if (evaluateHazard(cell[i])) {
          break;
        }
      }
    } else {
      for (let cy = y0; cy <= y1; cy += 1) {
        const row = cy * GRID_DIM;
        for (let cx = x0; cx <= x1; cx += 1) {
          const cell = this.cells[row + cx];
          for (let i = 0; i < cell.length; i += 1) {
            const hIdx = cell[i];
            if (this.seenStamp[hIdx] === stamp) {
              continue;
            }
            this.seenStamp[hIdx] = stamp;
            if (evaluateHazard(hIdx)) {
              return state;
            }
          }
        }
      }
    }

    return state;
  }
}

const BOUNDARY_EPS_DEG = 1e-9;

function pointToSegmentDistSq(
  px: number,
  py: number,
  ax: number,
  ay: number,
  bx: number,
  by: number,
): number {
  const dx = bx - ax;
  const dy = by - ay;
  const lenSq = dx * dx + dy * dy;
  if (lenSq === 0) {
    const ex = px - ax;
    const ey = py - ay;
    return ex * ex + ey * ey;
  }
  const t = Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / lenSq));
  const projX = ax + t * dx;
  const projY = ay + t * dy;
  const ex = px - projX;
  const ey = py - projY;
  return ex * ex + ey * ey;
}

export function pointOnPolygonBoundary(
  lat: number,
  lng: number,
  rings: readonly (readonly Position[])[],
  epsDeg = BOUNDARY_EPS_DEG,
): boolean {
  if (!Number.isFinite(lat) || !Number.isFinite(lng) || rings.length === 0) {
    return false;
  }
  const epsSq = epsDeg * epsDeg;
  for (let r = 0; r < rings.length; r += 1) {
    const ring = rings[r];
    if (ring.length < 2) {
      continue;
    }
    for (let i = 0, j = ring.length - 1; i < ring.length; j = i, i += 1) {
      const a = ring[j];
      const b = ring[i];
      if (pointToSegmentDistSq(lng, lat, a[0], a[1], b[0], b[1]) <= epsSq) {
        return true;
      }
    }
  }
  return false;
}

export function findContainingHardBlockIds(
  lat: number,
  lng: number,
  hazards: readonly ActiveHazard[],
): string[] {
  return findContainingHazardIds(lat, lng, hazards, true);
}

export function findContainingHazardIds(
  lat: number,
  lng: number,
  hazards: readonly ActiveHazard[],
  hardBlocksOnly = false,
): string[] {
  if (!Number.isFinite(lat) || !Number.isFinite(lng) || hazards.length === 0) {
    return [];
  }
  const ids: string[] = [];
  for (let i = 0; i < hazards.length; i += 1) {
    const hazard = hazards[i];
    if (hardBlocksOnly && hazard.action !== "HARD_BLOCK") continue;
    const env = hazard.envelope;
    if (
      lng < env.minLng - BOUNDARY_EPS_DEG ||
      lng > env.maxLng + BOUNDARY_EPS_DEG ||
      lat < env.minLat - BOUNDARY_EPS_DEG ||
      lat > env.maxLat + BOUNDARY_EPS_DEG
    ) {
      continue;
    }
    if (hazard.polygons.some((polygon) => containsPoint(polygon, lat, lng))) {
      ids.push(hazard.id);
    }
  }
  return ids;
}

function getOutwardDirections(coords: readonly Position[], polygon: IndexedPolygon): number {
  let fromInside = containsPoint(polygon, coords[0][1], coords[0][0]);
  let directions = 3;
  for (let i = 1; i < coords.length; i += 1) {
    const from = coords[i - 1];
    const to = coords[i];
    if (from[0] === to[0] && from[1] === to[1]) continue;
    const toInside = containsPoint(polygon, to[1], to[0]);
    const maxContacts = Number(fromInside !== toInside);
    let contacts = 0;
    for (let ringIndex = 0; ringIndex < polygon.rings.length; ringIndex += 1) {
      const ring = polygon.rings[ringIndex];
      const latitudeIndex = polygon.latitudeIndexes[ringIndex];
      if (!latitudeIndex) {
        for (let j = 1; j < ring.length; j += 1) {
          if (segmentsCross(from, to, ring[j - 1], ring[j]) && ++contacts > maxContacts) return 0;
        }
        continue;
      }
      const slack = 1e-6 * Math.max(latitudeIndex.maxSpan, Math.abs(from[0] - to[0]), Math.abs(from[1] - to[1]));
      const first = latitudeBin(Math.min(from[1], to[1]) - slack, latitudeIndex);
      const last = latitudeBin(Math.max(from[1], to[1]) + slack, latitudeIndex);
      const visited = new Set<number>();
      for (let bin = first; bin <= last; bin += 1) {
        for (const j of latitudeIndex.bins[bin]) {
          if (visited.has(j)) continue;
          visited.add(j);
          if (segmentsCross(from, to, ring[j], ring[j + 1]) && ++contacts > maxContacts) return 0;
        }
      }
    }
    if (fromInside !== toInside) {
      directions &= fromInside ? 1 : 2;
      if (directions === 0) return 0;
    }
    fromInside = toInside;
  }
  return directions;
}

function containsPoint(polygon: IndexedPolygon, lat: number, lng: number): boolean {
  const bounds = polygon.aabb;
  return lng >= bounds.minLng - BOUNDARY_EPS_DEG &&
    lng <= bounds.maxLng + BOUNDARY_EPS_DEG &&
    lat >= bounds.minLat - BOUNDARY_EPS_DEG &&
    lat <= bounds.maxLat + BOUNDARY_EPS_DEG &&
    (pointInPolygon(lat, lng, polygon.rings, polygon.latitudeIndexes) ||
      pointOnPolygonBoundary(lat, lng, polygon.rings));
}
