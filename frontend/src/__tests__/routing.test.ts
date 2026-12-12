import { getFallbackSimulations } from "./simulationFixtures";
import { afterEach, describe, expect, test } from "bun:test";
import {
  FALLBACK_REGIONS,
  OfflineModeError,
  checkLocationOffline,
  fetchJsonWithTimeout,
  setForcedOffline,
} from "../api/bffClient";
import {
  isUsableGpsFix,
  MAX_START_SNAP_DISTANCE_M,
  suggestedEvacuationRegion,
} from "../routing/evacuationOrigin";
import {
  applyHazardsToGraph,
  compileRoadGraph,
  computeEvacuationPlan,
  computeZoneExitPlan,
  snapNearestNode,
} from "../routing/dijkstraAStar";
import {
  circlePolygon,
  findContainingHardBlockIds,
  haversineDistanceM,
  isInIndonesiaBbox,
  parseActiveHazards,
  pointBufferPolygon,
  sectorWedgePolygon,
} from "../routing/geometry";
import { OfflineRouterClient } from "../routing/routerClient";
import type {
  GeoJsonFeature,
  GeoJsonFeatureCollection,
  RoadEdge,
  RoadGraph,
  RoadNode,
  ShelterItem,
  UnifiedHazardSnapshot,
} from "../types/models";

function makeShelter(
  id: string,
  name: string,
  lat: number,
  lng: number,
  regionId = "merapi",
): ShelterItem {
  return {
    shelter_id: id,
    region_id: regionId,
    name,
    lat,
    lng,
    capacity: 500,
    facilities: ["Posko Medis", "Air Bersih"],
    krb_status: "Aman (Luar KRB)",
    validated_safe: true,
  };
}

function makeEdge(
  id: string,
  from: RoadNode,
  to: RoadNode,
  name: string,
  speedMps = 13.9,
  lengthOverrideM?: number,
): RoadEdge {
  const dist =
    lengthOverrideM ??
    Math.max(50, Math.round(haversineDistanceM(from.lat, from.lng, to.lat, to.lng) * 1.1));
  return {
    id,
    from: from.id,
    to: to.id,
    bidirectional: true,
    name,
    highway_type: "secondary",
    length_m: dist,
    speed_mps: speedMps,
    coordinates: [
      [from.lng, from.lat],
      [to.lng, to.lat],
    ],
  };
}

function makeCollection(features: GeoJsonFeature[]): GeoJsonFeatureCollection {
  return {
    type: "FeatureCollection",
    features,
  };
}

function buildDiamondGraph(): { graph: RoadGraph; shelters: ShelterItem[] } {
  const n1: RoadNode = { id: 1, lat: -7.605, lng: 110.426, label: "Kaliurang KM 15" };
  const n2: RoadNode = { id: 2, lat: -7.624, lng: 110.427, label: "Jembatan Kali Kuning" };
  const n3: RoadNode = { id: 3, lat: -7.645, lng: 110.428, label: "Pakem Selatan", shelter_id: "tes-pakem" };
  const n4: RoadNode = { id: 4, lat: -7.624, lng: 110.455, label: "Cangkringan Timur" };
  const n5: RoadNode = { id: 5, lat: -7.655, lng: 110.455, label: "Ngemplak", shelter_id: "tes-ngemplak" };
  const n6: RoadNode = { id: 6, lat: -7.62, lng: 110.395, label: "Turi Barat", shelter_id: "tes-turi" };
  const n7: RoadNode = { id: 7, lat: -7.675, lng: 110.415, label: "Sleman Kota", shelter_id: "tes-sleman" };
  const n8: RoadNode = { id: 8, lat: -7.585, lng: 110.432, label: "Posko Utara", shelter_id: "tes-utara" };

  const nodes = [n1, n2, n3, n4, n5, n6, n7, n8];
  const edges: RoadEdge[] = [
    makeEdge("e-bridge-1", n1, n2, "Jl. Kaliurang KM 18", 15.0, 2100),
    makeEdge("e-bridge-2", n2, n3, "Jl. Kaliurang KM 18", 15.0, 2300),
    makeEdge("e-east-1", n1, n4, "Jl. Alternatif Pakem", 12.0, 3800),
    makeEdge("e-east-2", n4, n3, "Jl. Alternatif Pakem", 12.0, 3900),
    makeEdge("e-east-3", n4, n5, "Jl. Cangkringan", 12.0, 3600),
    makeEdge("e-west-1", n1, n6, "Jl. Turi Barat", 11.0, 4100),
    makeEdge("e-south-1", n3, n7, "Jl. Palagan", 13.0, 4200),
    makeEdge("e-north-1", n1, n8, "Jl. Lereng Utara", 10.0, 2400),
  ];

  const shelters: ShelterItem[] = [
    makeShelter("tes-pakem", "Barak Pengungsian Pakem", n3.lat, n3.lng),
    makeShelter("tes-ngemplak", "Lapangan Ngemplak", n5.lat, n5.lng),
    makeShelter("tes-turi", "Balai Desa Turi", n6.lat, n6.lng),
    makeShelter("tes-sleman", "GOR Tridadi Sleman", n7.lat, n7.lng),
    makeShelter("tes-utara", "Posko Utara (Dalam Zona Bahaya)", n8.lat, n8.lng),
  ];

  return {
    graph: {
      region_id: "merapi",
      version: "test-1",
      max_speed_mps: 16.7,
      nodes,
      edges,
    },
    shelters,
  };
}

test("rejects inaccurate GPS and suggests coverage for a fix in the other region", () => {
  const [merapi, semeru] = FALLBACK_REGIONS;
  const semeruFix = { latitude: semeru.center_lat, longitude: semeru.center_lng, accuracy: 60 };
  expect(isUsableGpsFix(semeruFix)).toBe(true);
  expect(isUsableGpsFix({ ...semeruFix, accuracy: 61 })).toBe(false);
  expect(isUsableGpsFix({ ...semeruFix, latitude: NaN })).toBe(false);
  expect(suggestedEvacuationRegion({ lat: semeruFix.latitude, lng: semeruFix.longitude }, merapi, FALLBACK_REGIONS))
    .toBe(semeru);
  expect(suggestedEvacuationRegion({ lat: 0, lng: 130 }, merapi, FALLBACK_REGIONS)).toBe(undefined);
});

