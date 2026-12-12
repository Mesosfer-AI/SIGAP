import type {
  CandidateShelterRoute,
  EvacuationPlanResponse,
  Position,
  RoadGraph,
  RoutePath,
  RouteStep,
  ShelterItem,
  TurnManeuver,
  ZoneExitPlan,
} from "../types/models";
import {
  type ActiveHazard,
  HazardSpatialIndex,
  bearingDeg,
  equirectangularDistanceM,
  findContainingHazardIds,
  findContainingHardBlockIds,
  haversineDistanceM,
  OFFICIAL_VOLCANO_KRB,
} from "./geometry";

const NODE_GRID_DIM = 64;
const DEG_TO_RAD = Math.PI / 180;
const ESCAPE_PENALTY_MULTIPLIER = 100.0;
const EDGE_ACTION_CLEAR = 0;
const EDGE_ACTION_SOFT_PENALTY = 1;
const EDGE_ACTION_HARD_BLOCK = 2;
const EDGE_ACTION_ESCAPE_DOWNGRADED = 3;

export interface CompiledRoadGraph {
  regionId: string;
  version: string;
  maxSpeedMps: number;
  admissibleMaxSpeedMps: number;
  nodeCount: number;
  edgeCount: number;
  nodeIds: Float64Array;
  nodeLats: Float64Array;
  nodeLngs: Float64Array;
  nodeIdToIndex: Map<number, number>;
  shelterIdToNodeIndex: Map<string, number>;
  adjHead: Int32Array;
  adjTo: Int32Array;
  adjEdge: Int32Array;
  adjDir: Uint8Array;
  adjNext: Int32Array;
  edgeIds: string[];
  edgeIdToIndex: Map<string, number>;
  edgeNames: string[];
  edgeHighwayTypes: string[];
  edgeLengthM: Float64Array;
  edgeBaseCostSec: Float64Array;
  edgeCoords: Position[][];
  edgeAabbs: Float64Array;
  edgeMultipliers: Float64Array;
  edgeBlockActions: Uint8Array;
  edgeBlockHazardIds: (string | null)[];
  edgeBlockHazardTitles: (string | null)[];
  edgeDirections: Uint8Array;
  nodeGridBounds: {
    minLng: number;
    minLat: number;
    maxLng: number;
    maxLat: number;
    spanLng: number;
    spanLat: number;
  };
  nodeGridCells: Int32Array[];
}

export interface HazardApplicationStats {
  blockedEdgesCount: number;
  penalizedEdgesCount: number;
}

export interface EvacuationRouteOptions {
  startLat: number;
  startLng: number;
  maxStartSnapDistanceM?: number;
  shelters: readonly ShelterItem[];
  targetShelterId?: string | null;
  previousEdgeIds?: readonly string[];
  closedPoskoEdgeIds?: readonly string[];
  topK?: number;
}

export type ZoneExitRouteOptions = Pick<EvacuationRouteOptions,
  "startLat" | "startLng" | "maxStartSnapDistanceM" | "previousEdgeIds" | "closedPoskoEdgeIds"
> & { bounds: readonly [number, number, number, number]; site?: RouteDestination };

type RouteDestination = Pick<ShelterItem, "name" | "lat" | "lng">;

class BinaryMinHeap {
  private nodes: Int32Array;
  private keys: Float64Array;
  size = 0;

  constructor(initialCapacity = 1024) {
    const cap = Math.max(64, initialCapacity);
    this.nodes = new Int32Array(cap);
    this.keys = new Float64Array(cap);
  }

  private grow(): void {
    const nextCap = this.nodes.length * 2;
    const nextNodes = new Int32Array(nextCap);
    const nextKeys = new Float64Array(nextCap);
    nextNodes.set(this.nodes);
    nextKeys.set(this.keys);
    this.nodes = nextNodes;
    this.keys = nextKeys;
  }

  push(nodeIdx: number, key: number): void {
    if (this.size >= this.nodes.length) {
      this.grow();
    }
    let idx = this.size;
    this.size += 1;
    const nodes = this.nodes;
    const keys = this.keys;
    while (idx > 0) {
      const parent = (idx - 1) >> 1;
      if (keys[parent] <= key) {
        break;
      }
      nodes[idx] = nodes[parent];
      keys[idx] = keys[parent];
      idx = parent;
    }
    nodes[idx] = nodeIdx;
    keys[idx] = key;
  }

  popNode(): number {
    const top = this.nodes[0];
    this.size -= 1;
    if (this.size === 0) {
      return top;
    }
    const lastNode = this.nodes[this.size];
    const lastKey = this.keys[this.size];
    const nodes = this.nodes;
    const keys = this.keys;
    const half = this.size >> 1;
    let idx = 0;

    while (idx < half) {
      let child = (idx << 1) + 1;
      const right = child + 1;
      if (right < this.size && keys[right] < keys[child]) {
        child = right;
      }
      if (lastKey <= keys[child]) {
        break;
      }
      nodes[idx] = nodes[child];
      keys[idx] = keys[child];
      idx = child;
    }
    nodes[idx] = lastNode;
    keys[idx] = lastKey;
    return top;
  }

  peekKey(): number {
    return this.keys[0];
  }
}

function clampGridCell(value: number, min: number, span: number): number {
  if (span <= 0 || !Number.isFinite(span)) {
    return 0;
  }
  const scaled = ((value - min) / span) * NODE_GRID_DIM;
  if (!Number.isFinite(scaled) || scaled <= 0) {
    return 0;
  }
  return Math.min(NODE_GRID_DIM - 1, Math.floor(scaled));
}

