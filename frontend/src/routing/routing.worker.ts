import type {
  EvacuationPlanResponse,
  GeoJsonFeatureCollection,
  RoadGraph,
  ShelterItem,
  ZoneExitPlan,
} from "../types/models";
import {
  type CompiledRoadGraph,
  compileRoadGraph,
  computeEvacuationPlan,
  computeZoneExitPlan,
  type ZoneExitRouteOptions,
} from "./dijkstraAStar";
import { parseActiveHazards } from "./geometry";

export type RoutingWorkerRequest =
  | {
      id: number;
      type: "LOAD_GRAPH";
      graph: RoadGraph;
    }
  | {
      id: number;
      type: "FIND_ROUTE";
      startLat: number;
      startLng: number;
      maxStartSnapDistanceM?: number;
      shelters: ShelterItem[];
      hazardCollections: (GeoJsonFeatureCollection | null | undefined)[];
      targetShelterId?: string | null;
      previousEdgeIds?: string[];
      closedPoskoEdgeIds?: string[];
      topK?: number;
    }
  | {
      id: number;
      type: "FIND_ZONE_EXIT";
      options: ZoneExitRouteOptions;
      hazardCollections: (GeoJsonFeatureCollection | null | undefined)[];
    };

export type RoutingWorkerResponse =
  | {
      id: number;
      type: "LOAD_GRAPH_OK";
      regionId: string;
      nodeCount: number;
      edgeCount: number;
      compileTimeMs: number;
    }
  | {
      id: number;
      type: "FIND_ROUTE_OK";
      result: EvacuationPlanResponse;
    }
  | {
      id: number;
      type: "FIND_ZONE_EXIT_OK";
      result: ZoneExitPlan;
    }
  | {
      id: number;
      type: "ERROR";
      message: string;
    };

interface WorkerLikeScope {
  onmessage: ((event: MessageEvent<RoutingWorkerRequest>) => void) | null;
  postMessage: (message: RoutingWorkerResponse) => void;
}

let compiledGraph: CompiledRoadGraph | null = null;

const workerScope = globalThis as unknown as WorkerLikeScope;

workerScope.onmessage = (event: MessageEvent<RoutingWorkerRequest>) => {
  const req = event.data;
  try {
    if (req.type === "LOAD_GRAPH") {
      const t0 = performance.now();
      compiledGraph = compileRoadGraph(req.graph);
      const compileTimeMs = Math.round((performance.now() - t0) * 100) / 100;
      workerScope.postMessage({
        id: req.id,
        type: "LOAD_GRAPH_OK",
        regionId: compiledGraph.regionId,
        nodeCount: compiledGraph.nodeCount,
        edgeCount: compiledGraph.edgeCount,
        compileTimeMs,
      });
      return;
    }

    if (req.type === "FIND_ROUTE" || req.type === "FIND_ZONE_EXIT") {
      if (!compiledGraph) {
        workerScope.postMessage({
          id: req.id,
          type: "ERROR",
          message: "Graf jalan wilayah belum dimuat ke mesin routing.",
        });
        return;
      }
      const hazards = parseActiveHazards(req.hazardCollections, req.type === "FIND_ZONE_EXIT");
      if (req.type === "FIND_ZONE_EXIT") {
        const result = computeZoneExitPlan(compiledGraph, hazards, req.options);
        workerScope.postMessage({ id: req.id, type: "FIND_ZONE_EXIT_OK", result });
        return;
      }
      const result = computeEvacuationPlan(compiledGraph, hazards, {
        startLat: req.startLat,
        startLng: req.startLng,
        maxStartSnapDistanceM: req.maxStartSnapDistanceM,
        shelters: req.shelters,
        targetShelterId: req.targetShelterId,
        previousEdgeIds: req.previousEdgeIds,
        closedPoskoEdgeIds: req.closedPoskoEdgeIds,
        topK: req.topK,
      });
      workerScope.postMessage({
        id: req.id,
        type: "FIND_ROUTE_OK",
        result,
      });
    }
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    workerScope.postMessage({
      id: req.id,
      type: "ERROR",
      message,
    });
  }
};