test("the offline router rejects origins far from the graph when the snap limit is set", async () => {
  const { graph, shelters } = buildDiamondGraph();
  const router = new OfflineRouterClient();
  await router.loadGraph(graph);
  const options = {
    startLat: graph.nodes[0].lat,
    startLng: graph.nodes[0].lng,
    maxStartSnapDistanceM: MAX_START_SNAP_DISTANCE_M,
    shelters,
    hazardCollections: [],
  };
  expect((await router.findRoute(options)).selected).not.toBeNull();

  const distant = await router.findRoute({ ...options, startLng: options.startLng + 0.005 });
  expect(distant.startSnapDistanceM).toBeGreaterThan(MAX_START_SNAP_DISTANCE_M);
  expect(distant.selected).toBeNull();
  expect(distant.candidates).toEqual([]);
});

describe("routes to the edge of mapped hazard zones without shelters", () => {
  const lat = -7.6;
  const lng = 110.4;
  const nodes: RoadNode[] = [0, 1, 2].map((i) => ({ id: i + 1, lat, lng: lng + i * 0.002, label: "" }));
  const graph: RoadGraph = {
    region_id: "merapi",
    version: "zone-exit-test",
    max_speed_mps: 15,
    nodes,
    edges: [makeEdge("from-krb-iii", nodes[0], nodes[1], "Ruas pertama"),
      makeEdge("from-krb-i", nodes[1], nodes[2], "Ruas keluar")],
  };
  const zone = (id: string, west: number, east: number, level?: number): GeoJsonFeature => ({
    id,
    type: "Feature",
    geometry: { type: "Polygon", coordinates: [[
      [lng + west, lat - 0.001], [lng + east, lat - 0.001],
      [lng + east, lat + 0.001], [lng + west, lat + 0.001], [lng + west, lat - 0.001],
    ]] },
    properties: {
      routing_action: level === 1 ? "INFO_ONLY" : "HARD_BLOCK",
      hazard_type: level ? "OFFICIAL_VOLCANO_KRB" : "GROUND_MOVEMENT",
      krb_level: level,
    },
  });
  const krb = makeCollection([zone("krb-iii", -0.001, 0.001, 3), zone("krb-i", 0.001, 0.003, 1)]);
  const bounds = [110.39, -7.61, 110.41, -7.59] as const;
  const options = { startLat: lat, startLng: lng, bounds };

  test("can exit through a lower adjacent KRB and stops beyond the mapped zones", async () => {
    const router = new OfflineRouterClient();
    await router.loadGraph(graph);
    const plan = await router.findZoneExit(options, [krb]);
    expect(plan.status).toBe("route_found");
    expect(plan.selected?.edgeIds).toEqual(["from-krb-iii", "from-krb-i"]);
    expect(plan.selected?.destination).toEqual({ name: "Titik keluar zona", lat, lng: nodes[2].lng });
  });

  test("reports when already outside, without producing a route", () => {
    const result = computeZoneExitPlan(compileRoadGraph(graph), parseActiveHazards(krb, true),
      { ...options, startLng: nodes[2].lng });
    expect(result.status).toBe("outside_zones");
    expect(result.selected).toBeNull();
  });

  test("routes to a chosen pos from inside or outside KRB and refuses a pos inside a mapped zone", async () => {
    const router = new OfflineRouterClient();
    await router.loadGraph(graph);
    const site = { name: "Balai Desa", lat, lng: nodes[2].lng };
    const fromInside = await router.findZoneExit({ ...options, site }, [krb]);
    expect(fromInside.selected?.destination.name).toBe("Akses jalan ke Balai Desa");
    const fromOutside = await router.findZoneExit({ ...options, startLng: nodes[2].lng, site }, [krb]);
    expect(fromOutside.status).toBe("route_found");
    const dangerousSite = await router.findZoneExit({ ...options, site: { ...site, lng: nodes[1].lng } }, [krb]);
    expect(dangerousSite.status).toBe("no_route");
    const closedAccess = await router.findZoneExit({ ...options, site, closedPoskoEdgeIds: ["from-krb-i"] }, [krb]);
    expect(closedAccess.status).toBe("no_route");
  });

  test("blocks verified road closures and an unrelated zone on the only exit", async () => {
    const router = new OfflineRouterClient();
    await router.loadGraph(graph);
    const closed = await router.findZoneExit({ ...options, closedPoskoEdgeIds: ["from-krb-i"] }, [krb]);
    expect(closed.status).toBe("no_route");
    const blocked = await router.findZoneExit(options, [krb, makeCollection([zone("landslide", 0.0032, 0.0035)])]);
    expect(blocked.status).toBe("no_route");
  });

  test("rejects an edge that leaves and re-enters the origin zone before exiting", () => {
    const edge = makeEdge("reentry", nodes[0], nodes[2], "Ruas memutar");
    edge.coordinates = [[lng, lat], [lng + 0.0012, lat], [lng + 0.0005, lat + 0.0002], [nodes[2].lng, lat]];
    const reentryGraph = compileRoadGraph({ ...graph, nodes: [nodes[0], nodes[2]], edges: [edge] });
    const plan = computeZoneExitPlan(reentryGraph, parseActiveHazards(krb, true), options);
    expect(plan.status).toBe("no_route");
  });
});