export function compileRoadGraph(graph: RoadGraph): CompiledRoadGraph {
  const nodeCount = graph.nodes.length;
  const edgeCount = graph.edges.length;

  const nodeIds = new Float64Array(nodeCount);
  const nodeLats = new Float64Array(nodeCount);
  const nodeLngs = new Float64Array(nodeCount);
  const nodeIdToIndex = new Map<number, number>();
  const shelterIdToNodeIndex = new Map<string, number>();

  let minLng = Number.POSITIVE_INFINITY;
  let maxLng = Number.NEGATIVE_INFINITY;
  let minLat = Number.POSITIVE_INFINITY;
  let maxLat = Number.NEGATIVE_INFINITY;

  for (let i = 0; i < nodeCount; i += 1) {
    const node = graph.nodes[i];
    nodeIds[i] = node.id;
    nodeLats[i] = node.lat;
    nodeLngs[i] = node.lng;
    nodeIdToIndex.set(node.id, i);
    if (node.shelter_id) {
      shelterIdToNodeIndex.set(node.shelter_id, i);
    }
    if (node.lng < minLng) minLng = node.lng;
    if (node.lng > maxLng) maxLng = node.lng;
    if (node.lat < minLat) minLat = node.lat;
    if (node.lat > maxLat) maxLat = node.lat;
  }

  if (!Number.isFinite(minLng)) {
    minLng = 0;
    maxLng = 0;
    minLat = 0;
    maxLat = 0;
  }

  const spanLng = maxLng - minLng;
  const spanLat = maxLat - minLat;
  const rawBuckets: number[][] = Array.from(
    { length: NODE_GRID_DIM * NODE_GRID_DIM },
    () => [],
  );
  for (let i = 0; i < nodeCount; i += 1) {
    const cx = clampGridCell(nodeLngs[i], minLng, spanLng);
    const cy = clampGridCell(nodeLats[i], minLat, spanLat);
    rawBuckets[cy * NODE_GRID_DIM + cx].push(i);
  }
  const nodeGridCells = rawBuckets.map((bucket) => Int32Array.from(bucket));

  // Count directed half-edges so flat adjacency arrays allocate once.
  let directedCount = 0;
  for (let e = 0; e < edgeCount; e += 1) {
    const edge = graph.edges[e];
    if (nodeIdToIndex.has(edge.from) && nodeIdToIndex.has(edge.to)) {
      directedCount += edge.bidirectional === false ? 1 : 2;
    }
  }

  const adjHead = new Int32Array(nodeCount);
  adjHead.fill(-1);
  const adjTo = new Int32Array(directedCount);
  const adjEdge = new Int32Array(directedCount);
  const adjDir = new Uint8Array(directedCount);
  const adjNext = new Int32Array(directedCount);

  const edgeIds = new Array<string>(edgeCount);
  const edgeIdToIndex = new Map<string, number>();
  const edgeNames = new Array<string>(edgeCount);
  const edgeHighwayTypes = new Array<string>(edgeCount);
  const edgeLengthM = new Float64Array(edgeCount);
  const edgeBaseCostSec = new Float64Array(edgeCount);
  const edgeCoords = new Array<Position[]>(edgeCount);
  const edgeAabbs = new Float64Array(edgeCount * 4);
  const edgeMultipliers = new Float64Array(edgeCount);
  edgeMultipliers.fill(1.0);
  const edgeBlockActions = new Uint8Array(edgeCount);
  const edgeBlockHazardIds = new Array<string | null>(edgeCount).fill(null);
  const edgeBlockHazardTitles = new Array<string | null>(edgeCount).fill(null);
  const edgeDirections = new Uint8Array(edgeCount).fill(3);

  let maxSpeedMps =
    Number.isFinite(graph.max_speed_mps) && graph.max_speed_mps > 0
      ? graph.max_speed_mps
      : 16.7;
  let admissibleMaxSpeedMps = maxSpeedMps;

  let cursor = 0;
  for (let e = 0; e < edgeCount; e += 1) {
    const edge = graph.edges[e];
    edgeIds[e] = edge.id;
    edgeIdToIndex.set(edge.id, e);
    edgeNames[e] = edge.name ?? "";
    edgeHighwayTypes[e] = edge.highway_type ?? "";

    const fromIdx = nodeIdToIndex.get(edge.from);
    const toIdx = nodeIdToIndex.get(edge.to);

    const speed =
      Number.isFinite(edge.speed_mps) && edge.speed_mps > 0.1
        ? edge.speed_mps
        : 5.0;
    if (speed > maxSpeedMps) {
      maxSpeedMps = speed;
    }

    let lengthM =
      Number.isFinite(edge.length_m) && edge.length_m > 0 ? edge.length_m : 0;
    let coords: Position[] = Array.isArray(edge.coordinates) ? edge.coordinates : [];

    if (fromIdx !== undefined && toIdx !== undefined) {
      if (coords.length < 2) {
        coords = [
          [nodeLngs[fromIdx], nodeLats[fromIdx]],
          [nodeLngs[toIdx], nodeLats[toIdx]],
        ];
      }
      const straightM = equirectangularDistanceM(
        nodeLats[fromIdx],
        nodeLngs[fromIdx],
        nodeLats[toIdx],
        nodeLngs[toIdx],
      );
      if (lengthM <= 0) {
        lengthM = Math.max(1, straightM);
      }
      const baseCostSec = lengthM / speed;
      edgeLengthM[e] = lengthM;
      edgeBaseCostSec[e] = baseCostSec;

      if (baseCostSec > 0 && straightM > 0) {
        const effectiveSpeed = straightM / baseCostSec;
        if (Number.isFinite(effectiveSpeed) && effectiveSpeed > admissibleMaxSpeedMps) {
          admissibleMaxSpeedMps = Math.min(effectiveSpeed * 1.001, 100);
        }
      }

      adjTo[cursor] = toIdx;
      adjEdge[cursor] = e;
      adjDir[cursor] = 0;
      adjNext[cursor] = adjHead[fromIdx];
      adjHead[fromIdx] = cursor;
      cursor += 1;

      if (edge.bidirectional !== false) {
        adjTo[cursor] = fromIdx;
        adjEdge[cursor] = e;
        adjDir[cursor] = 1;
        adjNext[cursor] = adjHead[toIdx];
        adjHead[toIdx] = cursor;
        cursor += 1;
      }
    } else {
      edgeLengthM[e] = lengthM;
      edgeBaseCostSec[e] = lengthM > 0 ? lengthM / speed : Number.POSITIVE_INFINITY;
    }

    edgeCoords[e] = coords;
    const baseOffset = e * 4;
    if (coords.length > 0) {
      let eMinLng = coords[0][0];
      let eMaxLng = coords[0][0];
      let eMinLat = coords[0][1];
      let eMaxLat = coords[0][1];
      for (let p = 1; p < coords.length; p += 1) {
        const lng = coords[p][0];
        const lat = coords[p][1];
        if (lng < eMinLng) eMinLng = lng;
        if (lng > eMaxLng) eMaxLng = lng;
        if (lat < eMinLat) eMinLat = lat;
        if (lat > eMaxLat) eMaxLat = lat;
      }
      edgeAabbs[baseOffset] = eMinLng;
      edgeAabbs[baseOffset + 1] = eMinLat;
      edgeAabbs[baseOffset + 2] = eMaxLng;
      edgeAabbs[baseOffset + 3] = eMaxLat;
    } else {
      edgeAabbs[baseOffset] = Number.NaN;
    }
  }

  return {
    regionId: graph.region_id,
    version: graph.version,
    maxSpeedMps,
    admissibleMaxSpeedMps: Math.max(admissibleMaxSpeedMps, maxSpeedMps),
    nodeCount,
    edgeCount,
    nodeIds,
    nodeLats,
    nodeLngs,
    nodeIdToIndex,
    shelterIdToNodeIndex,
    adjHead,
    adjTo,
    adjEdge,
    adjDir,
    adjNext,
    edgeIds,
    edgeIdToIndex,
    edgeNames,
    edgeHighwayTypes,
    edgeLengthM,
    edgeBaseCostSec,
    edgeCoords,
    edgeAabbs,
    edgeMultipliers,
    edgeBlockActions,
    edgeBlockHazardIds,
    edgeBlockHazardTitles,
    edgeDirections,
    nodeGridBounds: { minLng, minLat, maxLng, maxLat, spanLng, spanLat },
    nodeGridCells,
  };
}

