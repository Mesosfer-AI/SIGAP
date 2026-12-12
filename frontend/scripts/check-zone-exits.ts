import { join } from "node:path";
import { compileRoadGraph, computeZoneExitPlan } from "../src/routing/dijkstraAStar";
import { MAX_START_SNAP_DISTANCE_M } from "../src/routing/evacuationOrigin";
import { findContainingHazardIds, parseActiveHazards } from "../src/routing/geometry";
import type { GeoJsonFeatureCollection, RegionDefinition, RoadGraph } from "../src/types/models";

const [packDir, regionId, sampleArgument = "500"] = Bun.argv.slice(2);
if (!packDir || !regionId || !/^[a-z0-9-]{1,64}$/.test(regionId)) {
  throw new Error("Usage: bun frontend/scripts/check-zone-exits.ts <staging-dir> <region-id> [sample-limit]");
}
const sampleLimit = Number(sampleArgument);
if (!Number.isSafeInteger(sampleLimit) || sampleLimit < 1) throw new Error("Invalid sample limit.");

const definition: RegionDefinition = await Bun.file(join(packDir, `${regionId}.region.json`)).json();
const graph: RoadGraph = await Bun.file(join(packDir, `${regionId}.graph.json`)).json();
const official: GeoJsonFeatureCollection = await Bun.file(join(packDir, `${regionId}.krb.geojson`)).json();
if (definition.region_id !== regionId || graph.region_id !== regionId || !graph.nodes.length || !graph.edges.length) {
  throw new Error("The region definition and road graph do not match.");
}

const actions = new Map([[1, "INFO_ONLY"], [2, "SOFT_PENALTY"], [3, "HARD_BLOCK"]]);
const zones = parseActiveHazards({
  type: "FeatureCollection",
  features: official.features.map((feature, index) => {
    const level = Number(feature.properties.indga);
    const routingAction = actions.get(level);
    if (!routingAction) throw new Error(`Unsupported KRB level in feature ${index}`);
    return {
      ...feature,
      id: `krb-${regionId}-${index}`,
      properties: { hazard_type: "OFFICIAL_VOLCANO_KRB", routing_action: routingAction, krb_level: level },
    };
  }),
}, true);
if (zones.length !== official.features.length || !zones.length) throw new Error("KRB zones could not be parsed.");

const compiled = compileRoadGraph(graph);
const origins = graph.nodes.filter(({ lat, lng }) => findContainingHazardIds(lat, lng, zones).length > 0);
const sampleSize = Math.min(origins.length, sampleLimit);
let withRoute = 0;
for (let index = 0; index < sampleSize; index += 1) {
  const origin = origins[Math.floor(index * origins.length / sampleSize)];
  const plan = computeZoneExitPlan(compiled, zones, {
    startLat: origin.lat,
    startLng: origin.lng,
    bounds: definition.bbox,
    maxStartSnapDistanceM: MAX_START_SNAP_DISTANCE_M,
  });
  if (!plan.selected) continue;
  const { lat, lng } = plan.selected.destination;
  if (findContainingHazardIds(lat, lng, zones).length) {
    throw new Error(`The exit for graph node ${origin.id} lies inside mapped KRB.`);
  }
  withRoute += 1;
}
console.log(JSON.stringify({ region: definition.name, originsInsideKrb: origins.length, checked: sampleSize,
  withRoute, withoutRoute: sampleSize - withRoute }));
if (!withRoute) process.exitCode = 1;