function buildSynthetic60kGraph(): { graph: RoadGraph; shelters: ShelterItem[] } {
  // 175 x 175 grid = 30,625 nodes and 2 * 175 * 174 = 60,900 bidirectional edges.
  const rows = 175;
  const cols = 175;
  const minLat = -7.8;
  const minLng = 110.2;
  const dLat = 0.0025;
  const dLng = 0.0025;

  const nodes: RoadNode[] = new Array(rows * cols);
  for (let r = 0; r < rows; r += 1) {
    const lat = minLat + r * dLat;
    for (let c = 0; c < cols; c += 1) {
      const idx = r * cols + c;
      nodes[idx] = {
        id: idx + 1,
        lat,
        lng: minLng + c * dLng,
      };
    }
  }

  const edges: RoadEdge[] = [];
  let eCounter = 0;
  for (let r = 0; r < rows; r += 1) {
    for (let c = 0; c < cols; c += 1) {
      const idx = r * cols + c;
      const from = nodes[idx];
      if (c + 1 < cols) {
        const to = nodes[idx + 1];
        eCounter += 1;
        edges.push({
          id: `g-h-${eCounter}`,
          from: from.id,
          to: to.id,
          bidirectional: true,
          name: `Jalan Timur ${r}`,
          highway_type: "secondary",
          length_m: 310,
          speed_mps: 12.0,
          coordinates: [
            [from.lng, from.lat],
            [to.lng, to.lat],
          ],
        });
      }
      if (r + 1 < rows) {
        const to = nodes[idx + cols];
        eCounter += 1;
        edges.push({
          id: `g-v-${eCounter}`,
          from: from.id,
          to: to.id,
          bidirectional: true,
          name: `Jalan Utara ${c}`,
          highway_type: "secondary",
          length_m: 310,
          speed_mps: 12.0,
          coordinates: [
            [from.lng, from.lat],
            [to.lng, to.lat],
          ],
        });
      }
    }
  }

  const shelterIndices = [
    15 * cols + 20,
    25 * cols + 150,
    150 * cols + 30,
    155 * cols + 145,
    10 * cols + 88,
  ];
  const shelters = shelterIndices.map((nIdx, i) => {
    const node = nodes[nIdx];
    const sid = `grid-tes-${i + 1}`;
    node.shelter_id = sid;
    return makeShelter(sid, `TES Grid ${i + 1}`, node.lat, node.lng);
  });

  return {
    graph: {
      region_id: "merapi-bench",
      version: "bench-60k",
      max_speed_mps: 16.7,
      nodes,
      edges,
    },
    shelters,
  };
}

afterEach(() => {
  setForcedOffline(false);
});