export interface SnappedNode {
  nodeIndex: number;
  nodeId: number;
  distanceM: number;
}

export function snapNearestNode(
  compiled: CompiledRoadGraph,
  lat: number,
  lng: number,
): SnappedNode | null {
  if (compiled.nodeCount === 0 || !Number.isFinite(lat) || !Number.isFinite(lng)) {
    return null;
  }

  const bounds = compiled.nodeGridBounds;
  const cx0 = clampGridCell(lng, bounds.minLng, bounds.spanLng);
  const cy0 = clampGridCell(lat, bounds.minLat, bounds.spanLat);
  const nodeLats = compiled.nodeLats;
  const nodeLngs = compiled.nodeLngs;
  const cells = compiled.nodeGridCells;

  let bestIdx = -1;
  let bestDistM = Number.POSITIVE_INFINITY;

  const inspectCell = (cx: number, cy: number): void => {
    const bucket = cells[cy * NODE_GRID_DIM + cx];
    for (let i = 0; i < bucket.length; i += 1) {
      const idx = bucket[i];
      const d = haversineDistanceM(lat, lng, nodeLats[idx], nodeLngs[idx]);
      if (d < bestDistM) {
        bestDistM = d;
        bestIdx = idx;
      }
    }
  };

  for (let r = 0; r < NODE_GRID_DIM; r += 1) {
    const minX = Math.max(0, cx0 - r);
    const maxX = Math.min(NODE_GRID_DIM - 1, cx0 + r);
    const minY = Math.max(0, cy0 - r);
    const maxY = Math.min(NODE_GRID_DIM - 1, cy0 + r);

    if (r === 0) {
      inspectCell(cx0, cy0);
    } else {
      const topY = cy0 - r;
      const bottomY = cy0 + r;
      for (let x = minX; x <= maxX; x += 1) {
        if (topY >= 0) inspectCell(x, topY);
        if (bottomY < NODE_GRID_DIM) inspectCell(x, bottomY);
      }
      const sideStartY = topY >= 0 ? topY + 1 : 0;
      const sideEndY = bottomY < NODE_GRID_DIM ? bottomY - 1 : NODE_GRID_DIM - 1;
      for (let y = sideStartY; y <= sideEndY; y += 1) {
        if (cx0 - r >= 0) inspectCell(cx0 - r, y);
        if (cx0 + r < NODE_GRID_DIM) inspectCell(cx0 + r, y);
      }
    }

    if (bestIdx >= 0 && Number.isFinite(bestDistM)) {
      const dLat = bestDistM / 110_574;
      const extremeLat = Math.abs(lat) + dLat;
      let reqMinX = 0;
      let reqMaxX = NODE_GRID_DIM - 1;
      let reqMinY = 0;
      let reqMaxY = NODE_GRID_DIM - 1;

      if (dLat < 45 && extremeLat < 85) {
        const minCos = Math.min(
          Math.cos(lat * DEG_TO_RAD),
          Math.cos(extremeLat * DEG_TO_RAD),
        );
        const dLng = (bestDistM * 1.02) / (111_320 * Math.max(0.01, minCos));
        reqMinX = clampGridCell(lng - dLng, bounds.minLng, bounds.spanLng);
        reqMaxX = clampGridCell(lng + dLng, bounds.minLng, bounds.spanLng);
        reqMinY = clampGridCell(lat - dLat, bounds.minLat, bounds.spanLat);
        reqMaxY = clampGridCell(lat + dLat, bounds.minLat, bounds.spanLat);
      }

      if (minX <= reqMinX && maxX >= reqMaxX && minY <= reqMinY && maxY >= reqMaxY) {
        break;
      }
    }
  }

  if (bestIdx < 0) {
    return null;
  }

  return {
    nodeIndex: bestIdx,
    nodeId: compiled.nodeIds[bestIdx],
    distanceM: bestDistM,
  };
}

