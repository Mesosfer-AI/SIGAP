import { HazardCredit } from "./components/HazardCredit";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { liveQuery } from "dexie";
import {
  FALLBACK_REGIONS,
  checkLocation,
  downloadPmtilesBlob,
  fetchHazardSnapshot,
  fetchRegionPack,
  fetchRegions,
  fetchReports,
  flushOutboxReports,
  submitOrQueueReport,
} from "./api/bffClient";
import { useVolcanoCatalog } from "./api/volcanoCatalog";
import { useEvacuationSites } from "./api/evacuationSites";
import { ActiveNavigationPanel } from "./components/ActiveNavigationPanel";
import {
  CloseIcon,
  DownloadPackIcon,
  FullscreenIcon,
  InfoCircleIcon,
  InfoFeedIcon,
  MapPanelIcon,
  RouteSafeIcon,
  VolunteerBarrierIcon,
} from "./components/Icons";
import { LandingPage } from "./components/LandingPage";
import { VolcanoOverview } from "./components/VolcanoOverview";
import { EvacuationSitesPanel, SiteProposalForm } from "./components/EvacuationSitesPanel";
import {
  OfflinePackPanel,
  type PackDownloadProgress,
} from "./components/OfflinePackPanel";
import { PvmbgInfoPanel } from "./components/PvmbgInfoPanel";
import { SituationPanel } from "./components/SituationPanel";
import { TopStatusBar } from "./components/TopStatusBar";
import { VolunteerReportPanel } from "./components/VolunteerReportPanel";
import {
  db,
  deleteRegionPackOffline,
  getCachedSnapshot,
  getMeta,
  getRegionPackStatus,
  listOutboxForRegion,
  saveRegionPackOffline,
  setMeta,
  type OfflinePackStatus,
} from "./db/database";
import type { MapTheme } from "./map/basemapStyle";
import { readCurrentStandalone, usePwaInstall } from "./hooks/usePwaInstall";
import { useDisasterAlerts } from "./hooks/useDisasterAlerts";
import { DisasterAlertBanner } from "./components/DisasterAlertBanner";
import { SnapshotStatusBanner } from "./components/SnapshotStatusBanner";
import { createPoskoClosureAlert, detectDisasterAlert } from "./utils/disasterAlert";
import { EvacuationMap } from "./map/EvacuationMap";
import {
  registerOfflinePmtilesBlob,
  unregisterOfflinePmtilesBlob,
} from "./map/pmtilesProtocol";
import { PoskoPanel } from "./posko/PoskoPanel";
import { readPoskoUpdates, savePoskoUpdates } from "./posko/store";
import { createPoskoVerifier, poskoGraphId, type PoskoGraphScope, type PoskoUpdate } from "./posko/updates";
import { routerClient } from "./routing/routerClient";
import { useCatalogExit } from "./routing/useCatalogExit";
import { useGpsZone } from "./routing/useGpsZone";
import { freshPosition } from "./routing/gpsZone";
import { evacuationZones } from "./routing/dijkstraAStar";
import {
  type GeoJsonFeatureCollection,
  type LocationCheckResponse,
  type OfficialKrbZones,
  type OutboxReport,
  type RegionDefinition,
  type ReportCategory,
  type RoadGraph,
  type UnifiedHazardSnapshot,
  type VolunteerReport,
  type ZoneExitPlan,
  type ZoneExitRoute,
} from "./types/models";
import {
  buildVolunteerHazardCollection,
  formatDistance,
  formatCoords,
  mergeVolunteerReports,
} from "./utils/format";
import { speakIndonesian, stopSpeech } from "./utils/voice";
import { getSnapshotFreshness } from "./utils/snapshotFreshness";
import { isWithinNavigationBounds, navigationProgress, type NavigationFix } from "./routing/navigationProgress";
import { findContainingHazardIds, haversineDistanceM, parseActiveHazards } from "./routing/geometry";
import {
  gpsErrorMessage,
  GPS_ROUTE_MAX_AGE_MS,
  MAX_GPS_ACCURACY_M,
  isRoutableSnapDistance,
  isUsableGpsFix,
  MAX_START_SNAP_DISTANCE_M,
  suggestedEvacuationRegion,
  type MapCoordinate,
} from "./routing/evacuationOrigin";

type ActiveScreen = "situation" | "navigate" | "packs" | "info" | "report";
type EvacuationOrigin = MapCoordinate & {
  label: string;
} & ({ source: "gps"; acquiredAt: number } | { source: "manual" });
type LiveNavigationFix = NavigationFix & { acquiredAt: number };
const POSKO_PUBLIC_KEY = import.meta.env.VITE_POSKO_PUBLIC_KEY?.trim() ?? "";
const NO_POSKO_UPDATES: readonly PoskoUpdate[] = [];
const EMPTY_HAZARD_COLLECTION: GeoJsonFeatureCollection = { type: "FeatureCollection", features: [] };
const UNAVAILABLE_REGION_GRAPH = "Graf jalan wilayah belum tersedia. Sambungkan aplikasi ke internet dan unduh ulang paket jika pernah memakai versi lama.";

function requireRegionGraph(graph: RoadGraph, regionId: string, availableLocally?: boolean): void {
  if (graph.region_id !== regionId || availableLocally !== true) {
    throw new Error(UNAVAILABLE_REGION_GRAPH);
  }
}

function readInitialTheme(): MapTheme {
  if (typeof window === "undefined") {
    return "light";
  }
  try {
    const saved = window.localStorage.getItem("sigap-theme");
    if (saved === "dark" || saved === "light") {
      return saved;
    }
  } catch {
    // Ignore restricted storage access.
  }
  return "light";
}

function readInitialLandingState(): boolean {
  if (typeof window === "undefined" || readCurrentStandalone()) {
    return false;
  }
  if (new URLSearchParams(window.location.search).get("app") === "1") {
    return false;
  }
  return true;
}

function generateLocalId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `loc-${Date.now()}-${Math.random().toString(16).slice(2, 10)}`;
}

