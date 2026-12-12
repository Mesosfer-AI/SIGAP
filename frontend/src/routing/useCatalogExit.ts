import { useEffect, useMemo, useState } from "react";
import { fetchJsonWithTimeout } from "../api/bffClient";
import type { RoadGraph, VolcanoCatalogHazards, VolcanoCatalogItem, ZoneExitRoute } from "../types/models";
import {
  GPS_ROUTE_MAX_AGE_MS,
  MAX_START_SNAP_DISTANCE_M,
  isRoutableSnapDistance,
  type MapCoordinate,
} from "./evacuationOrigin";
import { findContainingHazardIds, parseActiveHazards } from "./geometry";
import { isWithinNavigationBounds } from "./navigationProgress";
import { OfflineRouterClient } from "./routerClient";

type Origin = MapCoordinate & ({ source: "manual" } | { source: "gps"; acquiredAt: number });
type CatalogRoads = RoadGraph & { bbox: [number, number, number, number] };
type ExitResult = { route: ZoneExitRoute | null; message: string };

async function loadRoads(code: string, router: OfflineRouterClient, signal: AbortSignal) {
  const graph = await fetchJsonWithTimeout<CatalogRoads>(
    `/bff/v1/volcanoes/${encodeURIComponent(code)}/roads`,
    { signal },
    55_000,
  );
  signal.throwIfAborted();
  const bounds = graph.bbox;
  if (graph.region_id !== code.toLowerCase() || !graph.nodes?.length || !graph.edges?.length ||
    !Array.isArray(bounds) || bounds.length !== 4 || !bounds.every(Number.isFinite) ||
    bounds[0] >= bounds[2] || bounds[1] >= bounds[3]) {
    throw new Error("Jaringan jalan tidak sesuai dengan gunung yang dipilih.");
  }
  await router.loadGraph(graph);
  return bounds;
}

export function useCatalogExit(
  volcano: VolcanoCatalogItem | undefined,
  zones: { response: VolcanoCatalogHazards | null; loading: boolean },
  position: Origin | null,
  isOffline: boolean,
) {
  const [attempt, setAttempt] = useState(0);
  const retry = () => setAttempt((value) => value + 1);
  const { response, loading } = zones;
  const hazards = useMemo(() => {
    if (!response) return [];
    const { official_krb_zones: krb, hazard_polygons: recommendations } = response;
    const parsed = parseActiveHazards([krb, recommendations], true);
    if (parsed.length !== (krb?.features.length ?? 0) + recommendations.features.length ||
      parsed.some((hazard) => hazard.isSimulated)) return [];
    return parsed;
  }, [response]);

  const acquiredAt = position?.source === "gps" ? position.acquiredAt : null;
  const [expiredFix, setExpiredFix] = useState<number | null>(null);
  useEffect(() => {
    if (!volcano || acquiredAt === null || !Number.isFinite(acquiredAt)) return;
    const remaining = acquiredAt + GPS_ROUTE_MAX_AGE_MS - Date.now();
    const timer = window.setTimeout(() => setExpiredFix(acquiredAt), Math.max(0, remaining));
    return () => window.clearTimeout(timer);
  }, [volcano, acquiredAt]);

  function checkOrigin() {
    if (!volcano) return "";
    if (isOffline) return "Sambungkan ke internet untuk memeriksa zona dan jalan.";
    if (loading) return "Memeriksa zona bahaya…";
    if (!response || response.recommendation_status === "unavailable") {
      return "Data rekomendasi MAGMA belum tersedia untuk pencarian rute.";
    }
    if (!hazards.length) return "Batas zona untuk mencari rute belum tersedia.";
    if (!position) return "Gunakan GPS atau pilih titik awal di peta.";
    if (acquiredAt !== null && (!Number.isFinite(acquiredAt) || acquiredAt === expiredFix ||
      Date.now() - acquiredAt >= GPS_ROUTE_MAX_AGE_MS)) {
      return "Perbarui lokasi GPS untuk mencari rute.";
    }
    if (!findContainingHazardIds(position.lat, position.lng, hazards).length) {
      return "Titik awal berada di luar zona yang terpetakan.";
    }
    return null;
  }

  // Keep the compiled road network while GPS fixes change within the mapped zones.
  const blocked = checkOrigin();
  const code = blocked === null ? volcano?.code : undefined;
  const network = useMemo(() => code ? { code, attempt } : null, [code, attempt]);
  const [roads, setRoads] = useState<{
    network: NonNullable<typeof network>;
    router: OfflineRouterClient;
    bounds: CatalogRoads["bbox"] | null;
  } | null>(null);
  useEffect(() => {
    if (!network) return;
    const request = new AbortController();
    const router = new OfflineRouterClient();
    loadRoads(network.code, router, request.signal)
      .then((bounds) => {
        if (!request.signal.aborted) setRoads({ network, router, bounds });
      })
      .catch(() => {
        if (!request.signal.aborted) setRoads({ network, router, bounds: null });
      });
    return () => {
      request.abort();
      router.terminate();
      setRoads(null);
    };
  }, [network]);

  const lat = position?.lat;
  const lng = position?.lng;
  const query = useMemo(() => {
    if (!network || roads?.network !== network || !roads.bounds || !response ||
      lat === undefined || lng === undefined) return null;
    return { lat, lng, bounds: roads.bounds, router: roads.router, response };
  }, [network, roads, response, lat, lng]);
  const [result, setResult] = useState<(ExitResult & { query: NonNullable<typeof query> }) | null>(null);
  useEffect(() => {
    if (!query) {
      setResult(null);
      return;
    }
    let active = true;
    const { router, response, bounds, lat, lng } = query;
    if (!isWithinNavigationBounds(query, bounds)) {
      setResult({ query, route: null, message: "Titik awal di luar cakupan jaringan jalan." });
      return;
    }
    router.findZoneExit({
      startLat: lat, startLng: lng, bounds, maxStartSnapDistanceM: MAX_START_SNAP_DISTANCE_M,
    }, [response.official_krb_zones, response.hazard_polygons])
      .then((plan) => {
        if (!active) return;
        const route = plan.selected;
        const message = route
          ? "Jalur keluar ditemukan."
          : !isRoutableSnapDistance(plan.startSnapDistanceM)
            ? "Titik awal terlalu jauh dari jalan yang terpetakan."
            : "Jalur keluar belum ditemukan di jaringan jalan yang tersedia.";
        setResult({ query, route, message });
      })
      .catch(() => {
        if (active) setResult({ query, route: null, message: "Pencarian rute gagal. Coba lagi." });
      });
    return () => { active = false; };
  }, [query]);

  const base = { route: null, loading: false, retry, hazards, canRetry: false };
  if (blocked !== null) return { ...base, message: blocked, loading: loading && !isOffline };
  if (roads?.network === network && !roads.bounds) {
    return { ...base, message: "Jaringan jalan belum tersedia. Coba lagi.", canRetry: true };
  }
  if (result && result.query === query) {
    return { ...base, route: result.route, message: result.message, canRetry: !result.route };
  }
  return { ...base, message: query ? "Mencari rute keluar zona…" : "Memuat jaringan jalan…", loading: true };
}