export function applyHazardsToGraph(
  compiled: CompiledRoadGraph,
  hazards: readonly ActiveHazard[],
  downgradedHardBlockIds?: ReadonlySet<string>,
  strictEgress = false,
): HazardApplicationStats {
  const edgeCount = compiled.edgeCount;
  const edgeMultipliers = compiled.edgeMultipliers;
  const edgeBlockActions = compiled.edgeBlockActions;
  const edgeBlockHazardIds = compiled.edgeBlockHazardIds;
  const edgeBlockHazardTitles = compiled.edgeBlockHazardTitles;
  const edgeDirections = compiled.edgeDirections;
  edgeDirections.fill(3);

  if (hazards.length === 0) {
    edgeMultipliers.fill(1.0);
    edgeBlockActions.fill(EDGE_ACTION_CLEAR);
    edgeBlockHazardIds.fill(null);
    edgeBlockHazardTitles.fill(null);
    return { blockedEdgesCount: 0, penalizedEdgesCount: 0 };
  }

  const index = HazardSpatialIndex.build(hazards);
  if (!index) {
    edgeMultipliers.fill(1.0);
    edgeBlockActions.fill(EDGE_ACTION_CLEAR);
    edgeBlockHazardIds.fill(null);
    edgeBlockHazardTitles.fill(null);
    return { blockedEdgesCount: 0, penalizedEdgesCount: 0 };
  }

  const edgeCoords = compiled.edgeCoords;
  const edgeAabbs = compiled.edgeAabbs;
  const b = index.bounds;
  let blockedEdgesCount = 0;
  let penalizedEdgesCount = 0;

  for (let e = 0; e < edgeCount; e += 1) {
    const off = e * 4;
    const minLng = edgeAabbs[off];
    if (!Number.isFinite(minLng)) {
      edgeMultipliers[e] = 1.0;
      edgeBlockActions[e] = EDGE_ACTION_CLEAR;
      edgeBlockHazardIds[e] = null;
      edgeBlockHazardTitles[e] = null;
      continue;
    }
    const minLat = edgeAabbs[off + 1];
    const maxLng = edgeAabbs[off + 2];
    const maxLat = edgeAabbs[off + 3];

    if (
      minLng > b.maxLng ||
      maxLng < b.minLng ||
      minLat > b.maxLat ||
      maxLat < b.minLat
    ) {
      edgeMultipliers[e] = 1.0;
      edgeBlockActions[e] = EDGE_ACTION_CLEAR;
      edgeBlockHazardIds[e] = null;
      edgeBlockHazardTitles[e] = null;
      continue;
    }

    const result = index.classifyPolylineCoords(
      edgeCoords[e],
      minLng,
      minLat,
      maxLng,
      maxLat,
      downgradedHardBlockIds,
      ESCAPE_PENALTY_MULTIPLIER,
      strictEgress,
    );

    edgeDirections[e] = result.egressDirections ?? 3;
    edgeMultipliers[e] = edgeDirections[e] === 0 ? Number.POSITIVE_INFINITY : result.multiplier;
    edgeBlockHazardIds[e] = result.primaryHazardId;
    edgeBlockHazardTitles[e] = result.primaryHazardTitle;

    if (result.action === "HARD_BLOCK" || edgeDirections[e] === 0) {
      edgeBlockActions[e] = EDGE_ACTION_HARD_BLOCK;
      blockedEdgesCount += 1;
    } else if (result.action === "SOFT_PENALTY") {
      edgeBlockActions[e] = EDGE_ACTION_SOFT_PENALTY;
      penalizedEdgesCount += 1;
    } else if (result.action === "ESCAPE_DOWNGRADED") {
      edgeBlockActions[e] = EDGE_ACTION_ESCAPE_DOWNGRADED;
      penalizedEdgesCount += 1;
    } else {
      edgeBlockActions[e] = EDGE_ACTION_CLEAR;
    }
  }

  return { blockedEdgesCount, penalizedEdgesCount };
}

function normalizeSignedAngle(angle: number): number {
  let wrapped = ((angle + 180) % 360 + 360) % 360 - 180;
  if (wrapped <= -180) {
    wrapped += 360;
  }
  return wrapped;
}

function classifyTurnManeuver(deltaDeg: number): TurnManeuver {
  const absDelta = Math.abs(deltaDeg);
  if (absDelta <= 20) return "straight";
  if (absDelta > 165) return "u_turn";
  if (deltaDeg > 0) {
    if (absDelta <= 55) return "slight_right";
    if (absDelta <= 135) return "right";
    return "sharp_right";
  }
  if (absDelta <= 55) return "slight_left";
  if (absDelta <= 135) return "left";
  return "sharp_left";
}

function formatDistanceId(distanceM: number): string {
  if (distanceM >= 1000) {
    const km = (distanceM / 1000).toFixed(1).replace(".", ",");
    return `${km} km`;
  }
  return `${Math.max(10, Math.round(distanceM / 10) * 10)} m`;
}

export function formatStepInstruction(
  maneuver: TurnManeuver,
  roadName: string,
  distanceM?: number,
): string {
  const distance = distanceM === undefined ? "" : ` sejauh ${formatDistanceId(distanceM)}`;
  const label = roadName || "jalan lokal";
  switch (maneuver) {
    case "depart":
      return `Mulai perjalanan melalui ${label}${distance}`;
    case "straight":
      return `Lurus mengikuti ${label}${distance}`;
    case "slight_left":
      return `Belok sedikit ke kiri menuju ${label}${distance}`;
    case "left":
      return `Belok kiri ke ${label}${distance}`;
    case "sharp_left":
      return `Belok tajam ke kiri ke ${label}${distance}`;
    case "slight_right":
      return `Belok sedikit ke kanan menuju ${label}${distance}`;
    case "right":
      return `Belok kanan ke ${label}${distance}`;
    case "sharp_right":
      return `Belok tajam ke kanan ke ${label}${distance}`;
    case "u_turn":
      return `Putar balik menuju ${label}${distance}`;
    case "arrive":
      return `Tiba di tujuan: ${label}`;
  }
}

function orientedEdgeCoords(coords: Position[], dir: number): Position[] {
  if (dir === 0) {
    return coords;
  }
  const reversed = new Array<Position>(coords.length);
  for (let i = 0; i < coords.length; i += 1) {
    reversed[i] = coords[coords.length - 1 - i];
  }
  return reversed;
}

function segmentStartBearing(coords: Position[]): number | null {
  for (let i = 0; i < coords.length - 1; i += 1) {
    const a = coords[i];
    const b = coords[i + 1];
    if (a[0] !== b[0] || a[1] !== b[1]) {
      return bearingDeg(a[1], a[0], b[1], b[0]);
    }
  }
  return null;
}

function segmentEndBearing(coords: Position[]): number | null {
  for (let i = coords.length - 1; i > 0; i -= 1) {
    const a = coords[i - 1];
    const b = coords[i];
    if (a[0] !== b[0] || a[1] !== b[1]) {
      return bearingDeg(a[1], a[0], b[1], b[0]);
    }
  }
  return null;
}

interface RawStepSegment {
  coordinateIndex: number;
  maneuver: TurnManeuver;
  roadName: string;
  distanceM: number;
  durationSec: number;
  location: Position;
  traversesSoftPenalty: boolean;
}