export function App() {
  const [theme, setTheme] = useState<MapTheme>(readInitialTheme);
  const toggleTheme = useCallback(() => {
    setTheme((prev) => (prev === "dark" ? "light" : "dark"));
  }, []);
  const pwaInstall = usePwaInstall();
  const [showLanding, setShowLanding] = useState<boolean>(readInitialLandingState);
  const [centerMapOnDevice, setCenterMapOnDevice] = useState(true);
  const [activeScreen, setActiveScreen] = useState<ActiveScreen>("situation");
  const isNavigating = activeScreen === "navigate";
  const mobileScreenUsesMap = activeScreen === "situation" || activeScreen === "report";
  const [mapViewMode, setMapViewMode] = useState<"normal" | "fullscreen" | "closed">("normal");
  const [mobileSituationInfoOpen, setMobileSituationInfoOpen] = useState(false);
  const isMapClosed = !isNavigating && mapViewMode === "closed";
  const isMapFullscreen = !isNavigating && mapViewMode === "fullscreen";
  const [poskoOpen, setPoskoOpen] = useState(false);

  useEffect(() => {
    if (!isMapFullscreen) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMapViewMode("normal");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => {
      document.body.style.overflow = previousOverflow;
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [isMapFullscreen]);

  useEffect(() => {
    if (mapViewMode !== "closed" || typeof window === "undefined" || !window.matchMedia) return;
    const mediaQuery = window.matchMedia("(min-width: 1024px)");
    if (mediaQuery.matches) {
      setMapViewMode("normal");
      return;
    }
    const onChange = (event: MediaQueryListEvent) => {
      if (event.matches) {
        setMapViewMode("normal");
      }
    };
    mediaQuery.addEventListener("change", onChange);
    return () => mediaQuery.removeEventListener("change", onChange);
  }, [mapViewMode]);

  const [browserOnline, setBrowserOnline] = useState<boolean>(() =>
    typeof navigator !== "undefined" ? navigator.onLine !== false : true,
  );
  const isOffline = !browserOnline;
  const disasterAlerts = useDisasterAlerts();
  const [catalogVolcanoCode, setCatalogVolcanoCode] = useState<string | null>(null);
  const volcanoCatalog = useVolcanoCatalog(isOffline, catalogVolcanoCode);
  const catalogVolcano = volcanoCatalog.catalog?.volcanoes.find((item) => item.code === catalogVolcanoCode);
  const catalogKrb = volcanoCatalog.hazards.officialKrbZones;
  const catalogRecommendations = volcanoCatalog.hazards.response?.hazard_polygons;
  const catalogNotice = volcanoCatalog.catalog?.source === "krb"
    ? "Daftar dari peta KRB PVMBG. Katalog MAGMA belum tersedia."
    : volcanoCatalog.catalog?.source === "saved"
      ? "Katalog MAGMA tersimpan. Status aktivitas belum diperbarui." : null;
  const hasSummit = catalogVolcano?.latitude != null && catalogVolcano.longitude != null;
  // Frame the KRB polygons without labeling their first vertex as a summit.
  const shape = catalogKrb?.features[0]?.geometry;
  const anchor = shape?.type === "Polygon" ? shape.coordinates[0]?.[0]
    : shape?.type === "MultiPolygon" ? shape.coordinates[0]?.[0]?.[0] : undefined;
  const catalogLat = hasSummit ? catalogVolcano.latitude : anchor?.[1];
  const catalogLng = hasSummit ? catalogVolcano.longitude : anchor?.[0];
  const catalogMapRegion = useMemo(() => {
    if (!catalogVolcano || catalogLat == null || catalogLng == null ||
      !Number.isFinite(catalogLat) || !Number.isFinite(catalogLng)) return null;
    return {
      region_id: `catalog:${catalogVolcano.code}`,
      name: catalogVolcano.name,
      center_lat: catalogLat,
      center_lng: catalogLng,
      bbox: [catalogLng - 0.12, catalogLat - 0.12, catalogLng + 0.12, catalogLat + 0.12] as [number, number, number, number],
    };
  }, [catalogVolcano, catalogLat, catalogLng]);

  const [regions, setRegions] = useState<RegionDefinition[]>([...FALLBACK_REGIONS]);
  const [selectedRegionId, setSelectedRegionId] = useState<string>("merapi");
  const evacuationSites = useEvacuationSites(selectedRegionId, isOffline);
  const [destinationSiteId, setDestinationSiteId] = useState<string | null>(null);
  const destinationSite = evacuationSites.sites.find((site) => site.id === destinationSiteId);
  const [reportMode, setReportMode] = useState<"road" | "site">("road");
  const [sitePin, setSitePin] = useState<MapCoordinate | null>(null);

  const [packStatuses, setPackStatuses] = useState<Record<string, OfflinePackStatus>>({});
  const [offlinePmtilesUrls, setOfflinePmtilesUrls] = useState<
    Record<string, string | undefined>
  >({});
  const [downloadProgress, setDownloadProgress] = useState<PackDownloadProgress | null>(
    null,
  );
  const [packError, setPackError] = useState<string | null>(null);

  const [roadGraph, setRoadGraph] = useState<RoadGraph | null>(null);
  const [boundPoskoGraph, setBoundPoskoGraph] = useState<{ graph: RoadGraph; scope: PoskoGraphScope | null } | null>(null);
  const [savedPosko, setSavedPosko] = useState<{ key: string; updates: PoskoUpdate[] } | null>(null);
  const poskoScope = boundPoskoGraph?.graph === roadGraph && roadGraph.region_id === selectedRegionId
    ? boundPoskoGraph.scope
    : null;
  const poskoScopeKey = poskoScope ? `posko/${POSKO_PUBLIC_KEY}/${poskoScope.regionId}/${poskoScope.graphId}` : null;
  const poskoUpdates = savedPosko?.key === poskoScopeKey ? savedPosko.updates : NO_POSKO_UPDATES;
  const poskoHydrating = Boolean(POSKO_PUBLIC_KEY && globalThis.crypto?.subtle && roadGraph && (
    boundPoskoGraph?.graph !== roadGraph || (poskoScopeKey && savedPosko?.key !== poskoScopeKey)
  ));
  const closedPoskoEdgeIds = useMemo(
    () => poskoUpdates.filter((update) => update.closed).map((update) => update.edgeId),
    [poskoUpdates],
  );
  const poskoClosedLines = useMemo<GeoJsonFeatureCollection>(() => {
    const closed = new Set(closedPoskoEdgeIds);
    const edges = closed.size > 0 ? roadGraph?.edges.filter((edge) => closed.has(edge.id)) ?? [] : [];
    return {
      type: "FeatureCollection",
      features: edges.map((edge) => ({
        type: "Feature",
        id: edge.id,
        geometry: { type: "LineString", coordinates: edge.coordinates },
        properties: { title: "Ruas ditutup oleh posko" },
      })),
    };
  }, [closedPoskoEdgeIds, roadGraph]);
  const [graphReady, setGraphReady] = useState(false);
  const routeGraphReady = graphReady && roadGraph?.region_id === selectedRegionId;
  const [graphLoading, setGraphLoading] = useState(false);

  const [storedSnapshot, setSnapshot] = useState<UnifiedHazardSnapshot | null>(null);
  const snapshot = storedSnapshot?.region_id === selectedRegionId ? storedSnapshot : null;
  const hasCurrentHazards = !isOffline && snapshot?.delivery === "current" &&
    getSnapshotFreshness(snapshot.generated_at) === "recent" && snapshot.volcano_summary.status_level > 0;
  const [krbByRegion, setKrbByRegion] = useState<Record<string, OfficialKrbZones>>({});
  const officialKrbZones = krbByRegion[selectedRegionId];
  const hasKrbCoverage = Boolean(officialKrbZones?.features.length);
  const [snapshotLoading, setSnapshotLoading] = useState(false);
  const [snapshotError, setSnapshotError] = useState<string | null>(null);

  const [outboxReports, setOutboxReports] = useState<OutboxReport[]>([]);
  const [serverReports, setServerReports] = useState<VolunteerReport[]>([]);
  const [reportSubmitting, setReportSubmitting] = useState(false);
  const [reportSyncing, setReportSyncing] = useState(false);
  const [reportFeedback, setReportFeedback] = useState<{
    kind: "success" | "error";
    message: string;
  } | null>(null);

  const [userLocation, setUserLocation] = useState<EvacuationOrigin | null>(null);
  const [reportPin, setReportPin] = useState<MapCoordinate | null>(null);
  const [manualLocationPicking, setManualLocationPicking] = useState(false);
  const [manualLocationPin, setManualLocationPin] = useState<MapCoordinate | null>(null);
  const isSituationScreen = activeScreen === "situation";
  const showMobileSituationPanel =
    !isSituationScreen || mobileSituationInfoOpen || manualLocationPicking;

  const [locationCheck, setLocationCheck] = useState<LocationCheckResponse | null>(null);
  const [locationLoading, setLocationLoading] = useState(false);
  const [locationError, setLocationError] = useState<string | null>(null);
  const locationCheckIdRef = useRef(0);
  const [gpsError, setGpsError] = useState<string | null>(null);
  const [gpsSearching, setGpsSearching] = useState(false);
  const [approximateGpsPosition, setApproximateGpsPosition] = useState<
    (MapCoordinate & { label: string; accuracy: number; acquiredAt: number }) | null
  >(null);
  useEffect(() => {
    if (!approximateGpsPosition) return;
    const timeout = window.setTimeout(
      () => setApproximateGpsPosition(null),
      Math.max(0, approximateGpsPosition.acquiredAt + GPS_ROUTE_MAX_AGE_MS - Date.now()),
    );
    return () => window.clearTimeout(timeout);
  }, [approximateGpsPosition]);
  const autoGps = centerMapOnDevice && userLocation?.source === "gps" &&
    activeScreen === "situation" && !manualLocationPicking && !gpsSearching;
  const gpsZone = useGpsZone(autoGps ? userLocation : null, regions, isOffline);
  const detectedCode = gpsZone?.code;
  const matchedRegion = regions.find((r) => r.volcano_code === detectedCode);
  const gpsMatchesRegion = !gpsZone?.limited && matchedRegion?.region_id === selectedRegionId;
  const catalogExit = useCatalogExit(
    showLanding ? undefined : catalogVolcano,
    volcanoCatalog.hazards,
    manualLocationPicking || gpsSearching || (autoGps && (gpsZone?.limited || detectedCode !== catalogVolcano?.code))
      ? null : userLocation,
    isOffline,
  );
  const cancelGpsRequestRef = useRef<(() => void) | null>(null);
  const attemptedGpsRef = useRef(false);
  const [navigationFix, setNavigationFix] = useState<LiveNavigationFix | null>(null);
  const navigationFixRef = useRef<LiveNavigationFix | null>(null);
  const [gpsRerouteRequest, setGpsRerouteRequest] = useState(0);
  const [navigationGpsStatus, setNavigationGpsStatus] = useState<string | null>(null);

  const [evacuationPlan, setEvacuationPlan] = useState<ZoneExitPlan | null>(
    null,
  );
  const routeClosedByPosko = evacuationPlan?.selected?.edgeIds.some((id) => closedPoskoEdgeIds.includes(id));
  const [previousBlockedRoute, setPreviousBlockedRoute] =
    useState<ZoneExitRoute | null>(null);
  const [routingLoading, setRoutingLoading] = useState(false);
  const [routingError, setRoutingError] = useState<string | null>(null);
  const [voiceEnabled, setVoiceEnabled] = useState(true);
  const voiceEnabledRef = useRef(voiceEnabled);
  voiceEnabledRef.current = voiceEnabled;

  const lastRouteRef = useRef<ZoneExitRoute | null>(null);
  const autoStartedRegionRef = useRef<string | null>(null);
  const routeOriginRef = useRef<Pick<NavigationFix, "lat" | "lng"> | null>(null);
  const routeRequestIdRef = useRef(0);
  const wasNavigatingRef = useRef(false);
  const regionLoadSeqRef = useRef(0);
  const loadedRegionIdRef = useRef<string | null>(null);
  const graphReadyRef = useRef<boolean>(graphReady);
  graphReadyRef.current = graphReady;
  const regionsRef = useRef<RegionDefinition[]>(regions);
  regionsRef.current = regions;

  const currentRegion = useMemo(
    () =>
      regions.find((r) => r.region_id === selectedRegionId) ??
      FALLBACK_REGIONS[0],
    [regions, selectedRegionId],
  );
  const [minLng, minLat, maxLng, maxLat] = currentRegion.bbox;
  const suggestedRegion = suggestedEvacuationRegion(userLocation, currentRegion, regions);
  const originInCoverage = userLocation !== null && isWithinNavigationBounds(userLocation, currentRegion.bbox);
  const manualLocationError = manualLocationPin && !isWithinNavigationBounds(manualLocationPin, currentRegion.bbox)
    ? `Pilih titik di dalam cakupan paket ${currentRegion.name}.`
    : null;
  const evacuationBlockedReason = manualLocationPicking
    ? manualLocationError ?? "Konfirmasi atau batalkan pemilihan titik awal."
    : gpsSearching
      ? "Mencari lokasi perangkat."
      : !userLocation
        ? "Titik awal evakuasi belum tersedia. Gunakan GPS atau pilih titik di peta."
        : autoGps && !gpsMatchesRegion
          ? gpsZone?.message ?? "Memeriksa zona GPS…"
        : !originInCoverage
          ? `Posisi Anda di luar cakupan paket ${currentRegion.name}. Pilih wilayah yang sesuai.`
          : null;

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem("sigap-theme", theme);
    } catch {
      // Ignore storage persistence errors.
    }
  }, [theme]);

  const refreshAllPackStatuses = useCallback(
    async (regionList: readonly RegionDefinition[]) => {
      try {
        const entries = await Promise.all(
          regionList.map(async (r) => [r.region_id, await getRegionPackStatus(r.region_id)] as const),
        );
        const next: Record<string, OfflinePackStatus> = {};
        for (const [id, status] of entries) {
          next[id] = status;
        }
        setPackStatuses(next);
      } catch {
        // Ignore IndexedDB errors on restricted environments.
      }
    },
    [],
  );

  const reloadReportsForRegion = useCallback(
    async (regionId: string, offlineNow: boolean) => {
      try {
        const local = await listOutboxForRegion(regionId);
        setOutboxReports(local);
      } catch {
        setOutboxReports([]);
      }
      if (!offlineNow) {
        try {
          const remote = await fetchReports(regionId);
          setServerReports(remote);
        } catch {
          // Keep previously loaded server reports if refresh fails.
        }
      }
    },
    [],
  );

  const handleFlushOutbox = useCallback(
    async (regionId: string) => {
      setReportSyncing(true);
      try {
        const result = await flushOutboxReports();
        await reloadReportsForRegion(regionId, false);
        if (result.synced > 0) {
          setReportFeedback({
            kind: "success",
            message: `${result.synced} laporan relawan berhasil disinkronkan ke server.`,
          });
        }
      } catch {
        // Leave pending reports in outbox for retry.
      } finally {
        setReportSyncing(false);
      }
    },
    [reloadReportsForRegion],
  );

  useEffect(() => {
    const handleOnline = () => {
      setBrowserOnline(true);
      void handleFlushOutbox(selectedRegionId);
    };
    const handleOffline = () => {
      setBrowserOnline(false);
    };
    window.addEventListener("online", handleOnline);
    window.addEventListener("offline", handleOffline);
    return () => {
      window.removeEventListener("online", handleOnline);
      window.removeEventListener("offline", handleOffline);
    };
  }, [handleFlushOutbox, selectedRegionId]);

  useEffect(() => {
    let cancelled = false;
    const loadRegions = async () => {
      const key = "available-routing-regions";
      const cached = await getMeta<RegionDefinition[]>(key).catch(() => null);
      const list = isOffline ? cached : await fetchRegions().catch(() => cached);
      if (cancelled) return;
      const available = list?.length ? list : [...FALLBACK_REGIONS];
      setRegions(available);
      void refreshAllPackStatuses(available);
      if (!isOffline && list?.length) await setMeta(key, list).catch(() => undefined);
    };
    void loadRegions();

    return () => {
      cancelled = true;
    };
  }, [isOffline, refreshAllPackStatuses]);

  const loadRegionData = useCallback(
    async (regionId: string, offlineNow: boolean, prefetchRoadGraph = true) => {
      const seq = regionLoadSeqRef.current + 1;
      regionLoadSeqRef.current = seq;
      const isRegionChange = loadedRegionIdRef.current !== regionId;

      setSnapshotError(null);
      setRoutingError(null);

      if (isRegionChange) {
        setSnapshotLoading(true);
        setGraphReady(false);
      }

      let hasGraphReady = !isRegionChange && graphReadyRef.current;
      const cachedPack = await db.regionPacks.get(regionId).catch(() => undefined);
      if (regionLoadSeqRef.current !== seq) {
        return;
      }
      const cachedKrbZones = cachedPack?.official_krb_zones;
      if (cachedKrbZones) {
        setKrbByRegion((previous) => ({ ...previous, [regionId]: cachedKrbZones }));
      }

      if (isRegionChange || (prefetchRoadGraph && !hasGraphReady)) {
        try {
          const [tileRec, graphRec, cachedSnap, localOutbox] =
            await Promise.all([
              db.vectorTiles.get(regionId),
              prefetchRoadGraph ? db.roadGraphs.get(regionId) : undefined,
              getCachedSnapshot(regionId),
              listOutboxForRegion(regionId),
            ]);

          if (regionLoadSeqRef.current !== seq) {
            return;
          }

          setOutboxReports(localOutbox);

          if (tileRec && tileRec.blob && tileRec.byte_length > 0) {
            const url = registerOfflinePmtilesBlob(regionId, tileRec.blob);
            setOfflinePmtilesUrls((prev) => ({ ...prev, [regionId]: url }));
          }

          setSnapshot(cachedSnap ?? null);

          if (graphRec?.graph && graphRec.graph.region_id === regionId &&
            graphRec.graph_available_locally === true) {
            setRoadGraph(graphRec.graph);
            await routerClient.loadGraph(graphRec.graph);
            if (regionLoadSeqRef.current !== seq) {
              return;
            }
            setGraphReady(true);
            setGraphLoading(false);
            hasGraphReady = true;
          } else {
            setRoadGraph(null);
          }

          loadedRegionIdRef.current = regionId;
        } catch {
          // Proceed to online fetch when IndexedDB is empty or restricted.
        }

      }

      if (offlineNow) {
        if (regionLoadSeqRef.current === seq) {
          setSnapshotLoading(false);
          setGraphLoading(false);
        }
        await refreshAllPackStatuses(regionsRef.current);
        return;
      }

      const snapshotTask = fetchHazardSnapshot(regionId)
        .then((fresh) => {
          if (regionLoadSeqRef.current === seq) {
            setSnapshot(fresh);
            setSnapshotError(null);
          }
        })
        .catch((err) => {
          if (regionLoadSeqRef.current === seq) {
            setSnapshotError(
              err instanceof Error
                ? err.message
                : "Gagal mengambil snapshot bahaya terbaru.",
            );
          }
        })
        .finally(() => {
          if (regionLoadSeqRef.current === seq) {
            setSnapshotLoading(false);
          }
        });

      const reportsTask = fetchReports(regionId)
        .then((remote) => {
          if (regionLoadSeqRef.current === seq) {
            setServerReports(remote);
          }
        })
        .catch(() => {
          // Keep local outbox reports active.
        });

      const shouldFetchPack = prefetchRoadGraph && (!hasGraphReady || !cachedKrbZones);
      setGraphLoading(shouldFetchPack);
      const packTask = !shouldFetchPack
        ? Promise.resolve()
        : fetchRegionPack(regionId)
            .then(async (manifest) => {
              if (regionLoadSeqRef.current !== seq) {
                return;
              }
              const krbZones = manifest.official_krb_zones;
              if (krbZones) {
                setKrbByRegion((previous) => ({ ...previous, [regionId]: krbZones }));
                if (cachedPack) {
                  await db.regionPacks.update(regionId, { official_krb_zones: krbZones })
                    .catch(() => undefined);
                }
              }
              if (hasGraphReady || regionLoadSeqRef.current !== seq) {
                return;
              }
              requireRegionGraph(manifest.road_graph_sample, regionId, manifest.graph_available_locally);
              setRoadGraph(manifest.road_graph_sample);
              await routerClient.loadGraph(manifest.road_graph_sample);
              if (regionLoadSeqRef.current === seq) {
                setGraphReady(true);
                loadedRegionIdRef.current = regionId;
              }
            })
            .catch(() => {
              // Offline fallback or unavailable BFF leaves graphReady false.
            })
            .finally(() => {
              if (regionLoadSeqRef.current === seq) {
                setGraphLoading(false);
              }
            });

      await Promise.all([snapshotTask, reportsTask, packTask]);
      await refreshAllPackStatuses(regionsRef.current);
    },
    [refreshAllPackStatuses],
  );

  const shouldLoadRoads = !showLanding && !catalogVolcanoCode &&
    (isNavigating || userLocation?.source === "manual" || gpsMatchesRegion || !centerMapOnDevice);
  useEffect(() => {
    void loadRegionData(selectedRegionId, isOffline, shouldLoadRoads);
  }, [selectedRegionId, isOffline, loadRegionData, shouldLoadRoads]);

  useEffect(() => {
    if (isOffline) return;
    const regionId = selectedRegionId;
    let active = true;
    let refreshing = false;
    const refresh = async () => {
      if (document.visibilityState === "hidden" || refreshing) return;
      refreshing = true;
      try {
        const fresh = await fetchHazardSnapshot(regionId);
        if (active && fresh.region_id === regionId) {
          setSnapshot((previous) => previous?.region_id === regionId &&
            Date.parse(previous.generated_at) > Date.parse(fresh.generated_at) ? previous : fresh);
          setSnapshotError(null);
        }
      } catch {
        if (active) setSnapshotError("Gagal memperbarui snapshot bahaya.");
      } finally {
        refreshing = false;
      }
    };
    const intervalId = window.setInterval(() => void refresh(), 60_000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      active = false;
      window.clearInterval(intervalId);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [selectedRegionId, isOffline]);

  useEffect(() => {
    if (!POSKO_PUBLIC_KEY || !roadGraph || !globalThis.crypto?.subtle) return;
    let cancelled = false;
    void poskoGraphId(roadGraph).then((graphId) => {
      if (!cancelled) {
        setBoundPoskoGraph({
          graph: roadGraph,
          scope: { regionId: roadGraph.region_id, graphId, edgeIds: new Set(roadGraph.edges.map((edge) => edge.id)) },
        });
      }
    }).catch(() => {
      if (!cancelled) setBoundPoskoGraph({ graph: roadGraph, scope: null });
    });
    return () => { cancelled = true; };
  }, [roadGraph]);

  useEffect(() => {
    if (!poskoScopeKey) return;
    const subscription = liveQuery(() => readPoskoUpdates(poskoScopeKey)).subscribe({
      next: (updates) => setSavedPosko({ key: poskoScopeKey, updates }),
      error: () => setSavedPosko((current) => current?.key === poskoScopeKey
        ? current
        : { key: poskoScopeKey, updates: [] }),
    });
    return () => subscription.unsubscribe();
  }, [poskoScopeKey]);

  const receivePoskoMessages = useCallback(async (messages: string[]) => {
    if (!poskoScope || !poskoScopeKey) throw new Error("Graf wilayah belum siap untuk pembaruan posko.");
    if (messages.length === 0) return "Belum ada pembaruan dari posko.";
    const verify = await createPoskoVerifier(POSKO_PUBLIC_KEY);
    const results = await Promise.allSettled(messages.map((message) => verify(message, poskoScope)));
    const accepted = results.flatMap((result) => result.status === "fulfilled" ? [result.value] : []);
    const firstRejected = results.find((result) => result.status === "rejected");
    if (accepted.length === 0 && firstRejected) throw firstRejected.reason;
    const changed = await savePoskoUpdates(poskoScopeKey, accepted);
    const closedCount = accepted.filter((item) => item.closed).length;
    if (changed > 0 && closedCount > 0) {
      disasterAlerts.notifyDisaster(
        createPoskoClosureAlert(currentRegion.name, closedCount, isOffline),
      );
    }
    const ignored = messages.length - accepted.length;
    const outcome = changed > 0 ? `${changed} ruas diperbarui dari posko.` : "Pembaruan valid sudah tersimpan.";
    return ignored > 0 ? `${outcome} ${ignored} pesan tidak diterapkan.` : outcome;
  }, [poskoScope, poskoScopeKey, disasterAlerts, currentRegion.name, isOffline]);

  const monitorRegion = !catalogVolcanoCode &&
    (!centerMapOnDevice || gpsMatchesRegion || isNavigating || userLocation?.source === "manual");
  useEffect(() => {
    disasterAlerts.dismissAlert();
  }, [selectedRegionId, catalogVolcanoCode, monitorRegion, disasterAlerts.dismissAlert]);

  useEffect(() => {
    if (!monitorRegion) return;
    const detected = detectDisasterAlert({
      regionName: currentRegion.name,
      snapshot,
      locationCheck: locationCheck?.lat === userLocation?.lat && locationCheck?.lng === userLocation?.lng
        ? locationCheck : null,
      isOffline,
    });
    if (detected) {
      disasterAlerts.notifyDisaster(detected);
    }
  }, [
    monitorRegion, userLocation,
    currentRegion.name,
    snapshot,
    locationCheck,
    isOffline,
    disasterAlerts.notifyDisaster,
  ]);

  const combinedHazardCollection = useMemo<GeoJsonFeatureCollection>(() => {
    const baseFeatures = snapshot?.hazard_polygons.features ?? [];
    return {
      type: "FeatureCollection",
      features: [...baseFeatures, ...(officialKrbZones?.features ?? [])],
    };
  }, [snapshot, officialKrbZones]);

  const mappedEvacuationZones = useMemo(
    () => evacuationZones(parseActiveHazards([combinedHazardCollection], true)),
    [combinedHazardCollection],
  );
  const zonesRef = useRef(mappedEvacuationZones);
  zonesRef.current = catalogVolcano ? catalogExit.hazards : mappedEvacuationZones;
  const originInsideZone = userLocation !== null &&
    findContainingHazardIds(userLocation.lat, userLocation.lng, mappedEvacuationZones).length > 0;

  useEffect(() => {
    if (!originInsideZone) {
      autoStartedRegionRef.current = null;
      return;
    }
    if (showLanding || catalogVolcano || activeScreen !== "situation" || evacuationBlockedReason ||
      !routeGraphReady || !hasKrbCoverage || poskoHydrating ||
      autoStartedRegionRef.current === selectedRegionId) return;
    if (userLocation?.source === "gps" && Date.now() - userLocation.acquiredAt >= GPS_ROUTE_MAX_AGE_MS) return;
    autoStartedRegionRef.current = selectedRegionId;
    setDestinationSiteId(null);
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    setRoutingError(null);
    lastRouteRef.current = null;
    setMapViewMode((prev) => (prev === "closed" ? "normal" : prev));
    setActiveScreen("navigate");
  }, [originInsideZone, showLanding, catalogVolcano, activeScreen, evacuationBlockedReason, routeGraphReady,
    hasKrbCoverage, poskoHydrating, selectedRegionId, userLocation]);

  const mergedVolunteerMarkers = useMemo(
    () => mergeVolunteerReports(outboxReports, serverReports, selectedRegionId),
    [outboxReports, serverReports, selectedRegionId],
  );

  const volunteerHazardCollection = useMemo(
    () => buildVolunteerHazardCollection(mergedVolunteerMarkers),
    [mergedVolunteerMarkers],
  );

  const runLocationCheck = useCallback(async () => {
    const requestId = ++locationCheckIdRef.current;
    setLocationCheck(null);
    setLocationError(null);
    if (!userLocation || !originInCoverage || catalogVolcanoCode || (autoGps && !gpsMatchesRegion)) {
      setLocationLoading(false);
      return;
    }
    setLocationLoading(true);
    try {
      const result = await checkLocation(
        userLocation.lat,
        userLocation.lng,
        snapshot,
        undefined,
        officialKrbZones,
      );
      if (locationCheckIdRef.current === requestId) setLocationCheck(result);
    } catch (err) {
      if (locationCheckIdRef.current !== requestId) return;
      setLocationError(
        err instanceof Error ? err.message : "Gagal memeriksa lokasi.",
      );
    } finally {
      if (locationCheckIdRef.current === requestId) setLocationLoading(false);
    }
  }, [userLocation, originInCoverage, snapshot, officialKrbZones, catalogVolcanoCode, autoGps, gpsMatchesRegion]);

  useEffect(() => {
    void runLocationCheck();
    return () => {
      locationCheckIdRef.current += 1;
    };
  }, [runLocationCheck]);

  useEffect(() => {
    if (activeScreen !== "situation" || manualLocationPicking || gpsSearching ||
      userLocation?.source !== "gps" || !navigator.geolocation) return;
    let active = true;
    const watchId = navigator.geolocation.watchPosition(({ coords, timestamp }) => {
      if (!active || document.visibilityState === "hidden" || !isUsableGpsFix(coords)) return;
      const { latitude: lat, longitude: lng } = coords;
      if (!freshPosition({ lat, lng, acquiredAt: timestamp }, Date.now())) return;
      const currentZones = zonesRef.current;
      setUserLocation((previous) => {
        if (previous?.source !== "gps" || timestamp <= previous.acquiredAt) return previous;
        const zoneBefore = findContainingHazardIds(previous.lat, previous.lng, currentZones).length > 0;
        const zoneNow = findContainingHazardIds(lat, lng, currentZones).length > 0;
        if (zoneBefore === zoneNow && haversineDistanceM(previous.lat, previous.lng, lat, lng) < 35) {
          return timestamp - previous.acquiredAt >= GPS_ROUTE_MAX_AGE_MS / 2
            ? { ...previous, lat, lng, acquiredAt: timestamp }
            : previous;
        }
        return { ...previous, lat, lng, acquiredAt: timestamp };
      });
    }, undefined, { enableHighAccuracy: true, maximumAge: 0 });
    return () => {
      active = false;
      navigator.geolocation.clearWatch(watchId);
    };
  }, [showLanding, activeScreen, manualLocationPicking, gpsSearching, userLocation?.source]);

  useEffect(() => {
    if (!isNavigating) {
      setNavigationGpsStatus(null);
      return;
    }
    setNavigationGpsStatus("Mencari posisi GPS…");
    if (!navigator.geolocation) {
      setNavigationGpsStatus("GPS tidak tersedia di browser ini.");
      return;
    }
    const bounds = [minLng, minLat, maxLng, maxLat] as const;
    let active = true;
    const watchId = navigator.geolocation.watchPosition(({ coords, timestamp }) => {
      if (!active) return;
      const { latitude: lat, longitude: lng, accuracy } = coords;
      if (!isUsableGpsFix(coords) || !freshPosition({ lat, lng, acquiredAt: timestamp }, Date.now())) {
        setNavigationGpsStatus("Sinyal GPS kurang akurat. Peta memakai posisi terakhir yang tersedia.");
        return;
      }
      setNavigationGpsStatus(null);
      const previous = navigationFixRef.current;
      const route = lastRouteRef.current;
      const previousProgress = previous?.match?.route === route ? previous?.match?.progress.positionAlongRouteM : undefined;
      const match = route ? { route, progress: navigationProgress(route, [lng, lat], previousProgress) } : undefined;
      const fix = { lat, lng, accuracy, match, acquiredAt: timestamp };
      navigationFixRef.current = fix;
      setNavigationFix(fix);

      const inBounds = isWithinNavigationBounds(fix, bounds);
      const isInsideZone = findContainingHazardIds(lat, lng, zonesRef.current).length > 0;
      const wasInsideZone = previous &&
        findContainingHazardIds(previous.lat, previous.lng, zonesRef.current).length > 0;
      if (!previous || isWithinNavigationBounds(previous, bounds) !== inBounds || isInsideZone !== wasInsideZone) {
        setGpsRerouteRequest((request) => request + 1);
        return;
      }
      const origin = routeOriginRef.current;
      const awayFromRoute = !match || match.progress.nearestDistanceM > Math.max(45, accuracy * 1.5);
      if (inBounds && awayFromRoute && origin && haversineDistanceM(origin.lat, origin.lng, lat, lng) >= 35) {
        setGpsRerouteRequest((request) => request + 1);
      }
    }, (error) => {
      if (!active) return;
      setNavigationGpsStatus(error.code === 1 ? "Izin GPS ditolak." : "Sinyal GPS terputus sementara.");
    }, { enableHighAccuracy: true, maximumAge: 0, timeout: 10000 });
    return () => {
      active = false;
      navigator.geolocation.clearWatch(watchId);
      navigationFixRef.current = null;
      routeOriginRef.current = null;
      setNavigationFix(null);
    };
  }, [isNavigating, userLocation?.source, minLng, minLat, maxLng, maxLat]);

  useEffect(() => {
    if (activeScreen !== "navigate") {
      wasNavigatingRef.current = false;
      return;
    }
    if (!routeGraphReady || !hasKrbCoverage) {
      return;
    }
    if (destinationSiteId && (!destinationSite || !hasCurrentHazards)) {
      stopSpeech();
      setEvacuationPlan(null);
      lastRouteRef.current = null;
      setRoutingLoading(false);
      return;
    }
    if (poskoHydrating) {
      routeRequestIdRef.current += 1;
      return;
    }
    const position = navigationFixRef.current ?? userLocation;
    if (position && !destinationSiteId && userLocation?.source === "gps" &&
        !findContainingHazardIds(position.lat, position.lng, mappedEvacuationZones).length) {
      // Stop a zone-exit search once GPS leaves the polygon. A selected
      // evacuation site remains an explicit destination outside that zone.
      handleEndNavigation();
      return;
    }
    if (!position || !isWithinNavigationBounds(position, [minLng, minLat, maxLng, maxLat])) {
      stopSpeech();
      setRoutingLoading(false);
      return;
    }
    routeOriginRef.current = position;

    const reqId = routeRequestIdRef.current + 1;
    routeRequestIdRef.current = reqId;
    const prevRoute = lastRouteRef.current;
    const isInitialEntry = !wasNavigatingRef.current;
    wasNavigatingRef.current = true;

    stopSpeech();
    setRoutingLoading(true);
    setRoutingError(null);

    routerClient
      .findZoneExit({
        startLat: position.lat,
        startLng: position.lng,
        maxStartSnapDistanceM: MAX_START_SNAP_DISTANCE_M,
        bounds: [minLng, minLat, maxLng, maxLat],
        site: destinationSite,
        previousEdgeIds: prevRoute?.edgeIds,
        closedPoskoEdgeIds,
      }, [combinedHazardCollection, volunteerHazardCollection])
      .then((plan) => {
        if (routeRequestIdRef.current !== reqId) {
          return;
        }
        if (!isRoutableSnapDistance(plan.startSnapDistanceM)) {
          setEvacuationPlan(null);
          setPreviousBlockedRoute(null);
          lastRouteRef.current = null;
          setRoutingError("Titik awal terlalu jauh dari jalan yang terpetakan. Perbarui lokasi atau pilih titik di peta.");
          return;
        }
        setEvacuationPlan(plan);
        if (!plan.selected) {
          setPreviousBlockedRoute(null);
          lastRouteRef.current = null;
          return;
        }
        if (plan.rerouteReason && prevRoute) {
          setPreviousBlockedRoute(prevRoute);
          if (voiceEnabledRef.current && plan.selected) {
            speakIndonesian(
              `Perhatian. ${plan.rerouteReason}`,
            );
          }
        } else if (isInitialEntry || !prevRoute) {
          setPreviousBlockedRoute(null);
          if (voiceEnabledRef.current && plan.selected) {
            const firstStep =
              plan.selected.steps.length > 2 &&
              plan.selected.steps[1].maneuver !== "arrive"
                ? plan.selected.steps[1]
                : plan.selected.steps[0];
            if (firstStep) {
              speakIndonesian(
                `${destinationSite ? "Rute ke akses pos tersedia." : "Rute keluar zona tersedia."} ${firstStep.instruction}. Ikuti arahan petugas.`,
              );
            }
          }
        }
        lastRouteRef.current = plan.selected;
      })
      .catch((err) => {
        if (routeRequestIdRef.current !== reqId) {
          return;
        }
        setEvacuationPlan(null);
        lastRouteRef.current = null;
        setRoutingError(
          err instanceof Error
            ? err.message
            : "Terjadi kesalahan saat menghitung jalur evakuasi.",
        );
      })
      .finally(() => {
        if (routeRequestIdRef.current === reqId) {
          setRoutingLoading(false);
        }
      });

    return () => {
      if (routeRequestIdRef.current === reqId) {
        routeRequestIdRef.current += 1;
      }
    };
  }, [
    activeScreen,
    routeGraphReady,
    hasKrbCoverage,
    hasCurrentHazards,
    destinationSiteId,
    destinationSite,
    userLocation,
    minLng,
    minLat,
    maxLng,
    maxLat,
    gpsRerouteRequest,
    mappedEvacuationZones,
    combinedHazardCollection,
    volunteerHazardCollection,
    closedPoskoEdgeIds,
    poskoHydrating,
  ]);

  const selectRegion = (nextRegionId: string) => {
    if (catalogVolcanoCode) {
      handleCancelManualLocation();
      setCatalogVolcanoCode(null);
      setActiveScreen("situation");
    }
    if (nextRegionId === selectedRegionId) {
      return;
    }
    stopSpeech();
    regionLoadSeqRef.current += 1;
    setSelectedRegionId(nextRegionId);
    setDestinationSiteId(null);
    setSitePin(null);
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    lastRouteRef.current = null;
    setManualLocationPicking(false);
    setManualLocationPin(null);
    setReportPin(null);
    if (activeScreen === "navigate") {
      setActiveScreen("situation");
    }
  };

  const handleSelectRegion = (id: string) => {
    setCenterMapOnDevice(false);
    selectRegion(id);
  };

  const handleSelectCatalogVolcano = (code: string) => {
    setCenterMapOnDevice(false);
    const region = regions.find((item) => item.volcano_code === code);
    if (region) {
      handleSelectRegion(region.region_id);
      setActiveScreen("situation");
      return;
    }
    setCatalogVolcanoCode(code);
    handleCancelManualLocation();
    setActiveScreen("situation");
  };

  const openOnDetection = useRef(showLanding);
  useEffect(() => {
    if (!detectedCode || !autoGps || (showLanding && !openOnDetection.current)) return;
    if (matchedRegion) {
      if (selectedRegionId !== matchedRegion.region_id || catalogVolcanoCode) selectRegion(matchedRegion.region_id);
    } else if (volcanoCatalog.catalog?.volcanoes.some((v) => v.code === detectedCode)) {
      setCatalogVolcanoCode(detectedCode);
    } else return;
    openOnDetection.current = false;
    setShowLanding(false);
  }, [autoGps, detectedCode, matchedRegion, selectedRegionId, catalogVolcanoCode, volcanoCatalog.catalog, showLanding]);

  const handleUseGps = useCallback(() => {
    attemptedGpsRef.current = true;
    cancelGpsRequestRef.current?.();
    setGpsError(null);
    setGpsSearching(true);
    setApproximateGpsPosition(null);
    setUserLocation(null);
    if (!window.isSecureContext) {
      setGpsSearching(false);
      setGpsError("Lokasi GPS memerlukan HTTPS. Buka situs melalui HTTPS atau pilih titik di peta.");
      return;
    }
    if (typeof navigator === "undefined" || !navigator.geolocation) {
      setGpsSearching(false);
      setGpsError("GPS tidak tersedia di browser ini. Pilih titik di peta.");
      return;
    }
    const geolocation = navigator.geolocation;
    let active = true;
    let receivedInaccurateFix = false;
    let lastErrorCode = 3;
    const cancel = () => {
      active = false;
      window.clearTimeout(timer);
      geolocation.clearWatch(watchId);
      cancelGpsRequestRef.current = null;
    };
    const finish = () => {
      cancel();
      setGpsSearching(false);
    };
    const timer = window.setTimeout(() => {
      if (!active) return;
      finish();
      setGpsError(receivedInaccurateFix
        ? "Lokasi perangkat belum cukup akurat. Aktifkan lokasi presisi lalu coba lagi, atau pilih titik di peta."
        : gpsErrorMessage(lastErrorCode));
    }, 25_000);
    const watchId = geolocation.watchPosition(
      (position) => {
        if (!active) return;
        if (!Number.isFinite(position.timestamp) || position.timestamp > Date.now() ||
          Date.now() - position.timestamp >= GPS_ROUTE_MAX_AGE_MS) return;
        if (!isUsableGpsFix(position.coords)) {
          const { latitude, longitude, accuracy } = position.coords;
          if (Number.isFinite(latitude) && Math.abs(latitude) <= 90 &&
            Number.isFinite(longitude) && Math.abs(longitude) <= 180 &&
            Number.isFinite(accuracy) && accuracy > MAX_GPS_ACCURACY_M &&
            Date.now() - position.timestamp < GPS_ROUTE_MAX_AGE_MS) {
            receivedInaccurateFix = true;
            setApproximateGpsPosition((previous) => previous && previous.accuracy <= accuracy
              ? previous
              : {
                  lat: latitude, lng: longitude, accuracy, acquiredAt: position.timestamp,
                  label: `Perkiraan GPS (±${Math.ceil(accuracy)} m)`,
                });
          }
          return;
        }
        finish();
        setApproximateGpsPosition(null);
        setUserLocation({
          lat: position.coords.latitude,
          lng: position.coords.longitude,
          label: "GPS Perangkat",
          source: "gps",
          acquiredAt: position.timestamp,
        });
      },
      (error) => {
        if (!active) return;
        lastErrorCode = error.code;
        if (error.code === 1) {
          finish();
          setApproximateGpsPosition(null);
          setGpsError(gpsErrorMessage(error.code));
        }
      },
      { enableHighAccuracy: true, maximumAge: 0, timeout: 25_000 },
    );
    cancelGpsRequestRef.current = cancel;
  }, []);

  useEffect(() => {
    if (activeScreen !== "situation" || attemptedGpsRef.current) return;
    const timer = window.setTimeout(() => {
      if (!attemptedGpsRef.current) handleUseGps();
    }, 0);
    return () => window.clearTimeout(timer);
  }, [activeScreen, handleUseGps]);

  useEffect(() => () => cancelGpsRequestRef.current?.(), []);

  const resumeAutoGps = () => {
    openOnDetection.current = showLanding;
    setCenterMapOnDevice(true);
    setCatalogVolcanoCode(null);
    setActiveScreen("situation");
    handleCancelManualLocation();
    handleUseGps();
  };

  const handleBeginManualLocation = () => {
    attemptedGpsRef.current = true;
    cancelGpsRequestRef.current?.();
    setGpsSearching(false);
    setApproximateGpsPosition(null);
    setManualLocationPin(null);
    setManualLocationPicking(true);
    setMapViewMode((prev) => (prev === "closed" ? "normal" : prev));
  };

  const handleCancelManualLocation = () => {
    setManualLocationPin(null);
    setManualLocationPicking(false);
  };

  const handleConfirmManualLocation = () => {
    if (!manualLocationPin || (!catalogVolcano && !isWithinNavigationBounds(manualLocationPin, currentRegion.bbox))) return;
    setUserLocation({ ...manualLocationPin, label: "Titik pilihan di peta", source: "manual" });
    setGpsError(null);
    handleCancelManualLocation();
  };

  const handleStartEvacuation = async (siteId: string | null = null) => {
    if (catalogVolcano) return;
    if (evacuationBlockedReason) {
      setActiveScreen("situation");
      return;
    }
    if (!isNavigating && userLocation?.source === "gps" &&
      Date.now() - userLocation.acquiredAt >= GPS_ROUTE_MAX_AGE_MS) {
      setActiveScreen("situation");
      handleUseGps();
      return;
    }
    if (siteId && (!hasCurrentHazards ||
      !evacuationSites.sites.some((site) => site.id === siteId && Date.parse(site.valid_until) > Date.now()))) return;
    autoStartedRegionRef.current = selectedRegionId;
    setDestinationSiteId(siteId);
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    setRoutingError(null);
    lastRouteRef.current = null;
    setMapViewMode((prev) => (prev === "closed" ? "normal" : prev));
    setActiveScreen("navigate");

    if (!routeGraphReady && isOffline) {
      setRoutingError(UNAVAILABLE_REGION_GRAPH);
      return;
    }

    if ((!routeGraphReady || !hasKrbCoverage) && !graphLoading && !isOffline) {
      const regionLoadSeq = regionLoadSeqRef.current;
      setGraphLoading(true);
      try {
        const manifest = await fetchRegionPack(selectedRegionId);
        if (regionLoadSeqRef.current !== regionLoadSeq) return;
        requireRegionGraph(manifest.road_graph_sample, selectedRegionId, manifest.graph_available_locally);
        setRoadGraph(manifest.road_graph_sample);
        const krbZones = manifest.official_krb_zones;
        if (krbZones) {
          setKrbByRegion((previous) => ({ ...previous, [selectedRegionId]: krbZones }));
        }
        await routerClient.loadGraph(manifest.road_graph_sample);
        if (regionLoadSeqRef.current === regionLoadSeq) setGraphReady(true);
      } catch (err) {
        if (regionLoadSeqRef.current === regionLoadSeq) {
          setRoutingError(
            err instanceof Error
              ? err.message
              : "Graf jalan belum tersedia. Unduh paket offline terlebih dahulu.",
          );
        }
      } finally {
        if (regionLoadSeqRef.current === regionLoadSeq) setGraphLoading(false);
      }
    }
  };

  const handleEndNavigation = () => {
    stopSpeech();
    routeRequestIdRef.current += 1;
    const lastFix = navigationFixRef.current;
    if (lastFix && Date.now() - lastFix.acquiredAt < GPS_ROUTE_MAX_AGE_MS) {
      setUserLocation({
        source: "gps",
        label: "GPS Perangkat",
        lat: lastFix.lat,
        lng: lastFix.lng,
        acquiredAt: lastFix.acquiredAt,
      });
    }
    setRoutingLoading(false);
    setRoutingError(null);
    setDestinationSiteId(null);
    setActiveScreen("situation");
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    lastRouteRef.current = null;
  };

  const handleDownloadPack = async (region: RegionDefinition) => {
    const regionLoadSeq = regionLoadSeqRef.current;
    setPackError(null);
    setDownloadProgress({
      regionId: region.region_id,
      stage: "Mengunduh daftar aset dan graf jalan OSM...",
      loadedBytes: 0,
      totalBytes: region.pmtiles_bytes + region.graph_bytes,
      percent: 5,
    });

    try {
      const manifest = await fetchRegionPack(region.region_id);
      requireRegionGraph(manifest.road_graph_sample, region.region_id, manifest.graph_available_locally);

      setDownloadProgress({
        regionId: region.region_id,
        stage: "Mengunduh arsip peta vektor PMTiles...",
        loadedBytes: 0,
        totalBytes: region.pmtiles_bytes,
        percent: 12,
      });

      const blob = await downloadPmtilesBlob(
        manifest.pmtiles_url,
        (loadedBytes, totalBytes) => {
          const denom = totalBytes ?? region.pmtiles_bytes;
          const pct = denom > 0 ? Math.min(88, Math.round(12 + (loadedBytes / denom) * 76)) : 50;
          setDownloadProgress({
            regionId: region.region_id,
            stage: "Mengunduh arsip peta vektor PMTiles...",
            loadedBytes,
            totalBytes: totalBytes ?? region.pmtiles_bytes,
            percent: pct,
          });
        },
      );

      setDownloadProgress({
        regionId: region.region_id,
        stage: "Menyimpan paket ke IndexedDB...",
        loadedBytes: blob.size,
        totalBytes: blob.size,
        percent: 92,
      });

      await saveRegionPackOffline(manifest, blob);
      const krbZones = manifest.official_krb_zones;
      if (krbZones) {
        setKrbByRegion((previous) => ({ ...previous, [region.region_id]: krbZones }));
      }
      const pmtilesUrl = registerOfflinePmtilesBlob(region.region_id, blob);
      setOfflinePmtilesUrls((prev) => ({ ...prev, [region.region_id]: pmtilesUrl }));

      setDownloadProgress({
        regionId: region.region_id,
        stage: "Menyimpan snapshot bahaya MAGMA...",
        loadedBytes: blob.size,
        totalBytes: blob.size,
        percent: 96,
      });

      const freshSnap = await fetchHazardSnapshot(region.region_id).catch(() => null);

      if (region.region_id === selectedRegionId && regionLoadSeqRef.current === regionLoadSeq) {
        setRoadGraph(manifest.road_graph_sample);
        await routerClient.loadGraph(manifest.road_graph_sample);
        if (regionLoadSeqRef.current === regionLoadSeq) {
          setGraphReady(true);
          if (freshSnap) setSnapshot(freshSnap);
        }
      }

      await refreshAllPackStatuses(regions);
      setDownloadProgress(null);
    } catch (err) {
      setPackError(
        err instanceof Error ? err.message : "Gagal mengunduh paket offline.",
      );
      setDownloadProgress(null);
    }
  };

  const handleRefreshSnapshotOnly = async (regionId: string) => {
    setPackError(null);
    try {
      const fresh = await fetchHazardSnapshot(regionId);
      if (regionId === selectedRegionId) {
        setSnapshot(fresh);
      }
      await refreshAllPackStatuses(regions);
    } catch (err) {
      setPackError(
        err instanceof Error ? err.message : "Gagal memperbarui snapshot bahaya.",
      );
    }
  };

  const handleDeletePack = async (regionId: string) => {
    setPackError(null);
    try {
      await deleteRegionPackOffline(regionId);
      unregisterOfflinePmtilesBlob(regionId);
      setOfflinePmtilesUrls((prev) => ({ ...prev, [regionId]: undefined }));
      await refreshAllPackStatuses(regions);
    } catch (err) {
      setPackError(
        err instanceof Error ? err.message : "Gagal menghapus paket offline.",
      );
    }
  };

  const handleSubmitReport = async (
    category: ReportCategory,
    note: string,
  ): Promise<boolean> => {
    if (!reportPin || !isWithinNavigationBounds(reportPin, currentRegion.bbox)) {
      setReportFeedback({ kind: "error", message: "Pilih titik laporan di dalam wilayah yang aktif." });
      return false;
    }
    setReportSubmitting(true);
    setReportFeedback(null);
    try {
      const result = await submitOrQueueReport({
        local_id: generateLocalId(),
        region_id: selectedRegionId,
        lat: reportPin.lat,
        lng: reportPin.lng,
        category,
        note,
        reported_at: new Date().toISOString(),
      });
      await reloadReportsForRegion(selectedRegionId, isOffline);
      setReportFeedback({
        kind: "success",
        message: result.queuedOffline
          ? "Blokir lokal 100 m aktif segera. Laporan disimpan ke antrean offline IndexedDB."
          : "Blokir lokal 100 m aktif & laporan berhasil dikirim ke server BFF.",
      });
      return true;
    } catch (err) {
      setReportFeedback({
        kind: "error",
        message:
          err instanceof Error ? err.message : "Gagal menyimpan laporan hambatan jalan.",
      });
      return false;
    } finally {
      setReportSubmitting(false);
    }
  };

  const handleDeleteLocalReport = async (localId: string) => {
    try {
      await db.volunteerReportsOutbox.delete(localId);
      await reloadReportsForRegion(selectedRegionId, isOffline);
      setReportFeedback({
        kind: "success",
        message: "Blokir lokal dihapus. Aplikasi menghitung ulang rute evakuasi.",
      });
    } catch {
      setReportFeedback({
        kind: "error",
        message: "Gagal menghapus blokir lokal dari IndexedDB.",
      });
    }
  };

  const pmtilesUrl = isOffline ? offlinePmtilesUrls[selectedRegionId] ?? null : null;
  const livePosition = isNavigating && navigationFix
    ? { ...navigationFix, label: "GPS Perangkat" }
    : userLocation;
  const outsideRouteCoverage = livePosition !== null && !isWithinNavigationBounds(livePosition, currentRegion.bbox);
  let navigationError = routingError;
  if (!livePosition) {
    navigationError = evacuationBlockedReason;
  } else if (outsideRouteCoverage) {
    navigationError = `Posisi Anda di luar cakupan paket ${currentRegion.name}. Pilih wilayah yang sesuai.`;
  } else if (destinationSiteId && !destinationSite) {
    navigationError = "Status pos ini tidak dapat dikonfirmasi. Pilih rute keluar zona atau kembali ke daftar pos.";
  } else if (destinationSiteId && !hasCurrentHazards) {
    navigationError = "Data bahaya terbaru belum bisa dikonfirmasi. Cari rute keluar zona dengan data yang tersedia.";
  } else if (!navigationError && !graphLoading) {
    if (!routeGraphReady) {
      navigationError = UNAVAILABLE_REGION_GRAPH;
    } else if (!hasKrbCoverage) {
      navigationError = "Data zona bahaya KRB belum tersedia. Perbarui paket wilayah sebelum mencari rute.";
    }
  }
  const navigationPlan = !routingLoading && !navigationError && !routeClosedByPosko && !poskoHydrating
    ? evacuationPlan : null;

  const navItems: readonly {
    id: ActiveScreen;
    label: string;
    activeMatch: boolean;
    icon: JSX.Element;
  }[] = [
    {
      id: evacuationPlan?.selected ? "navigate" : "situation",
      label: evacuationPlan?.selected ? "Navigasi" : "Peta",
      activeMatch: activeScreen === "situation" || activeScreen === "navigate",
      icon: <RouteSafeIcon size={18} />,
    },
    {
      id: "packs",
      label: "Paket",
      activeMatch: activeScreen === "packs",
      icon: <DownloadPackIcon size={18} />,
    },
    {
      id: "info",
      label: "Info PVMBG",
      activeMatch: activeScreen === "info",
      icon: <InfoFeedIcon size={18} />,
    },
    {
      id: "report",
      label: "Lapor",
      activeMatch: activeScreen === "report",
      icon: <VolunteerBarrierIcon size={18} />,
    },
  ];

  if (showLanding) {
    return (
      <LandingPage
        autoGps={centerMapOnDevice && !detectedCode && userLocation?.source !== "manual"}
        onAutoGps={resumeAutoGps}
        catalogNotice={catalogNotice}
        gpsStatus={gpsSearching ? "Mencari lokasi GPS…" : gpsError ?? gpsZone?.message}
        updatedAt={catalogVolcano ? volcanoCatalog.catalog?.fetched_at ?? null : snapshot?.generated_at ?? null}
        theme={theme}
        onToggleTheme={toggleTheme}
        isOffline={isOffline}
        regions={regions}
        selectedRegionId={selectedRegionId}
        onSelectRegion={handleSelectRegion}
        catalog={volcanoCatalog.catalog?.volcanoes ?? []}
        selectedVolcanoCode={catalogVolcano?.code ?? null}
        onSelectVolcano={handleSelectCatalogVolcano}
        pwaInstall={pwaInstall}
        disasterAlerts={disasterAlerts}
        onStartEvacuation={() => {
          setShowLanding(false);
          void handleStartEvacuation();
        }}
        onEnterApp={(initialScreen) => {
          if (initialScreen) {
            if (initialScreen !== "situation") setCatalogVolcanoCode(null);
            setActiveScreen(initialScreen);
          }
          setShowLanding(false);
        }}
      />
    );
  }

  return (
    <div
      className={
        isNavigating
          ? "flex h-dvh w-full max-w-full flex-col overflow-hidden bg-[var(--bg-canvas)] text-[var(--ink-primary)]"
          : "flex min-h-dvh w-full max-w-full flex-col overflow-x-hidden bg-[var(--bg-canvas)] text-[var(--ink-primary)]"
      }
    >
      {!isNavigating && (
        <TopStatusBar
          autoGps={centerMapOnDevice && !detectedCode && activeScreen === "situation" && userLocation?.source !== "manual"}
          onAutoGps={resumeAutoGps}
          regions={regions}
          selectedRegionId={selectedRegionId}
          onSelectRegion={handleSelectRegion}
          catalog={volcanoCatalog.catalog?.volcanoes ?? []}
          selectedVolcanoCode={catalogVolcano?.code ?? null}
          onSelectVolcano={handleSelectCatalogVolcano}
          isOffline={isOffline}
          theme={theme}
          onToggleTheme={toggleTheme}
          onOpenPosko={() => setPoskoOpen(true)}
          onOpenLanding={() => { openOnDetection.current = false; setShowLanding(true); }}
        />
      )}
      <HazardCredit catalog={!!catalogVolcano}
        updatedAt={catalogVolcano ? volcanoCatalog.catalog?.fetched_at ?? null : snapshot?.generated_at ?? null} />
      {catalogNotice && <p role="status" className="px-3 py-1 text-center text-xs">{catalogNotice}</p>}
      {gpsZone && <p role="status" className="shrink-0 px-3 py-1 text-center text-xs font-semibold">
        {gpsZone.message}
      </p>}
      {!catalogVolcano && disasterAlerts.activeAlert && (
        <DisasterAlertBanner
          alert={disasterAlerts.activeAlert}
          onEvacuate={() => {
            disasterAlerts.dismissAlert();
            void handleStartEvacuation();
          }}
          onDismiss={disasterAlerts.dismissAlert}
        />
      )}
      {!catalogVolcano && <SnapshotStatusBanner
        snapshotUpdatedAt={snapshot?.generated_at ?? null}
        statusLevel={snapshot?.volcano_summary.status_level}
        isCached={snapshot?.delivery !== "current"}
        isLoading={snapshotLoading}
        isOffline={isOffline}
      />}

      <main
        className={
          isNavigating
            ? "relative flex flex-1 min-h-0 flex-col overflow-hidden"
            : "relative flex flex-1 flex-col lg:grid lg:grid-cols-[420px_minmax(0,1fr)] xl:grid-cols-[440px_minmax(0,1fr)] lg:grid-rows-[auto_minmax(0,1fr)]"
        }
      >
        {!isNavigating && (
          <nav
            aria-label="Navigasi Utama"
            className="shrink-0 grid grid-cols-4 divide-x divide-[var(--border-subtle)] border-b-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] lg:col-start-1 lg:row-start-1 lg:border-r-2 lg:border-r-[var(--border-strong)]"
          >
            {navItems.map((item) => (
              <button
                key={item.label}
                type="button"
                onClick={() => {
                  if (item.id !== "situation") handleCancelManualLocation();
                  if (item.id !== "situation") setCatalogVolcanoCode(null);
                  setActiveScreen(item.id);
                  if (item.id === "report" && !reportPin && userLocation && originInCoverage) {
                    setReportPin({ lat: userLocation.lat, lng: userLocation.lng });
                  }
                }}
                aria-current={item.activeMatch ? "page" : undefined}
                className={`flex min-h-[52px] flex-col sm:flex-row items-center justify-center gap-1 sm:gap-2 px-1.5 sm:px-3 py-1.5 text-[11px] sm:text-xs font-extrabold transition-colors ${
                  item.activeMatch
                    ? "bg-[var(--cta-primary)] text-[var(--cta-ink)]"
                    : "text-[var(--ink-primary)] hover:bg-[var(--bg-surface)]"
                }`}
              >
                {item.icon}
                <span className="truncate max-w-full">{item.label}</span>
              </button>
            ))}
          </nav>
        )}

        <div
          className={
            isNavigating
              ? "relative flex h-full min-w-0 flex-1"
              : isMapFullscreen
                ? "fixed inset-0 z-50 flex h-dvh w-screen bg-[var(--bg-canvas)]"
                : !isMapClosed && mobileScreenUsesMap
                  ? isSituationScreen && !showMobileSituationPanel
                    ? "relative flex min-w-0 shrink-0 h-[calc(100dvh-10rem)] min-h-[360px] sm:h-[50dvh] sm:min-h-[320px] md:h-[54dvh] md:min-h-[360px] sm:border-b-2 sm:border-[var(--border-strong)] lg:border-b-0 lg:col-start-2 lg:row-start-1 lg:row-span-2 lg:h-[calc(100dvh-1rem)] lg:min-h-[580px]"
                    : "relative flex min-w-0 shrink-0 h-[42dvh] min-h-[240px] sm:h-[50dvh] sm:min-h-[320px] md:h-[54dvh] md:min-h-[360px] border-b-2 border-[var(--border-strong)] lg:border-b-0 lg:col-start-2 lg:row-start-1 lg:row-span-2 lg:h-[calc(100dvh-1rem)] lg:min-h-[580px]"
                  : "hidden lg:relative lg:flex lg:min-w-0 lg:col-start-2 lg:row-start-1 lg:row-span-2 lg:h-[calc(100dvh-1rem)] lg:min-h-[580px]"
          }
        >
          {catalogVolcano ? (catalogMapRegion ? (
            <EvacuationMap
              key="catalog-overview"
              region={catalogMapRegion}
              summitName={hasSummit ? catalogVolcano.name : undefined}
              overviewOnly
              centerOnFirstLocation={autoGps}
              overviewZonesLoading={volcanoCatalog.hazards.loading}
              theme={theme}
              pmtilesUrl={null}
              isOffline={isOffline}
              navigationActive={false}
              followGps={false}
              volcanoSummary={null}
              userLocation={userLocation ?? approximateGpsPosition}
              hazardCollection={catalogKrb ?? EMPTY_HAZARD_COLLECTION}
              overviewRecommendationZones={catalogRecommendations}
              poskoClosedLines={EMPTY_HAZARD_COLLECTION}
              volunteerHazards={EMPTY_HAZARD_COLLECTION}
              volunteerMarkers={[]}
              activeRoute={catalogExit.route}
              previousBlockedRoute={null}
              roadGraph={null}
              isReportPinMode={false}
              reportPin={null}
              onPickReportCoordinate={() => {}}
              manualLocationPicking={manualLocationPicking}
              manualLocationPin={manualLocationPin}
              onPickManualLocation={(lat, lng) => setManualLocationPin({ lat, lng })}
              isFullscreen={isMapFullscreen}
              isHidden={isMapClosed}
              layoutKey={`${activeScreen}-${showMobileSituationPanel}`}
              mobileInfoOpen={mobileSituationInfoOpen}
              onToggleMobileInfo={
                isSituationScreen ? () => setMobileSituationInfoOpen((prev) => !prev) : undefined
              }
              onToggleFullscreen={() =>
                setMapViewMode((prev) => (prev === "fullscreen" ? "normal" : "fullscreen"))
              }
              onCloseMap={() => setMapViewMode("closed")}
            />
          ) : (
            <div className="relative flex w-full items-center justify-center p-4">
              {!isMapClosed && (
                <div className="absolute right-3 top-3 flex items-center gap-2 lg:hidden">
                  {isSituationScreen && (
                    <button
                      type="button"
                      onClick={() => setMobileSituationInfoOpen((prev) => !prev)}
                      aria-expanded={mobileSituationInfoOpen}
                      aria-label={mobileSituationInfoOpen ? "Sembunyikan info situasi" : "Tampilkan info situasi"}
                      className={`inline-flex sm:hidden min-h-[44px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] px-3 text-xs font-extrabold ${
                        mobileSituationInfoOpen
                          ? "bg-[var(--cta-primary)] text-[var(--cta-ink)]"
                          : "bg-[var(--bg-surface)] text-[var(--ink-primary)]"
                      }`}
                    >
                      <InfoCircleIcon size={16} />
                      <span>Info</span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setMapViewMode("closed")}
                    aria-label="Tutup tampilan peta"
                    className="inline-flex min-h-[44px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--ink-primary)]"
                  >
                    <CloseIcon size={16} />
                    <span>Tutup Peta</span>
                  </button>
                </div>
              )}
              <p className="text-sm">Koordinat peta belum tersedia dari MAGMA.</p>
            </div>
          )) : <EvacuationMap
            theme={theme}
            region={currentRegion}
            pmtilesUrl={pmtilesUrl}
            isOffline={isOffline}
            navigationActive={isNavigating}
            followGps={isNavigating && Boolean(navigationFix)}
            centerOnFirstLocation={centerMapOnDevice && activeScreen === "situation" &&
              !manualLocationPicking && (userLocation?.source === "gps" || Boolean(approximateGpsPosition && !userLocation))}
            volcanoSummary={snapshot?.volcano_summary ?? null}
            userLocation={livePosition ?? approximateGpsPosition}
            hazardCollection={combinedHazardCollection}
            poskoClosedLines={poskoClosedLines}
            volunteerHazards={volunteerHazardCollection}
            volunteerMarkers={mergedVolunteerMarkers}
            activeRoute={
              isNavigating ? navigationPlan?.selected ?? null : null
            }
            previousBlockedRoute={
              isNavigating ? previousBlockedRoute : null
            }
            roadGraph={roadGraph}
            isReportPinMode={activeScreen === "report"}
            reportPin={reportMode === "site" ? sitePin : reportPin}
            reportPinLabel={reportMode === "site" ? "Pin usulan pos" : undefined}
            onPickReportCoordinate={(lat, lng) => {
              if (reportMode === "site") setSitePin({ lat, lng });
              else setReportPin({ lat, lng });
            }}
            manualLocationPicking={activeScreen === "situation" && manualLocationPicking}
            manualLocationPin={manualLocationPin}
            onPickManualLocation={(lat, lng) => setManualLocationPin({ lat, lng })}
            isFullscreen={isMapFullscreen}
            isHidden={isMapClosed}
            layoutKey={`${activeScreen}-${showMobileSituationPanel}`}
            mobileInfoOpen={mobileSituationInfoOpen}
            onToggleMobileInfo={
              isSituationScreen ? () => setMobileSituationInfoOpen((prev) => !prev) : undefined
            }
            onToggleFullscreen={() =>
              setMapViewMode((prev) => (prev === "fullscreen" ? "normal" : "fullscreen"))
            }
            onCloseMap={() => setMapViewMode("closed")}
          />}
        </div>

        <div
          className={
            isNavigating
              ? "hidden"
              : isSituationScreen && !showMobileSituationPanel && !isMapClosed
                ? "hidden sm:flex flex-1 flex-col bg-[var(--bg-canvas)] lg:col-start-1 lg:row-start-2 lg:border-r-2 lg:border-[var(--border-strong)] lg:max-h-[calc(100dvh-4.25rem)] lg:min-h-0"
                : "flex flex-1 flex-col bg-[var(--bg-canvas)] lg:col-start-1 lg:row-start-2 lg:border-r-2 lg:border-[var(--border-strong)] lg:max-h-[calc(100dvh-4.25rem)] lg:min-h-0"
          }
        >
          {isMapClosed ? (
            mobileScreenUsesMap ? (
              <div className="flex lg:hidden flex-wrap items-center justify-between gap-2 border-b-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3.5 py-2.5">
                <span className="inline-flex items-center gap-2 text-xs font-extrabold text-[var(--ink-secondary)]">
                  <MapPanelIcon size={16} />
                  <span>Peta disembunyikan</span>
                </span>
                <div className="flex flex-wrap items-center gap-2">
                  {isSituationScreen && (
                    <button
                      type="button"
                      onClick={() => setMobileSituationInfoOpen((prev) => !prev)}
                      aria-expanded={mobileSituationInfoOpen}
                      className={`inline-flex sm:hidden min-h-[40px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] px-3 text-xs font-extrabold ${
                        mobileSituationInfoOpen
                          ? "bg-[var(--cta-primary)] text-[var(--cta-ink)]"
                          : "bg-[var(--bg-elevated)] text-[var(--ink-primary)]"
                      }`}
                    >
                      <InfoCircleIcon size={15} />
                      <span>{mobileSituationInfoOpen ? "Tutup Info" : "Info"}</span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setMapViewMode("normal")}
                    className="inline-flex min-h-[40px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-primary)] px-3 text-xs font-extrabold text-[var(--cta-ink)]"
                  >
                    <MapPanelIcon size={16} />
                    <span>Tampilkan Peta</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setMapViewMode("fullscreen")}
                    className="inline-flex min-h-[40px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 text-xs font-extrabold text-[var(--ink-primary)] hover:bg-[var(--bg-canvas)]"
                  >
                    <FullscreenIcon size={16} />
                    <span>Layar Penuh</span>
                  </button>
                </div>
              </div>
            ) : null
          ) : mobileScreenUsesMap ? (
            <>
              {isSituationScreen && showMobileSituationPanel && (
                <div className="flex sm:hidden items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2">
                  <span className="inline-flex items-center gap-1.5 text-xs font-extrabold text-[var(--ink-primary)]">
                    <InfoCircleIcon size={15} className="text-[var(--primary)]" />
                    <span>Info Situasi &amp; Rute</span>
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      handleCancelManualLocation();
                      setMobileSituationInfoOpen(false);
                    }}
                    className="inline-flex min-h-[38px] items-center gap-1 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-xs font-bold text-[var(--ink-primary)]"
                  >
                    <CloseIcon size={14} />
                    <span>Tutup Info</span>
                  </button>
                </div>
              )}
              <div className="hidden sm:flex lg:hidden items-center justify-between gap-2 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-1.5">
                <span className="text-[11px] font-bold text-[var(--ink-secondary)]">
                  Panel Komando Evakuasi
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setMapViewMode("fullscreen")}
                    className="inline-flex min-h-[40px] items-center gap-1.5 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-xs font-bold text-[var(--ink-primary)]"
                  >
                    <FullscreenIcon size={14} />
                    <span>Layar Penuh</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setMapViewMode("closed")}
                    className="inline-flex min-h-[40px] items-center gap-1 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 text-xs font-bold text-[var(--ink-primary)]"
                  >
                    <CloseIcon size={14} />
                    <span>Tutup Peta</span>
                  </button>
                </div>
              </div>
            </>
          ) : null}

          <div
            className={`w-full flex-1 lg:min-h-0 lg:overflow-y-auto ${
              isSituationScreen && !showMobileSituationPanel ? "hidden sm:block" : ""
            }`}
          >
            <div className="mx-auto w-full max-w-3xl lg:max-w-none">
            {catalogVolcano && <VolcanoOverview
              volcano={catalogVolcano}
              fetchedAt={volcanoCatalog.catalog?.fetched_at ?? null}
              cached={isOffline || Boolean(catalogNotice || volcanoCatalog.error)}
              onRefresh={volcanoCatalog.refresh}
              loading={volcanoCatalog.loading}
              error={volcanoCatalog.error}
              isOffline={isOffline}
              zones={volcanoCatalog.hazards}
            >
              <section className="space-y-2 rounded-md border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 text-sm" aria-label="Rute keluar zona">
                <h3 className="font-bold">Rute keluar zona</h3>
                <p role="status">{manualLocationPicking
                  ? manualLocationPin ? formatCoords(manualLocationPin.lat, manualLocationPin.lng) : "Ketuk titik awal di peta."
                  : gpsSearching ? "Mencari lokasi perangkat…" : catalogExit.message}</p>
                {!manualLocationPicking && gpsError && <p className="text-xs">{gpsError}</p>}
                {approximateGpsPosition && !userLocation && (
                  <p className="text-xs">{approximateGpsPosition.label}. Rute memerlukan lokasi yang lebih akurat.</p>
                )}
                {catalogExit.route && (
                  <>
                    <p className="font-bold">{formatDistance(catalogExit.route.distanceM)} menuju titik keluar</p>
                    <p className="text-xs">Perkiraan berdasarkan jalan OpenStreetMap dan zona yang dipetakan. Kondisi jalan belum diverifikasi di lapangan. Ikuti arahan petugas.</p>
                    <details>
                      <summary className="cursor-pointer py-2 font-bold">Petunjuk arah</summary>
                      <ol className="list-decimal space-y-2 pl-5">
                        {catalogExit.route.steps.map((step, index) => (
                          <li key={index}>{step.instruction} · {formatDistance(step.distanceM)}</li>
                        ))}
                      </ol>
                    </details>
                  </>
                )}
                <div className="flex flex-wrap gap-2 [&>button]:min-h-11 [&>button]:rounded [&>button]:border [&>button]:px-3 [&>button]:text-xs [&>button]:font-bold [&>button:disabled]:opacity-50">
                  {manualLocationPicking ? <>
                    <button type="button" disabled={!manualLocationPin} onClick={handleConfirmManualLocation}>Konfirmasi Titik</button>
                    <button type="button" onClick={handleCancelManualLocation}>Batal</button>
                  </> : <>
                    <button type="button" onClick={resumeAutoGps}>
                      {gpsSearching ? "Ulangi Pencarian GPS" : "Gunakan GPS"}
                    </button>
                    <button type="button" onClick={handleBeginManualLocation}>Pilih Titik di Peta</button>
                    {catalogExit.canRetry && (
                      <button type="button" onClick={catalogExit.retry}>Cari ulang</button>
                    )}
                  </>}
                </div>
              </section>
            </VolcanoOverview>}
            {!catalogVolcano && activeScreen === "situation" && (
              <SituationPanel
                region={currentRegion}
                snapshot={snapshot}
                snapshotLoading={snapshotLoading}
                snapshotError={snapshotError}
                activeHazardCount={
                  combinedHazardCollection.features.length +
                  volunteerHazardCollection.features.length
                }
                      packStatus={packStatuses[selectedRegionId] ?? null}
                graphReady={routeGraphReady}
                graphLoading={graphLoading}
                userLocation={userLocation}
                locationCheck={locationCheck}
                locationLoading={locationLoading}
                locationError={locationError}
                gpsError={gpsError}
                gpsSearching={gpsSearching}
                approximateGpsLabel={!userLocation ? approximateGpsPosition?.label : undefined}
                evacuationBlockedReason={evacuationBlockedReason}
                evacuationSites={
                  <EvacuationSitesPanel
                    sites={evacuationSites.sites}
                    status={evacuationSites.status}
                    disabled={Boolean(evacuationBlockedReason) || graphLoading}
                    hasCurrentHazards={hasCurrentHazards}
                    onSelect={(id) => void handleStartEvacuation(id)}
                  />
                }
                manualLocationPicking={manualLocationPicking}
                manualLocationPin={manualLocationPin}
                manualLocationError={manualLocationError}
                onBeginManualLocation={handleBeginManualLocation}
                onConfirmManualLocation={handleConfirmManualLocation}
                onCancelManualLocation={handleCancelManualLocation}
                suggestedRegionName={suggestedRegion?.name}
                onSelectSuggestedRegion={suggestedRegion ? () => handleSelectRegion(suggestedRegion.region_id) : undefined}
                isOffline={isOffline}
                onStartEvacuation={() => void handleStartEvacuation()}
                onUseGps={resumeAutoGps}
                onRecheckLocation={() => void runLocationCheck()}
                onOpenOfflinePacks={() => setActiveScreen("packs")}
                onRetrySnapshot={() => void loadRegionData(selectedRegionId, isOffline)}
              />
            )}

            {activeScreen === "packs" && (
              <OfflinePackPanel
                regions={regions}
                selectedRegionId={selectedRegionId}
                packStatuses={packStatuses}
                downloadProgress={downloadProgress}
                packError={packError}
                isOffline={isOffline}
                onDownloadPack={(reg) => void handleDownloadPack(reg)}
                onRefreshSnapshotOnly={(id) => void handleRefreshSnapshotOnly(id)}
                onDeletePack={(id) => void handleDeletePack(id)}
                onSelectRegion={handleSelectRegion}
              />
            )}

            {activeScreen === "info" && (
              <PvmbgInfoPanel
                snapshot={snapshot}
                loading={snapshotLoading}
                error={snapshotError}
                isOffline={isOffline}
                onRefresh={() => void loadRegionData(selectedRegionId, isOffline)}
                onOpenOfflinePacks={() => setActiveScreen("packs")}
                catalogPanel={{
                  catalog: volcanoCatalog.catalog,
                  loading: volcanoCatalog.loading,
                  error: volcanoCatalog.error,
                  onRefresh: volcanoCatalog.refresh,
                  onOpenVolcano: handleSelectCatalogVolcano,
                }}
              />
            )}

            {activeScreen === "report" && (
              <>
                <div className="flex gap-2 p-4 pb-0" role="group" aria-label="Jenis laporan">
                  {(["road", "site"] as const).map((mode) => (
                    <button
                      key={mode}
                      type="button"
                      aria-pressed={reportMode === mode}
                      onClick={() => setReportMode(mode)}
                      className="min-h-[44px] rounded border border-[var(--border-strong)] px-3 text-xs font-bold aria-pressed:bg-[var(--ink-primary)] aria-pressed:text-[var(--bg-surface)]"
                    >
                      {mode === "road" ? "Hambatan Jalan" : "Usulkan Pos"}
                    </button>
                  ))}
                </div>
                {reportMode === "site" ? (
                  <div className="p-4">
                    <SiteProposalForm key={selectedRegionId} regionId={selectedRegionId} pin={sitePin} offline={isOffline} />
                  </div>
                ) : (
                  <VolunteerReportPanel
                    regionId={selectedRegionId}
                    isOffline={isOffline}
                    userLocation={userLocation}
                    reportPin={reportPin}
                    outboxReports={outboxReports}
                    serverReports={serverReports}
                    submitting={reportSubmitting}
                    syncing={reportSyncing}
                    feedback={reportFeedback}
                    onUseCurrentLocationForPin={() =>
                      setReportPin(userLocation && originInCoverage ? { lat: userLocation.lat, lng: userLocation.lng } : null)
                    }
                    onSubmitReport={handleSubmitReport}
                    onSyncNow={() => void handleFlushOutbox(selectedRegionId)}
                    onDeleteLocalReport={(id) => void handleDeleteLocalReport(id)}
                  />
                )}
              </>
            )}
            </div>
          </div>
        </div>

        {isNavigating && (
          <ActiveNavigationPanel
            plan={navigationPlan}
            isOffline={isOffline}
            gpsFix={navigationFix}
            gpsStatus={navigationGpsStatus}
            routingLoading={!outsideRouteCoverage && (graphLoading || routingLoading || poskoHydrating || Boolean(routeClosedByPosko && !routingError))}
            routingError={navigationError}
            destinationSiteName={destinationSite?.name}
            onSearchZoneExit={destinationSiteId ? () => void handleStartEvacuation() : undefined}
            voiceEnabled={voiceEnabled}
              onToggleVoice={() => {
              setVoiceEnabled((prev) => {
                if (prev) stopSpeech();
                return !prev;
              });
            }}
            onSpeakInstruction={speakIndonesian}
            onOpenReportFromNav={() => {
              stopSpeech();
              setReportMode("road");
              setReportPin(livePosition && !outsideRouteCoverage ? { lat: livePosition.lat, lng: livePosition.lng } : null);
              setActiveScreen("report");
            }}
            onEndNavigation={handleEndNavigation}
            onOpenOfflinePacks={() => setActiveScreen("packs")}
            onOpenPosko={() => setPoskoOpen(true)}
          />
        )}
      </main>

      {poskoOpen && (
        <PoskoPanel
          regionId={selectedRegionId}
          isOffline={isOffline}
          onSitesChanged={evacuationSites.reload}
          configured={Boolean(POSKO_PUBLIC_KEY)}
          graphId={poskoScope?.graphId}
          updates={poskoUpdates}
          onMessages={receivePoskoMessages}
          onClose={() => setPoskoOpen(false)}
        />
      )}
    </div>
  );
}

export default App;