describe("Offline Evacuation Routing Engine", () => {
  test("A verified posko closure blocks the exact road and reopening restores its normal cost", () => {
    const { graph, shelters } = buildDiamondGraph();
    const compiled = compileRoadGraph(graph);
    const options = {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
    };
    const baseline = computeEvacuationPlan(compiled, [], options);
    expect(baseline.selected?.edgeIds).toContain("e-bridge-1");

    const closure = { ...options, closedPoskoEdgeIds: ["e-bridge-1"], previousEdgeIds: baseline.selected?.edgeIds };
    const rerouted = computeEvacuationPlan(compiled, [], closure);
    expect(rerouted.selected?.edgeIds).toEqual(["e-east-1", "e-east-2"]);
    expect(rerouted.rerouteReason).toContain("posko");
    expect(computeEvacuationPlan(compiled, [], options).selected?.edgeIds).toEqual(baseline.selected?.edgeIds);
  });
  test("Mode 1 Multi-Target Dijkstra returns Top-3 safest shelters and excludes shelters inside HARD_BLOCK", () => {
    const { graph, shelters } = buildDiamondGraph();
    const compiled = compileRoadGraph(graph);

    const northExclusion = makeCollection([
      {
        type: "Feature",
        id: "hz-north-exclusion",
        geometry: circlePolygon(-7.585, 110.432, 1.0, 24),
        properties: {
          hazard_type: "VOLCANO_EXCLUSION_RADIUS",
          routing_action: "HARD_BLOCK",
          title: "Radius Eksklusi Puncak Utara",
        },
      },
    ]);
    const hazards = parseActiveHazards(northExclusion);

    const plan = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      topK: 3,
    });

    expect(plan.mode).toBe("multi_target_dijkstra");
    expect(plan.escapedFromHazard).toBe(false);
    expect(plan.excludedShelterIds).toContain("tes-utara");
    expect(plan.candidates).toHaveLength(3);
    expect(plan.candidates.some((c) => c.shelter.shelter_id === "tes-utara")).toBe(false);
    expect(plan.selected?.shelter.shelter_id).toBe("tes-pakem");
    expect(plan.candidates[0].weightedCostSec).toBeLessThanOrEqual(
      plan.candidates[1].weightedCostSec,
    );
    expect(plan.candidates[1].weightedCostSec).toBeLessThanOrEqual(
      plan.candidates[2].weightedCostSec,
    );
    expect(plan.selected?.geometry.type).toBe("LineString");
    expect(plan.selected!.steps.length).toBeGreaterThanOrEqual(2);
    expect(plan.selected!.steps[plan.selected!.steps.length - 1].maneuver).toBe("arrive");
  });

  test("Mode 2 Admissible A* matches Dijkstra optimality and auto-reroutes around bridge landslide with rerouteReason", () => {
    const { graph, shelters } = buildDiamondGraph();
    const compiled = compileRoadGraph(graph);

    const dijkstraBaseline = computeEvacuationPlan(compiled, [], {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      topK: 5,
    });
    const astarBaseline = computeEvacuationPlan(compiled, [], {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
    });

    const dijkstraPakem = dijkstraBaseline.candidates.find(
      (c) => c.shelter.shelter_id === "tes-pakem",
    );
    expect(dijkstraPakem).toBeDefined();
    expect(astarBaseline.mode).toBe("single_target_astar");
    expect(astarBaseline.selected).not.toBeNull();
    expect(astarBaseline.selected!.weightedCostSec).toBe(
      dijkstraPakem!.weightedCostSec,
    );
    expect(astarBaseline.selected!.edgeIds).toEqual(["e-bridge-1", "e-bridge-2"]);

    const landslideHazard = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "sim-merapi-bridge-landslide-400m",
          geometry: pointBufferPolygon(-7.624, 110.427, 400, 24),
          properties: {
            hazard_type: "GROUND_MOVEMENT",
            routing_action: "HARD_BLOCK",
            title: "Simulasi Longsor Memutus Jembatan Kali Kuning",
            is_simulated: true,
          },
        },
      ]),
    );

    const rerouted = computeEvacuationPlan(compiled, landslideHazard, {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
      previousEdgeIds: astarBaseline.selected!.edgeIds,
    });

    expect(rerouted.mode).toBe("single_target_astar");
    expect(rerouted.blockedEdgesCount).toBeGreaterThanOrEqual(2);
    expect(rerouted.selected).not.toBeNull();
    expect(rerouted.selected!.edgeIds).toEqual(["e-east-1", "e-east-2"]);
    expect(rerouted.rerouteReason).not.toBeNull();
    expect(rerouted.rerouteReason!).toContain("Jl. Kaliurang KM 18");
    expect(rerouted.rerouteReason!).toContain("Simulasi Longsor");
  });

  test("SOFT_PENALTY steers away when clear detour exists and flags mask warning when unavoidable", () => {
    const { graph, shelters } = buildDiamondGraph();
    const compiled = compileRoadGraph(graph);

    const ashOnMainBridge = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-vona-ash",
          geometry: pointBufferPolygon(-7.624, 110.427, 450, 24),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: 5.0,
            title: "Sebaran Abu Vulkanik VONA RED",
          },
        },
      ]),
    );

    const avoided = computeEvacuationPlan(compiled, ashOnMainBridge, {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
    });

    expect(avoided.penalizedEdgesCount).toBeGreaterThanOrEqual(2);
    expect(avoided.selected).not.toBeNull();
    expect(avoided.selected!.edgeIds).toEqual(["e-east-1", "e-east-2"]);
    expect(avoided.selected!.traversesSoftPenalty).toBe(false);

    // Block the clean east detour so the only remaining route crosses the ash plume.
    const ashAndEastBlock = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-vona-ash",
          geometry: pointBufferPolygon(-7.624, 110.427, 450, 24),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: 5.0,
            title: "Sebaran Abu Vulkanik VONA RED",
          },
        },
        {
          type: "Feature",
          id: "hz-east-hard",
          geometry: pointBufferPolygon(-7.624, 110.455, 450, 24),
          properties: {
            hazard_type: "GROUND_MOVEMENT",
            routing_action: "HARD_BLOCK",
            title: "Longsor Cangkringan",
          },
        },
      ]),
    );

    const forcedAsh = computeEvacuationPlan(compiled, ashAndEastBlock, {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
    });

    expect(forcedAsh.selected).not.toBeNull();
    expect(forcedAsh.selected!.edgeIds).toEqual(["e-bridge-1", "e-bridge-2"]);
    expect(forcedAsh.selected!.traversesSoftPenalty).toBe(true);
    expect(forcedAsh.selected!.softPenaltyHazardTitles).toContain(
      "Sebaran Abu Vulkanik VONA RED",
    );
    expect(forcedAsh.selected!.weightedCostSec).toBeGreaterThan(
      forcedAsh.selected!.etaSeconds * 4,
    );
  });

  test("Mode 3 Escape-from-Hazard exits containing HARD_BLOCK without entering a second HARD_BLOCK", () => {
    const { graph, shelters } = buildDiamondGraph();
    const compiled = compileRoadGraph(graph);

    // Polygon A traps the user at Kaliurang KM 15 (-7.605, 110.426).
    // Polygon B blocks the shorter main bridge corridor (-7.624, 110.427).
    const hazards = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-containing-a",
          geometry: circlePolygon(-7.605, 110.426, 0.8, 24),
          properties: {
            hazard_type: "VOLCANO_EXCLUSION_RADIUS",
            routing_action: "HARD_BLOCK",
            title: "Zona Bahaya Melingkupi Lokasi Awal",
          },
        },
        {
          type: "Feature",
          id: "hz-second-b",
          geometry: pointBufferPolygon(-7.624, 110.427, 450, 24),
          properties: {
            hazard_type: "VOLCANO_SECTOR_HAZARD",
            routing_action: "HARD_BLOCK",
            title: "Aliran Lahar Sektor Selatan",
          },
        },
      ]),
    );

    const escapePlan = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.605,
      startLng: 110.426,
      shelters,
      targetShelterId: "tes-pakem",
    });

    expect(escapePlan.mode).toBe("escape_from_hazard");
    expect(escapePlan.escapedFromHazard).toBe(true);
    expect(escapePlan.selected).not.toBeNull();
    expect(escapePlan.selected!.escapedFromHazard).toBe(true);
    expect(escapePlan.selected!.edgeIds).toEqual(["e-east-1", "e-east-2"]);
    expect(escapePlan.selected!.edgeIds).not.toContain("e-bridge-1");
    expect(escapePlan.selected!.edgeIds).not.toContain("e-bridge-2");
  });

  test("Hole-aware MultiPolygon leaves corridor inside hole unblocked while blocking outer ring and second polygon", () => {
    const nHoleA: RoadNode = { id: 1, lat: -7.6, lng: 110.4 };
    const nHoleB: RoadNode = { id: 2, lat: -7.6, lng: 110.405 };
    const nRingA: RoadNode = { id: 3, lat: -7.585, lng: 110.385 };
    const nRingB: RoadNode = { id: 4, lat: -7.585, lng: 110.39 };
    const nSecondA: RoadNode = { id: 5, lat: -7.7, lng: 110.5 };
    const nSecondB: RoadNode = { id: 6, lat: -7.7, lng: 110.505 };

    const graph: RoadGraph = {
      region_id: "merapi",
      version: "hole-test",
      max_speed_mps: 15,
      nodes: [nHoleA, nHoleB, nRingA, nRingB, nSecondA, nSecondB],
      edges: [
        makeEdge("e-in-hole", nHoleA, nHoleB, "Koridor Aman Lubang"),
        makeEdge("e-in-outer", nRingA, nRingB, "Ruas Cincin Luar"),
        makeEdge("e-in-second", nSecondA, nSecondB, "Ruas Poligon Kedua"),
      ],
    };

    const multiPolygonHazard = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-multipoly-hole",
          geometry: {
            type: "MultiPolygon",
            coordinates: [
              [
                // Outer square covering [110.38..110.42, -7.62..-7.58]
                [
                  [110.38, -7.62],
                  [110.42, -7.62],
                  [110.42, -7.58],
                  [110.38, -7.58],
                  [110.38, -7.62],
                ],
                // Hole covering [110.395..110.41, -7.61..-7.59]
                [
                  [110.395, -7.61],
                  [110.41, -7.61],
                  [110.41, -7.59],
                  [110.395, -7.59],
                  [110.395, -7.61],
                ],
              ],
              [
                // Disjoint second polygon covering [110.49..110.52, -7.71..-7.69]
                [
                  [110.49, -7.71],
                  [110.52, -7.71],
                  [110.52, -7.69],
                  [110.49, -7.69],
                  [110.49, -7.71],
                ],
              ],
            ],
          },
          properties: {
            hazard_type: "VOLCANO_SECTOR_HAZARD",
            routing_action: "HARD_BLOCK",
            title: "MultiPolygon Berlubang",
          },
        },
      ]),
    );

    const compiled = compileRoadGraph(graph);
    const stats = applyHazardsToGraph(compiled, multiPolygonHazard);

    expect(stats.blockedEdgesCount).toBe(2);
    expect(compiled.edgeMultipliers[0]).toBe(1.0);
    expect(compiled.edgeMultipliers[1]).toBe(Number.POSITIVE_INFINITY);
    expect(compiled.edgeMultipliers[2]).toBe(Number.POSITIVE_INFINITY);
  });

  test("60,000-edge graph benchmark finishes Mode 1 Multi-Target Dijkstra and Mode 2 A* under 250 ms", () => {
    const { graph, shelters } = buildSynthetic60kGraph();
    expect(graph.edges.length).toBeGreaterThanOrEqual(60000);

    const compiled = compileRoadGraph(graph);
    const hazards = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "bench-hard-block",
          geometry: circlePolygon(-7.58, 110.42, 3.0, 24),
          properties: {
            hazard_type: "VOLCANO_EXCLUSION_RADIUS",
            routing_action: "HARD_BLOCK",
            title: "Benchmark Exclusion Circle",
          },
        },
        {
          type: "Feature",
          id: "bench-soft-ash",
          geometry: sectorWedgePolygon(-7.58, 110.42, 180, 25, 12.0, 12),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: 5.0,
            title: "Benchmark Ash Plume",
          },
        },
      ]),
    );

    const tDijkstra0 = performance.now();
    const dijkstraPlan = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.64,
      startLng: 110.41,
      shelters,
      topK: 3,
    });
    const dijkstraWallMs = performance.now() - tDijkstra0;

    const tAStar0 = performance.now();
    const astarPlan = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.64,
      startLng: 110.41,
      shelters,
      targetShelterId: dijkstraPlan.selected!.shelter.shelter_id,
    });
    const astarWallMs = performance.now() - tAStar0;

    console.info(
      `[bench-60k] edges=${graph.edges.length} dijkstra=${dijkstraWallMs.toFixed(2)}ms astar=${astarWallMs.toFixed(2)}ms blocked=${dijkstraPlan.blockedEdgesCount} penalized=${dijkstraPlan.penalizedEdgesCount}`,
    );

    expect(dijkstraPlan.candidates).toHaveLength(3);
    expect(dijkstraWallMs).toBeLessThan(250);
    expect(astarPlan.selected).not.toBeNull();
    expect(astarWallMs).toBeLessThan(250);
    expect(astarPlan.selected!.weightedCostSec).toBeCloseTo(
      dijkstraPlan.selected!.weightedCostSec,
      1,
    );
  });

  test("Real Semeru OSM graph smoke test (when backend pack exists on disk)", async () => {
    const bunRuntime = (
      globalThis as {
        Bun?: {
          file: (path: string) => {
            exists: () => Promise<boolean>;
            json: () => Promise<unknown>;
          };
        };
      }
    ).Bun;

    if (!bunRuntime) {
      return;
    }

    const packPath = new URL("../../../backend/data/packs/semeru.graph.json", import.meta.url);
    const file = bunRuntime.file(packPath.pathname.replace(/^\/([A-Za-z]:)/, "$1"));
    if (!(await file.exists())) {
      return;
    }

    const realGraph = (await file.json()) as RoadGraph;
    const compiled = compileRoadGraph(realGraph);
    const shelters: ShelterItem[] = realGraph.nodes
      .filter((node) => Boolean(node.shelter_id))
      .map((node) =>
        makeShelter(
          node.shelter_id!,
          node.label || node.shelter_id!,
          node.lat,
          node.lng,
          "semeru",
        ),
      );

    expect(shelters.length).toBeGreaterThanOrEqual(3);

    const simScenarios = getFallbackSimulations("semeru");
    const hazards = parseActiveHazards(simScenarios[0].hazard_polygons);

    const plan = computeEvacuationPlan(compiled, hazards, {
      startLat: -8.176,
      startLng: 112.968,
      shelters,
      topK: 3,
    });

    console.info(
      `[semeru-real] nodes=${realGraph.nodes.length} edges=${realGraph.edges.length} compute=${plan.computeTimeMs}ms selected=${plan.selected?.shelter.name ?? "none"} candidates=${plan.candidates.length}`,
    );

    expect(plan.selected).not.toBeNull();
    expect(plan.candidates.length).toBeGreaterThanOrEqual(1);
    expect(plan.computeTimeMs).toBeLessThan(250);
    expect(plan.selected!.steps.length).toBeGreaterThanOrEqual(2);
  });

  test("Offline BFF guard performs zero fetch calls and checkLocationOffline validates CF-10 bbox", async () => {
    let fetchCalls = 0;
    const originalFetch = globalThis.fetch;
    globalThis.fetch = (async () => {
      fetchCalls += 1;
      throw new Error("Should not call fetch in forced offline mode");
    }) as unknown as typeof fetch;

    try {
      setForcedOffline(true);
      await expect(fetchJsonWithTimeout("/bff/v1/regions")).rejects.toThrow(
        OfflineModeError,
      );
      expect(fetchCalls).toBe(0);
    } finally {
      globalThis.fetch = originalFetch;
      setForcedOffline(false);
    }

    expect(isInIndonesiaBbox(-7.605, 110.426)).toBe(true);
    expect(isInIndonesiaBbox(37.77, -122.41)).toBe(false);

    const sim = getFallbackSimulations("merapi")[0];
    const mockSnapshot: UnifiedHazardSnapshot = {
      snapshot_id: "snap-test",
      region_id: "merapi",
      generated_at: "2026-12-11T00:00:00Z",
      source: "offline-test",
      volcano_summary: {
        ga_code: "MER",
        smithsonian_id: 263250,
        name: "Merapi",
        status_level: 4,
        status_label: "Level IV (Awas)",
        vona_color: "RED",
        last_var_noticenumber: null,
        official_recommendations: [],
      },
      hazard_polygons: sim.hazard_polygons,
      advisories_and_press: { press_releases: [], visual_cameras: [] },
    };

    const { shelters } = buildDiamondGraph();
    const insideResult = checkLocationOffline(-7.55, 110.446, mockSnapshot, shelters);
    expect(insideResult.offline_fallback).toBe(true);
    expect(insideResult.official_krb).toBeNull();
    expect(insideResult.offline_has_official_krb).toBe(false);
    expect(insideResult.provisional_advisory).toBeNull();
    expect(insideResult.nearest_shelter).not.toBeNull();

    const checkedKrb = checkLocationOffline(-7.55, 110.446, mockSnapshot, shelters, {
      type: "FeatureCollection",
      source: "https://vsi.esdm.go.id/",
      edition: 2010,
      features: [{
        type: "Feature",
        geometry: circlePolygon(-7.55, 110.446, 0.1),
        properties: { krb_level: 2, volcano_name: "Merapi", title: "KRB II Gunung Merapi" },
      }],
    });
    expect(checkedKrb.official_krb?.indga).toBe(2);
    expect(checkedKrb.offline_has_official_krb).toBe(true);

    expect(() => checkLocationOffline(37.77, -122.41, mockSnapshot, shelters)).toThrow();
  });

  test("A start outside official KRB III cannot unlock KRB III by snapping inside", () => {
    const { graph, shelters } = buildDiamondGraph();
    const hazards = parseActiveHazards(makeCollection([{
      type: "Feature",
      id: "krb-iii",
      geometry: circlePolygon(-7.605, 110.426, 0.05),
      properties: { hazard_type: "OFFICIAL_VOLCANO_KRB", routing_action: "HARD_BLOCK" },
    }]));
    const compiled = compileRoadGraph(graph);
    const outside = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.605, startLng: 110.425, shelters,
    });
    expect(outside.startNodeId).toBe(1);
    expect(outside.escapedFromHazard).toBe(false);
    expect(outside.selected).toBeNull();

    const inside = computeEvacuationPlan(compiled, hazards, {
      startLat: -7.605, startLng: 110.426, shelters,
    });
    expect(inside.escapedFromHazard).toBe(true);
    expect(inside.selected).not.toBeNull();
  });

  test("OfflineRouterClient falls back seamlessly in-thread when Worker is unavailable", async () => {
    const originalWorker = globalThis.Worker;
    (globalThis as { Worker?: typeof Worker }).Worker = undefined;

    try {
      const client = new OfflineRouterClient();
      const { graph, shelters } = buildDiamondGraph();
      const loaded = await client.loadGraph(graph);
      expect(loaded.regionId).toBe("merapi");
      expect(loaded.edgeCount).toBe(graph.edges.length);

      const plan = await client.findRoute({
        startLat: -7.605,
        startLng: 110.426,
        shelters,
        hazardCollections: [],
        targetShelterId: "tes-pakem",
      });
      expect(plan.selected?.shelter.shelter_id).toBe("tes-pakem");
      expect(plan.selected?.edgeIds).toEqual(["e-bridge-1", "e-bridge-2"]);
      client.terminate();
    } finally {
      (globalThis as { Worker?: typeof Worker }).Worker = originalWorker;
    }
  });

  test("Dead-end road blocked by distant HARD_BLOCK bridge stays unreachable and never downgrades", () => {
    const startNode: RoadNode = { id: 1, lat: -7.6, lng: 110.42, label: "Dusun Buntu" };
    const shelterNode: RoadNode = {
      id: 2,
      lat: -7.64,
      lng: 110.42,
      label: "TES Seberang Sungai",
      shelter_id: "tes-seberang",
    };
    const graph: RoadGraph = {
      region_id: "merapi",
      version: "dead-end-test",
      max_speed_mps: 15,
      nodes: [startNode, shelterNode],
      edges: [makeEdge("e-dead-end-bridge", startNode, shelterNode, "Jembatan Tunggal", 12, 4500)],
    };
    const shelters = [makeShelter("tes-seberang", "TES Seberang Sungai", shelterNode.lat, shelterNode.lng)];

    // Bridge collapse is centered 2.2 km south of startNode (far outside start location).
    const distantBridgeHazard = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-collapsed-bridge",
          geometry: pointBufferPolygon(-7.62, 110.42, 250, 24),
          properties: {
            hazard_type: "GROUND_MOVEMENT",
            routing_action: "HARD_BLOCK",
            title: "Jembatan Tunggal Putus Total",
          },
        },
      ]),
    );

    const compiled = compileRoadGraph(graph);
    const plan = computeEvacuationPlan(compiled, distantBridgeHazard, {
      startLat: -7.6,
      startLng: 110.42,
      shelters,
    });

    expect(plan.selected).toBeNull();
    expect(plan.candidates).toHaveLength(0);
    expect(plan.escapedFromHazard).toBe(false);
    expect(plan.blockedEdgesCount).toBe(1);

    // Off-road start whose snap line crosses a separate HARD_BLOCK must also not downgrade it.
    const snapHazard = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-between-user-and-road",
          geometry: pointBufferPolygon(-7.6, 110.41, 150, 24),
          properties: {
            hazard_type: "GROUND_MOVEMENT",
            routing_action: "HARD_BLOCK",
            title: "Longsor Lereng",
          },
        },
        {
          type: "Feature",
          id: "hz-collapsed-bridge",
          geometry: pointBufferPolygon(-7.62, 110.42, 250, 24),
          properties: {
            hazard_type: "GROUND_MOVEMENT",
            routing_action: "HARD_BLOCK",
            title: "Jembatan Tunggal Putus Total",
          },
        },
      ]),
    );

    const offRoadPlan = computeEvacuationPlan(compiled, snapHazard, {
      startLat: -7.6,
      startLng: 110.4,
      shelters,
    });
    expect(offRoadPlan.selected).toBeNull();
    expect(offRoadPlan.candidates).toHaveLength(0);
    expect(offRoadPlan.escapedFromHazard).toBe(false);

    // Exact boundary contact on a HARD_BLOCK outer ring or hole ring triggers containment cleanly.
    const squareWithHole = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-square-boundary",
          geometry: {
            type: "Polygon",
            coordinates: [
              [
                [110.4, -7.62],
                [110.44, -7.62],
                [110.44, -7.58],
                [110.4, -7.58],
                [110.4, -7.62],
              ],
              [
                [110.41, -7.61],
                [110.43, -7.61],
                [110.43, -7.59],
                [110.41, -7.59],
                [110.41, -7.61],
              ],
            ],
          },
          properties: {
            hazard_type: "VOLCANO_EXCLUSION_RADIUS",
            routing_action: "HARD_BLOCK",
            title: "Batas Zona Eksklusi",
          },
        },
      ]),
    );
    expect(findContainingHardBlockIds(-7.58, 110.42, squareWithHole)).toEqual([
      "hz-square-boundary",
    ]);
    expect(findContainingHardBlockIds(-7.59, 110.42, squareWithHole)).toEqual([
      "hz-square-boundary",
    ]);
    expect(findContainingHardBlockIds(-7.6, 110.42, squareWithHole)).toEqual([]);
  });

  test("snapNearestNode matches brute-force scan across row 0/63 boundaries, 200-point grid, real Semeru graph, and guards non-finite inputs", async () => {
    // High-aspect-ratio sparse graph including nodes strictly on row 0 (lat = -7.8) and row 63 (lat = -7.25).
    const nodes: RoadNode[] = [
      { id: 101, lat: -7.8, lng: 110.1 },
      { id: 102, lat: -7.8, lng: 110.75 },
      { id: 103, lat: -7.25, lng: 110.1 },
      { id: 104, lat: -7.25, lng: 110.75 },
      { id: 105, lat: -7.52, lng: 110.12 },
      { id: 106, lat: -7.53, lng: 110.44 },
      { id: 107, lat: -7.25, lng: 110.52 },
      { id: 108, lat: -7.8, lng: 110.35 },
      { id: 109, lat: -7.8, lng: 110.62 },
      { id: 110, lat: -7.25, lng: 110.28 },
    ];
    const compiled = compileRoadGraph({
      region_id: "merapi",
      version: "snap-exact",
      max_speed_mps: 16.7,
      nodes,
      edges: [],
    });

    const bruteForceNearest = (
      list: readonly RoadNode[],
      lat: number,
      lng: number,
    ): { nodeId: number; distanceM: number } => {
      let bestId = -1;
      let bestDist = Number.POSITIVE_INFINITY;
      for (let i = 0; i < list.length; i += 1) {
        const n = list[i];
        const d = haversineDistanceM(lat, lng, n.lat, n.lng);
        if (d < bestDist) {
          bestDist = d;
          bestId = n.id;
        }
      }
      return { nodeId: bestId, distanceM: bestDist };
    };

    // Explicit queries on/outside southern (y = 0) and northern (y = 63) edges whose nearest node
    // sits on row 0 or row 63 at a different column (x' !== x).
    const edgeProbes: [number, number][] = [
      [-7.8, 110.39], // On southern boundary (y = 0), nearest is id 108 at different col
      [-7.85, 110.39], // South of bbox (clamped y = 0), nearest is id 108 at different col
      [-7.8, 110.58], // On southern boundary (y = 0), nearest is id 109 at different col
      [-7.9, 110.58], // South of bbox (clamped y = 0), nearest is id 109 at different col
      [-7.25, 110.48], // On northern boundary (y = 63), nearest is id 107 at different col
      [-7.2, 110.48], // North of bbox (clamped y = 63), nearest is id 107 at different col
      [-7.25, 110.24], // On northern boundary (y = 63), nearest is id 110 at different col
      [-7.18, 110.24], // North of bbox (clamped y = 63), nearest is id 110 at different col
      [-6.5, 110.43], // Far north off-bbox
      [-9.0, 110.43], // Far south off-bbox
      [-7.52, 108.5], // Far west off-bbox
      [-7.52, 112.5], // Far east off-bbox
      [-6.2, 111.8], // Far northeast off-bbox
      [-8.9, 109.2], // Far southwest off-bbox
    ];

    for (const [lat, lng] of edgeProbes) {
      const snapped = snapNearestNode(compiled, lat, lng);
      const brute = bruteForceNearest(nodes, lat, lng);
      expect(snapped).not.toBeNull();
      expect(snapped!.nodeId).toBe(brute.nodeId);
    }

    // 200-point grid (20 x 10) covering sparse bbox + 0.1 deg margin on every side: 0 mismatches.
    let sparseMismatches = 0;
    const rows = 10;
    const cols = 20;
    for (let r = 0; r < rows; r += 1) {
      const lat = -7.9 + (r / (rows - 1)) * (0.75);
      for (let c = 0; c < cols; c += 1) {
        const lng = 110.0 + (c / (cols - 1)) * (0.85);
        const snapped = snapNearestNode(compiled, lat, lng);
        const brute = bruteForceNearest(nodes, lat, lng);
        if (!snapped || snapped.nodeId !== brute.nodeId) {
          sparseMismatches += 1;
        }
      }
    }
    expect(sparseMismatches).toBe(0);

    // 200-point grid (20 x 10) with 0.1 deg margins against real semeru.graph.json when present.
    const bunRuntime = (
      globalThis as {
        Bun?: {
          file: (path: string) => {
            exists: () => Promise<boolean>;
            json: () => Promise<unknown>;
          };
        };
      }
    ).Bun;
    if (bunRuntime) {
      const packPath = new URL("../../../backend/data/packs/semeru.graph.json", import.meta.url);
      const file = bunRuntime.file(packPath.pathname.replace(/^\/([A-Za-z]:)/, "$1"));
      if (await file.exists()) {
        const realGraph = (await file.json()) as RoadGraph;
        const realCompiled = compileRoadGraph(realGraph);
        const b = realCompiled.nodeGridBounds;
        const margin = 0.1;
        let realMismatches = 0;
        for (let r = 0; r < rows; r += 1) {
          const lat =
            b.minLat - margin + (r / (rows - 1)) * (b.maxLat - b.minLat + 2 * margin);
          for (let c = 0; c < cols; c += 1) {
            const lng =
              b.minLng - margin + (c / (cols - 1)) * (b.maxLng - b.minLng + 2 * margin);
            const snapped = snapNearestNode(realCompiled, lat, lng);
            const brute = bruteForceNearest(realGraph.nodes, lat, lng);
            if (
              !snapped ||
              Math.abs(snapped.distanceM - brute.distanceM) > 1e-6
            ) {
              realMismatches += 1;
            }
          }
        }
        expect(realMismatches).toBe(0);
      }
    }

    expect(snapNearestNode(compiled, Number.NaN, 110.4)).toBeNull();
    expect(snapNearestNode(compiled, -7.6, Number.POSITIVE_INFINITY)).toBeNull();
    expect(snapNearestNode(compiled, Number.NEGATIVE_INFINITY, 110.4)).toBeNull();

    const nanPlan = computeEvacuationPlan(compiled, [], {
      startLat: Number.NaN,
      startLng: 110.4,
      shelters: [],
    });
    expect(nanPlan.selected).toBeNull();
    expect(nanPlan.candidates).toHaveLength(0);
    expect(nanPlan.startNodeId).toBe(-1);
  });

  test("Handles empty graph, disconnected component, oneway rejection, duplicate coordinates, and < 1.0 soft penalty fallback", () => {
    // 1. Empty graph
    const emptyCompiled = compileRoadGraph({
      region_id: "empty",
      version: "0",
      max_speed_mps: 15,
      nodes: [],
      edges: [],
    });
    expect(snapNearestNode(emptyCompiled, -7.6, 110.4)).toBeNull();
    const emptyPlan = computeEvacuationPlan(emptyCompiled, [], {
      startLat: -7.6,
      startLng: 110.4,
      shelters: [makeShelter("tes-1", "TES 1", -7.61, 110.41)],
    });
    expect(emptyPlan.selected).toBeNull();
    expect(emptyPlan.candidates).toHaveLength(0);
    expect(emptyPlan.startNodeId).toBe(-1);

    // 2. Disconnected start component
    const d1: RoadNode = { id: 1, lat: -7.6, lng: 110.4 };
    const d2: RoadNode = { id: 2, lat: -7.605, lng: 110.4 };
    const d3: RoadNode = { id: 3, lat: -7.64, lng: 110.44 };
    const d4: RoadNode = { id: 4, lat: -7.645, lng: 110.44, shelter_id: "tes-island" };
    const disconnectedCompiled = compileRoadGraph({
      region_id: "merapi",
      version: "disc",
      max_speed_mps: 15,
      nodes: [d1, d2, d3, d4],
      edges: [
        makeEdge("e-a", d1, d2, "Pulau A"),
        makeEdge("e-b", d3, d4, "Pulau B"),
      ],
    });
    const discPlan = computeEvacuationPlan(disconnectedCompiled, [], {
      startLat: d1.lat,
      startLng: d1.lng,
      shelters: [makeShelter("tes-island", "TES Pulau B", d4.lat, d4.lng)],
    });
    expect(discPlan.selected).toBeNull();
    expect(discPlan.candidates).toHaveLength(0);

    // 3. Oneway (bidirectional: false) forward succeeds, reverse is rejected
    const o1: RoadNode = { id: 10, lat: -7.6, lng: 110.4, shelter_id: "tes-start" };
    const o2: RoadNode = { id: 20, lat: -7.61, lng: 110.4, shelter_id: "tes-end" };
    const onewayEdge: RoadEdge = {
      id: "e-oneway",
      from: o1.id,
      to: o2.id,
      bidirectional: false,
      name: "Jl. Satu Arah",
      highway_type: "primary",
      length_m: 1200,
      speed_mps: 12,
      coordinates: [
        [o1.lng, o1.lat],
        [o1.lng, o1.lat], // Duplicate consecutive vertex
        [o2.lng, o2.lat],
        [o2.lng, o2.lat], // Duplicate consecutive vertex
      ],
    };
    const onewayCompiled = compileRoadGraph({
      region_id: "merapi",
      version: "oneway",
      max_speed_mps: 15,
      nodes: [o1, o2],
      edges: [onewayEdge],
    });

    const forwardPlan = computeEvacuationPlan(onewayCompiled, [], {
      startLat: o1.lat,
      startLng: o1.lng,
      shelters: [makeShelter("tes-end", "TES Hilir", o2.lat, o2.lng)],
    });
    expect(forwardPlan.selected).not.toBeNull();
    expect(forwardPlan.selected!.edgeIds).toEqual(["e-oneway"]);
    // Duplicate consecutive coordinates must be deduplicated in emitted LineString.
    expect(forwardPlan.selected!.geometry.coordinates).toHaveLength(2);
    expect(forwardPlan.selected!.steps).toHaveLength(2);

    const reversePlan = computeEvacuationPlan(onewayCompiled, [], {
      startLat: o2.lat,
      startLng: o2.lng,
      shelters: [makeShelter("tes-start", "TES Hulu", o1.lat, o1.lng)],
    });
    expect(reversePlan.selected).toBeNull();
    expect(reversePlan.candidates).toHaveLength(0);

    // 4. Malformed < 1.0 soft penalty falls back to default 5.0 to protect A* admissibility
    const badSoftHazards = parseActiveHazards(
      makeCollection([
        {
          type: "Feature",
          id: "hz-sub-one",
          geometry: pointBufferPolygon(-7.605, 110.4, 300, 16),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: 0.25,
            title: "Abu Malformed 0.25x",
          },
        },
        {
          type: "Feature",
          id: "hz-negative",
          geometry: pointBufferPolygon(-7.605, 110.4, 300, 16),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: -2,
            title: "Abu Malformed Negatif",
          },
        },
        {
          type: "Feature",
          id: "hz-valid-one",
          geometry: pointBufferPolygon(-7.605, 110.4, 300, 16),
          properties: {
            hazard_type: "VONA_ASH_PLUME",
            routing_action: "SOFT_PENALTY",
            penalty_multiplier: 1.5,
            title: "Abu Valid 1.5x",
          },
        },
      ]),
    );
    expect(badSoftHazards).toHaveLength(3);
    expect(badSoftHazards[0].penaltyMultiplier).toBe(5.0);
    expect(badSoftHazards[1].penaltyMultiplier).toBe(5.0);
    expect(badSoftHazards[2].penaltyMultiplier).toBe(1.5);
  });
});