export function buildTurnSteps(
  compiled: CompiledRoadGraph,
  traversedEdges: readonly { edgeIdx: number; dir: number }[],
  shelter: RouteDestination,
): {
  steps: RouteStep[];
  coordinates: Position[];
  distanceM: number;
  etaSeconds: number;
  traversesSoftPenalty: boolean;
  softPenaltyHazardTitles: string[];
} {
  const coordinates: Position[] = [];
  const rawSteps: RawStepSegment[] = [];
  const softTitles = new Set<string>();

  let totalDistanceM = 0;
  let totalDurationSec = 0;
  let routeSoftPenalty = false;
  let prevExitBearing: number | null = null;

  for (let i = 0; i < traversedEdges.length; i += 1) {
    const { edgeIdx, dir } = traversedEdges[i];
    const edgeLength = compiled.edgeLengthM[edgeIdx];
    const edgeDur = compiled.edgeBaseCostSec[edgeIdx];
    const edgeName = compiled.edgeNames[edgeIdx].trim();
    const displayRoadName = edgeName || "Jalan Lokal";
    const action = compiled.edgeBlockActions[edgeIdx];
    const isSoft = action === EDGE_ACTION_SOFT_PENALTY;
    if (isSoft) {
      routeSoftPenalty = true;
      const hazardTitle = compiled.edgeBlockHazardTitles[edgeIdx];
      if (hazardTitle) {
        softTitles.add(hazardTitle);
      }
    }

    totalDistanceM += edgeLength;
    totalDurationSec += edgeDur;

    const coords = orientedEdgeCoords(compiled.edgeCoords[edgeIdx], dir);
    const last = coordinates.at(-1);
    const first = coords[0];
    const coordinateIndex = last && first && last[0] === first[0] && last[1] === first[1]
      ? coordinates.length - 1 : coordinates.length;
    for (let p = 0; p < coords.length; p += 1) {
      const pt = coords[p];
      if (coordinates.length === 0) {
        coordinates.push([pt[0], pt[1]]);
      } else {
        const last = coordinates[coordinates.length - 1];
        if (last[0] !== pt[0] || last[1] !== pt[1]) {
          coordinates.push([pt[0], pt[1]]);
        }
      }
    }

    const entryBearing = segmentStartBearing(coords);
    const exitBearing = segmentEndBearing(coords);
    const stepLocation: Position =
      coords.length > 0 ? [coords[0][0], coords[0][1]] : [shelter.lng, shelter.lat];

    if (rawSteps.length === 0) {
      rawSteps.push({
        coordinateIndex,
        maneuver: "depart",
        roadName: displayRoadName,
        distanceM: edgeLength,
        durationSec: edgeDur,
        location: stepLocation,
        traversesSoftPenalty: isSoft,
      });
    } else {
      const prevStep = rawSteps[rawSteps.length - 1];
      const delta =
        prevExitBearing !== null && entryBearing !== null
          ? normalizeSignedAngle(entryBearing - prevExitBearing)
          : 0;
      const maneuver = classifyTurnManeuver(delta);
      const sameNamedRoad =
        edgeName.length > 0 &&
        prevStep.roadName === displayRoadName &&
        Math.abs(delta) <= 45;
      const sameUnnamedStraight =
        edgeName.length === 0 &&
        prevStep.roadName === "Jalan Lokal" &&
        Math.abs(delta) <= 30;

      if (sameNamedRoad || sameUnnamedStraight) {
        prevStep.distanceM += edgeLength;
        prevStep.durationSec += edgeDur;
        prevStep.traversesSoftPenalty = prevStep.traversesSoftPenalty || isSoft;
      } else {
        rawSteps.push({
          coordinateIndex,
          maneuver,
          roadName: displayRoadName,
          distanceM: edgeLength,
          durationSec: edgeDur,
          location: stepLocation,
          traversesSoftPenalty: isSoft,
        });
      }
    }

    if (exitBearing !== null) {
      prevExitBearing = exitBearing;
    }
  }

  const steps: RouteStep[] = rawSteps.map((segment) => ({
    coordinateIndex: segment.coordinateIndex,
    maneuver: segment.maneuver,
    instruction: formatStepInstruction(
      segment.maneuver,
      segment.roadName,
      segment.distanceM,
    ),
    roadName: segment.roadName,
    distanceM: Math.round(segment.distanceM),
    durationSec: Math.round(segment.durationSec),
    location: segment.location,
    traversesSoftPenalty: segment.traversesSoftPenalty,
  }));

  const finalLocation: Position =
    coordinates.length > 0
      ? coordinates[coordinates.length - 1]
      : [shelter.lng, shelter.lat];

  steps.push({
    coordinateIndex: Math.max(0, coordinates.length - 1),
    maneuver: "arrive",
    instruction: formatStepInstruction("arrive", shelter.name, 0),
    roadName: shelter.name,
    distanceM: 0,
    durationSec: 0,
    location: finalLocation,
    traversesSoftPenalty: false,
  });

  if (coordinates.length === 0) {
    coordinates.push([shelter.lng, shelter.lat], [shelter.lng, shelter.lat]);
  } else if (coordinates.length === 1) {
    coordinates.push([shelter.lng, shelter.lat]);
  }

  return {
    steps,
    coordinates,
    distanceM: Math.round(totalDistanceM),
    etaSeconds: Math.round(totalDurationSec),
    traversesSoftPenalty: routeSoftPenalty,
    softPenaltyHazardTitles: Array.from(softTitles),
  };
}

function reconstructRoute(
  compiled: CompiledRoadGraph,
  startNodeIdx: number,
  targetNodeIdx: number,
  shelter: RouteDestination,
  weightedCostSec: number,
  parentNode: Int32Array,
  parentEdge: Int32Array,
  parentDir: Uint8Array,
  escapedFromHazard: boolean,
): RoutePath {
  const reversedEdges: { edgeIdx: number; dir: number }[] = [];
  const reversedNodes: number[] = [compiled.nodeIds[targetNodeIdx]];

  let cur = targetNodeIdx;
  while (cur !== startNodeIdx && cur >= 0) {
    const pEdge = parentEdge[cur];
    const pNode = parentNode[cur];
    if (pEdge < 0 || pNode < 0) {
      break;
    }
    reversedEdges.push({ edgeIdx: pEdge, dir: parentDir[cur] });
    reversedNodes.push(compiled.nodeIds[pNode]);
    cur = pNode;
  }

  reversedEdges.reverse();
  reversedNodes.reverse();

  const built = buildTurnSteps(compiled, reversedEdges, shelter);

  return {
    targetNodeId: compiled.nodeIds[targetNodeIdx],
    distanceM: built.distanceM,
    etaSeconds: built.etaSeconds,
    weightedCostSec: Math.round(weightedCostSec * 10) / 10,
    traversesSoftPenalty: built.traversesSoftPenalty,
    escapedFromHazard,
    softPenaltyHazardTitles: built.softPenaltyHazardTitles,
    edgeIds: reversedEdges.map((item) => compiled.edgeIds[item.edgeIdx]),
    nodeIds: reversedNodes,
    geometry: {
      type: "LineString",
      coordinates: built.coordinates,
    },
    steps: built.steps,
  };
}

