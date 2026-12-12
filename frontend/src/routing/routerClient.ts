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
import type {
  RoutingWorkerRequest,
  RoutingWorkerResponse,
} from "./routing.worker";

export interface LoadGraphResult {
  regionId: string;
  nodeCount: number;
  edgeCount: number;
  compileTimeMs: number;
}

export interface FindRouteParams {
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

interface PendingRequest {
  resolve: (response: RoutingWorkerResponse) => void;
  reject: (error: Error) => void;
}

export class OfflineRouterClient {
  private worker: Worker | null = null;
  private fallbackGraph: CompiledRoadGraph | null = null;
  private nextId = 1;
  private pending = new Map<number, PendingRequest>();

  private ensureWorker(): Worker | null {
    if (this.worker) {
      return this.worker;
    }
    if (typeof Worker === "undefined") {
      return null;
    }
    try {
      const worker = new Worker(
        new URL("./routing.worker.ts", import.meta.url),
        { type: "module" },
      );
      worker.onmessage = (event: MessageEvent<RoutingWorkerResponse>) => {
        const msg = event.data;
        const entry = this.pending.get(msg.id);
        if (!entry) {
          return;
        }
        this.pending.delete(msg.id);
        if (msg.type === "ERROR") {
          entry.reject(new Error(msg.message));
        } else {
          entry.resolve(msg);
        }
      };
      worker.onerror = (event: ErrorEvent) => {
        const err = new Error(
          event.message || "Gagal menjalankan Web Worker mesin routing.",
        );
        for (const [, entry] of this.pending) {
          entry.reject(err);
        }
        this.pending.clear();
        this.worker = null;
      };
      this.worker = worker;
      return worker;
    } catch {
      return null;
    }
  }

  private send(request: RoutingWorkerRequest): Promise<RoutingWorkerResponse> {
    const worker = this.ensureWorker();
    if (!worker) {
      return Promise.reject(new Error("Web Worker tidak tersedia"));
    }
    return new Promise<RoutingWorkerResponse>((resolve, reject) => {
      this.pending.set(request.id, { resolve, reject });
      worker.postMessage(request);
    });
  }

  async loadGraph(graph: RoadGraph): Promise<LoadGraphResult> {
    const worker = this.ensureWorker();
    if (!worker) {
      const t0 = performance.now();
      this.fallbackGraph = compileRoadGraph(graph);
      return {
        regionId: this.fallbackGraph.regionId,
        nodeCount: this.fallbackGraph.nodeCount,
        edgeCount: this.fallbackGraph.edgeCount,
        compileTimeMs: Math.round((performance.now() - t0) * 100) / 100,
      };
    }

    const id = this.nextId;
    this.nextId += 1;
    const response = await this.send({ id, type: "LOAD_GRAPH", graph });
    if (response.type !== "LOAD_GRAPH_OK") {
      throw new Error("Respons muat graf jalan tidak valid.");
    }
    return {
      regionId: response.regionId,
      nodeCount: response.nodeCount,
      edgeCount: response.edgeCount,
      compileTimeMs: response.compileTimeMs,
    };
  }

  async findRoute(params: FindRouteParams): Promise<EvacuationPlanResponse> {
    const worker = this.ensureWorker();
    if (!worker) {
      if (!this.fallbackGraph) {
        throw new Error("Graf jalan wilayah belum dimuat ke mesin routing.");
      }
      const hazards = parseActiveHazards(params.hazardCollections);
      return computeEvacuationPlan(this.fallbackGraph, hazards, {
        startLat: params.startLat,
        startLng: params.startLng,
        maxStartSnapDistanceM: params.maxStartSnapDistanceM,
        shelters: params.shelters,
        targetShelterId: params.targetShelterId,
        previousEdgeIds: params.previousEdgeIds,
        closedPoskoEdgeIds: params.closedPoskoEdgeIds,
        topK: params.topK,
      });
    }

    const id = this.nextId;
    this.nextId += 1;
    const response = await this.send({
      id,
      type: "FIND_ROUTE",
      startLat: params.startLat,
      startLng: params.startLng,
      maxStartSnapDistanceM: params.maxStartSnapDistanceM,
      shelters: params.shelters,
      hazardCollections: params.hazardCollections,
      targetShelterId: params.targetShelterId,
      previousEdgeIds: params.previousEdgeIds,
      closedPoskoEdgeIds: params.closedPoskoEdgeIds,
      topK: params.topK,
    });
    if (response.type !== "FIND_ROUTE_OK") {
      throw new Error("Respons perhitungan rute evakuasi tidak valid.");
    }
    return response.result;
  }

  async findZoneExit(
    options: ZoneExitRouteOptions,
    hazardCollections: FindRouteParams["hazardCollections"],
  ): Promise<ZoneExitPlan> {
    if (!this.ensureWorker()) {
      if (!this.fallbackGraph) throw new Error("Graf jalan wilayah belum dimuat ke mesin routing.");
      return computeZoneExitPlan(this.fallbackGraph, parseActiveHazards(hazardCollections, true), options);
    }
    const response = await this.send({ id: this.nextId++, type: "FIND_ZONE_EXIT", options, hazardCollections });
    if (response.type !== "FIND_ZONE_EXIT_OK") throw new Error("Respons perhitungan rute keluar zona tidak valid.");
    return response.result;
  }

  terminate(): void {
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
    }
    for (const [, entry] of this.pending) {
      entry.reject(new Error("Mesin routing dihentikan."));
    }
    this.pending.clear();
  }
}

export const routerClient = new OfflineRouterClient();