function buildRerouteReason(
  compiled: CompiledRoadGraph,
  previousEdgeIds: readonly string[] | undefined,
  newEdgeIds: readonly string[] | undefined,
  flagEscapeEdges = true,
): string | null {
  if (!previousEdgeIds || previousEdgeIds.length === 0) {
    return null;
  }

  let blockedRoad: string | null = null;
  let blockedHazardTitle: string | null = null;
  let softRoad: string | null = null;
  let softHazardTitle: string | null = null;

  for (let i = 0; i < previousEdgeIds.length; i += 1) {
    const eIdx = compiled.edgeIdToIndex.get(previousEdgeIds[i]);
    if (eIdx === undefined) {
      continue;
    }
    const action = compiled.edgeBlockActions[eIdx];
    const roadName = compiled.edgeNames[eIdx].trim() || "ruas jalan sebelumnya";
    const hazardTitle =
      compiled.edgeBlockHazardTitles[eIdx] || "zona bahaya aktif";
    if (
      action === EDGE_ACTION_HARD_BLOCK ||
      (flagEscapeEdges && action === EDGE_ACTION_ESCAPE_DOWNGRADED)
    ) {
      blockedRoad = roadName;
      blockedHazardTitle = hazardTitle;
      break;
    }
    if (action === EDGE_ACTION_SOFT_PENALTY && softRoad === null) {
      softRoad = roadName;
      softHazardTitle = hazardTitle;
    }
  }

  if (blockedRoad && blockedHazardTitle) {
    return `Rute dialihkan otomatis karena ${blockedRoad} terblokir (${blockedHazardTitle}).`;
  }

  if (softRoad && softHazardTitle) {
    const changed =
      !newEdgeIds ||
      newEdgeIds.length !== previousEdgeIds.length ||
      newEdgeIds.some((id, idx) => id !== previousEdgeIds[idx]);
    if (changed) {
      return `Rute dialihkan untuk menghindari ${softRoad} yang terdampak (${softHazardTitle}).`;
    }
    return `Peringatan bahaya aktif pada ${softRoad} (${softHazardTitle}).`;
  }

  return null;
}

function findStartContainingHardBlocks(
  startLat: number,
  startLng: number,
  nodeLat: number,
  nodeLng: number,
  hazards: readonly ActiveHazard[],
): Set<string> {
  const ids = new Set<string>();
  for (const id of findContainingHardBlockIds(startLat, startLng, hazards)) {
    ids.add(id);
  }
  // A graph snap into KRB III cannot turn a GPS position outside it into an evacuation origin.
  const snappedHazards = hazards.filter((hazard) => hazard.hazardType !== OFFICIAL_VOLCANO_KRB);
  for (const id of findContainingHardBlockIds(nodeLat, nodeLng, snappedHazards)) {
    ids.add(id);
  }
  return ids;
}

function applyPoskoClosures(
  compiled: CompiledRoadGraph,
  stats: HazardApplicationStats,
  edgeIds: readonly string[] | undefined,
): void {
  for (const edgeId of edgeIds ?? []) {
    const index = compiled.edgeIdToIndex.get(edgeId);
    if (index === undefined) continue;
    const previous = compiled.edgeBlockActions[index];
    if (previous === EDGE_ACTION_HARD_BLOCK) continue;
    if (previous !== EDGE_ACTION_CLEAR) stats.penalizedEdgesCount -= 1;
    stats.blockedEdgesCount += 1;
    compiled.edgeMultipliers[index] = Number.POSITIVE_INFINITY;
    compiled.edgeBlockActions[index] = EDGE_ACTION_HARD_BLOCK;
    compiled.edgeBlockHazardIds[index] = `posko-${edgeId}`;
    compiled.edgeBlockHazardTitles[index] = "Penutupan terverifikasi posko";
  }
}

function runShortestPathSearch<T extends RouteDestination>(
  compiled: CompiledRoadGraph,
  startIdx: number,
  targetsAt: (node: number) => readonly T[] | undefined,
  identifyTarget: (target: T) => string | number,
  targetLimit: number,
  astarGoalIdx: number | null,
  escapedFromHazard: boolean,
  canUseEdge?: (edgeIndex: number) => boolean,
): { candidates: { path: RoutePath; target: T }[] } {
  const n = compiled.nodeCount;
  const gScore = new Float64Array(n);
  gScore.fill(Number.POSITIVE_INFINITY);
  const parentNode = new Int32Array(n);
  parentNode.fill(-1);
  const parentEdge = new Int32Array(n);
  parentEdge.fill(-1);
  const parentDir = new Uint8Array(n);
  const closed = new Uint8Array(n);

  const heap = new BinaryMinHeap(Math.min(Math.max(256, n >> 2), 16384));
  const nodeLats = compiled.nodeLats;
  const nodeLngs = compiled.nodeLngs;
  const adjHead = compiled.adjHead;
  const adjTo = compiled.adjTo;
  const adjEdge = compiled.adjEdge;
  const adjDir = compiled.adjDir;
  const adjNext = compiled.adjNext;
  const edgeBaseCostSec = compiled.edgeBaseCostSec;
  const edgeMultipliers = compiled.edgeMultipliers;
  const edgeDirections = compiled.edgeDirections;

  const useAStar = astarGoalIdx !== null;
  const goalLat = useAStar ? nodeLats[astarGoalIdx] : 0;
  const goalLng = useAStar ? nodeLngs[astarGoalIdx] : 0;
  const invMaxSpeed = useAStar ? 1 / compiled.admissibleMaxSpeedMps : 0;

  gScore[startIdx] = 0;
  const initialF = useAStar
    ? equirectangularDistanceM(nodeLats[startIdx], nodeLngs[startIdx], goalLat, goalLng) *
      invMaxSpeed
    : 0;
  heap.push(startIdx, initialF);

  const candidates: { path: RoutePath; target: T }[] = [];
  const recordedTargetIds = new Set<string | number>();

  while (heap.size > 0) {
    const u = heap.popNode();
    if (closed[u] !== 0) {
      continue;
    }
    closed[u] = 1;
    const gU = gScore[u];

    const targets = targetsAt(u);
    if (targets) {
      for (const target of targets) {
        const targetId = identifyTarget(target);
        if (recordedTargetIds.has(targetId)) {
          continue;
        }
        recordedTargetIds.add(targetId);
        candidates.push({
          target,
          path: reconstructRoute(
            compiled,
            startIdx,
            u,
            target,
            gU,
            parentNode,
            parentEdge,
            parentDir,
            escapedFromHazard,
          ),
        });
        if (candidates.length >= targetLimit) {
          return { candidates };
        }
      }
      if (useAStar && u === astarGoalIdx) {
        return { candidates };
      }
    }

    for (let h = adjHead[u]; h !== -1; h = adjNext[h]) {
      const v = adjTo[h];
      if (closed[v] !== 0) {
        continue;
      }
      const eIdx = adjEdge[h];
      const mult = edgeMultipliers[eIdx];
      if (!Number.isFinite(mult) || (edgeDirections[eIdx] & (1 << adjDir[h])) === 0 ||
          (canUseEdge && !canUseEdge(eIdx))) {
        continue;
      }
      const stepCost = edgeBaseCostSec[eIdx] * mult;
      const tentativeG = gU + stepCost;
      if (tentativeG < gScore[v]) {
        gScore[v] = tentativeG;
        parentNode[v] = u;
        parentEdge[v] = eIdx;
        parentDir[v] = adjDir[h];
        const f = useAStar
          ? tentativeG +
            equirectangularDistanceM(nodeLats[v], nodeLngs[v], goalLat, goalLng) *
              invMaxSpeed
          : tentativeG;
        heap.push(v, f);
      }
    }
  }

  return { candidates };
}

export function computeEvacuationPlan(
  compiled: CompiledRoadGraph,
  hazards: readonly ActiveHazard[],
  options: EvacuationRouteOptions,
): EvacuationPlanResponse {
  const t0 = performance.now();
  const topK = Math.max(1, options.topK ?? 3);

  const snappedStart = snapNearestNode(compiled, options.startLat, options.startLng);
  if (!snappedStart || snappedStart.distanceM > (options.maxStartSnapDistanceM ?? Infinity)) {
    return {
      mode: options.targetShelterId ? "single_target_astar" : "multi_target_dijkstra",
      startNodeId: -1,
      startSnapDistanceM: snappedStart?.distanceM ?? Infinity,
      selected: null,
      candidates: [],
      excludedShelterIds: [],
      escapedFromHazard: false,
      rerouteReason: null,
      blockedEdgesCount: 0,
      penalizedEdgesCount: 0,
      computeTimeMs: Math.round((performance.now() - t0) * 100) / 100,
    };
  }

  const startIdx = snappedStart.nodeIndex;
  const startNodeLat = compiled.nodeLats[startIdx];
  const startNodeLng = compiled.nodeLngs[startIdx];

  // Shelters inside any active HARD_BLOCK are always excluded as unsafe targets.
  const excludedShelterIds: string[] = [];
  const safeShelters: { shelter: ShelterItem; nodeIdx: number }[] = [];

  for (let i = 0; i < options.shelters.length; i += 1) {
    const shelter = options.shelters[i];
    const shelterBlocks = findContainingHardBlockIds(shelter.lat, shelter.lng, hazards);
    if (shelterBlocks.length > 0) {
      excludedShelterIds.push(shelter.shelter_id);
      continue;
    }
    const mappedIdx = compiled.shelterIdToNodeIndex.get(shelter.shelter_id);
    const targetIdx =
      mappedIdx !== undefined
        ? mappedIdx
        : (snapNearestNode(compiled, shelter.lat, shelter.lng)?.nodeIndex ?? -1);
    if (targetIdx < 0) {
      excludedShelterIds.push(shelter.shelter_id);
      continue;
    }
    safeShelters.push({ shelter, nodeIdx: targetIdx });
  }

  const targetNodesToShelters = new Map<number, ShelterItem[]>();
  let astarGoalIdx: number | null = null;
  let targetLimit = Math.min(topK, safeShelters.length);

  if (options.targetShelterId) {
    const match = safeShelters.find(
      (entry) => entry.shelter.shelter_id === options.targetShelterId,
    );
    if (!match) {
      const stats = applyHazardsToGraph(compiled, hazards);
      applyPoskoClosures(compiled, stats, options.closedPoskoEdgeIds);
      return {
        mode: "single_target_astar",
        startNodeId: snappedStart.nodeId,
        startSnapDistanceM: Math.round(snappedStart.distanceM),
        selected: null,
        candidates: [],
        excludedShelterIds,
        escapedFromHazard: false,
        rerouteReason: buildRerouteReason(compiled, options.previousEdgeIds, undefined),
        blockedEdgesCount: stats.blockedEdgesCount,
        penalizedEdgesCount: stats.penalizedEdgesCount,
        computeTimeMs: Math.round((performance.now() - t0) * 100) / 100,
      };
    }
    targetNodesToShelters.set(match.nodeIdx, [match.shelter]);
    astarGoalIdx = match.nodeIdx;
    targetLimit = 1;
  } else {
    for (let i = 0; i < safeShelters.length; i += 1) {
      const entry = safeShelters[i];
      const existing = targetNodesToShelters.get(entry.nodeIdx);
      if (existing) {
        existing.push(entry.shelter);
      } else {
        targetNodesToShelters.set(entry.nodeIdx, [entry.shelter]);
      }
    }
  }

  const startContainingBlocks = findStartContainingHardBlocks(
    options.startLat,
    options.startLng,
    startNodeLat,
    startNodeLng,
    hazards,
  );

  const escapedFromHazard = startContainingBlocks.size > 0;
  const stats = applyHazardsToGraph(
    compiled,
    hazards,
    escapedFromHazard ? startContainingBlocks : undefined,
  );
  applyPoskoClosures(compiled, stats, options.closedPoskoEdgeIds);

  const outcome =
    targetLimit > 0
      ? runShortestPathSearch(
          compiled,
          startIdx,
          (node) => targetNodesToShelters.get(node),
          (shelter) => shelter.shelter_id,
          targetLimit,
          astarGoalIdx,
          escapedFromHazard,
        )
      : { candidates: [] };

  const candidates: CandidateShelterRoute[] = outcome.candidates.map(({ target, path }) => ({
    ...path,
    shelter: target,
  }));
  const selected = candidates[0] ?? null;
  const rerouteReason = buildRerouteReason(
    compiled,
    options.previousEdgeIds,
    selected?.edgeIds,
  );

  const mode: EvacuationPlanResponse["mode"] = escapedFromHazard
    ? "escape_from_hazard"
    : options.targetShelterId
      ? "single_target_astar"
      : "multi_target_dijkstra";

  return {
    mode,
    startNodeId: snappedStart.nodeId,
    startSnapDistanceM: Math.round(snappedStart.distanceM),
    selected,
    candidates,
    excludedShelterIds,
    escapedFromHazard,
    rerouteReason,
    blockedEdgesCount: stats.blockedEdgesCount,
    penalizedEdgesCount: stats.penalizedEdgesCount,
    computeTimeMs: Math.round((performance.now() - t0) * 100) / 100,
  };
}

export function evacuationZones(hazards: readonly ActiveHazard[]): ActiveHazard[] {
  return hazards.filter((hazard) => hazard.hazardType !== "VOLUNTEER_VERIFIED_BLOCK");
}

export function computeZoneExitPlan(
  compiled: CompiledRoadGraph,
  hazards: readonly ActiveHazard[],
  options: ZoneExitRouteOptions,
): ZoneExitPlan {
  const empty: ZoneExitPlan = {
    status: "no_route", startSnapDistanceM: 0, selected: null, rerouteReason: null, blockedEdgesCount: 0,
  };
  const [west, south, east, north] = options.bounds;
  const inBounds = (lat: number, lng: number) => lng >= west && lng <= east && lat >= south && lat <= north;
  if (!inBounds(options.startLat, options.startLng)) return empty;

  const zones = evacuationZones(hazards);
  const originZoneIds = new Set(findContainingHazardIds(options.startLat, options.startLng, zones));
  if (originZoneIds.size === 0 && !options.site) return { ...empty, status: "outside_zones" };

  const snap = snapNearestNode(compiled, options.startLat, options.startLng);
  empty.startSnapDistanceM = snap?.distanceM ?? Infinity;
  if (!snap || snap.distanceM > (options.maxStartSnapDistanceM ?? Infinity)) return empty;

  const { nodeLats, nodeLngs, edgeAabbs } = compiled;
  const snappedZoneIds = findContainingHazardIds(nodeLats[snap.nodeIndex], nodeLngs[snap.nodeIndex], zones);
  if (snappedZoneIds.length !== originZoneIds.size || snappedZoneIds.some((id) => !originZoneIds.has(id))) return empty;

  if (!inBounds(nodeLats[snap.nodeIndex], nodeLngs[snap.nodeIndex])) return empty;

  let targetIndex: number | null = null;
  let siteAccess: RouteDestination | null = null;
  if (options.site) {
    const { lat, lng, name } = options.site;
    if (!inBounds(lat, lng)) return empty;
    const siteSnap = snapNearestNode(compiled, lat, lng);
    if (!siteSnap || siteSnap.distanceM > 100) return empty;
    const accessLat = nodeLats[siteSnap.nodeIndex];
    const accessLng = nodeLngs[siteSnap.nodeIndex];
    if (!inBounds(accessLat, accessLng)) return empty;
    if (findContainingHazardIds(lat, lng, hazards).length ||
      findContainingHazardIds(accessLat, accessLng, hazards).length) return empty;
    const accessRestrictions = HazardSpatialIndex.build(hazards.map((hazard): ActiveHazard => ({
      ...hazard, action: "HARD_BLOCK",
    })));
    const connector: Position[] = [[accessLng, accessLat], [lng, lat]];
    const accessCheck = accessRestrictions?.classifyPolylineCoords(connector,
      Math.min(lng, accessLng), Math.min(lat, accessLat), Math.max(lng, accessLng), Math.max(lat, accessLat));
    if (accessCheck && accessCheck.action !== "CLEAR") return empty;
    targetIndex = siteSnap.nodeIndex;
    siteAccess = { name: `Akses jalan ke ${name}`, lat: accessLat, lng: accessLng };
  }

  // A lower KRB can surround a higher one. Allow passage through that lower
  // KRB as part of the exit, while requiring the destination to be beyond it.
  const startKrbLevel = zones.reduce((level, zone) =>
    originZoneIds.has(zone.id) ? Math.max(level, zone.krbLevel ?? 0) : level, 0);
  const restrictions = hazards.map((hazard): ActiveHazard => {
    const lowerKrb = hazard.krbLevel !== undefined && hazard.krbLevel < startKrbLevel && !originZoneIds.has(hazard.id);
    return { ...hazard, action: lowerKrb ? "SOFT_PENALTY" : "HARD_BLOCK" };
  });
  const stats = applyHazardsToGraph(compiled, restrictions, originZoneIds, true);
  applyPoskoClosures(compiled, stats, options.closedPoskoEdgeIds);
  const { candidates } = runShortestPathSearch(
    compiled, snap.nodeIndex,
    (node) => {
      if (siteAccess) return node === targetIndex ? [siteAccess] : undefined;
      const lat = nodeLats[node];
      const lng = nodeLngs[node];
      if (node === snap.nodeIndex || findContainingHazardIds(lat, lng, zones).length > 0) return;
      return [{ name: "Titik keluar zona", lat, lng }];
    },
    () => 0, 1, targetIndex, originZoneIds.size > 0,
    (edge) => {
      const offset = edge * 4;
      return inBounds(edgeAabbs[offset + 1], edgeAabbs[offset]) &&
        inBounds(edgeAabbs[offset + 3], edgeAabbs[offset + 2]);
    },
  );
  const match = candidates[0];
  const selected = match ? { ...match.path, destination: match.target } : null;
  return {
    status: selected ? "route_found" : "no_route",
    startSnapDistanceM: snap.distanceM,
    selected,
    rerouteReason: buildRerouteReason(compiled, options.previousEdgeIds, selected?.edgeIds, false),
    blockedEdgesCount: stats.blockedEdgesCount,
  };
}
