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
  fetchSimulations,
  flushOutboxReports,
  getFallbackSimulations,
  setForcedOffline,
  submitOrQueueReport,
} from "./api/bffClient";
import { useVolcanoCatalog } from "./api/volcanoCatalog";
import { ActiveNavigationPanel } from "./components/ActiveNavigationPanel";
import {
  DownloadPackIcon,
  InfoFeedIcon,
  RouteSafeIcon,
  VolunteerBarrierIcon,
} from "./components/Icons";
import { LandingPage } from "./components/LandingPage";
import {
  OfflinePackPanel,
  type PackDownloadProgress,
} from "./components/OfflinePackPanel";
import { PvmbgInfoPanel } from "./components/PvmbgInfoPanel";
import { SimulatorPanel } from "./components/SimulatorPanel";
import { SituationPanel } from "./components/SituationPanel";
import { TopStatusBar } from "./components/TopStatusBar";
import { VolunteerReportPanel } from "./components/VolunteerReportPanel";
import {
  db,
  deleteRegionPackOffline,
  getCachedSnapshot,
  getRegionPackStatus,
  listOutboxForRegion,
  saveRegionPackOffline,
  type OfflinePackStatus,
} from "./db/database";
import type { MapTheme } from "./map/basemapStyle";
import { readCurrentStandalone, usePwaInstall } from "./hooks/usePwaInstall";
import { useDisasterAlerts } from "./hooks/useDisasterAlerts";
import { DisasterAlertBanner } from "./components/DisasterAlertBanner";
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
import {
  PILOT_PRESET_LOCATIONS,
  type CandidateShelterRoute,
  type EvacuationPlanResponse,
  type GeoJsonFeatureCollection,
  type LocationCheckResponse,
  type OfficialKrbZones,
  type OutboxReport,
  type PilotPresetLocation,
  type RegionDefinition,
  type ReportCategory,
  type RoadGraph,
  type ShelterItem,
  type SimulationScenario,
  type UnifiedHazardSnapshot,
  type VolunteerReport,
} from "./types/models";
import {
  buildVolunteerHazardCollection,
  mergeVolunteerReports,
} from "./utils/format";
import { speakIndonesian, stopSpeech } from "./utils/voice";
import { isWithinNavigationBounds, navigationProgress, type NavigationFix } from "./routing/navigationProgress";
import { haversineDistanceM } from "./routing/geometry";

type ActiveScreen = "situation" | "navigate" | "packs" | "info" | "report";
const POSKO_PUBLIC_KEY = import.meta.env.VITE_POSKO_PUBLIC_KEY?.trim() ?? "";
const NO_POSKO_UPDATES: readonly PoskoUpdate[] = [];

function defaultLocationForRegion(regionId: string): {
  lat: number;
  lng: number;
  label: string;
} {
  const preset =
    PILOT_PRESET_LOCATIONS.find((p) => p.regionId === regionId) ??
    PILOT_PRESET_LOCATIONS[0];
  return {
    lat: preset.lat,
    lng: preset.lng,
    label: preset.label,
  };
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
  const [activeScreen, setActiveScreen] = useState<ActiveScreen>("situation");
  const isNavigating = activeScreen === "navigate";
  const [mobileMapExpanded, setMobileMapExpanded] = useState(false);
  const [simulatorOpen, setSimulatorOpen] = useState(false);
  const [poskoOpen, setPoskoOpen] = useState(false);

  const [browserOnline, setBrowserOnline] = useState<boolean>(() =>
    typeof navigator !== "undefined" ? navigator.onLine !== false : true,
  );
  const [forcedOfflineState, setForcedOfflineState] = useState(false);
  const isOffline = forcedOfflineState || !browserOnline;
  const disasterAlerts = useDisasterAlerts();
  const volcanoCatalog = useVolcanoCatalog(isOffline);

  const [regions, setRegions] = useState<RegionDefinition[]>([...FALLBACK_REGIONS]);
  const [selectedRegionId, setSelectedRegionId] = useState<string>("merapi");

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
  const [graphLoading, setGraphLoading] = useState(false);
  const [shelters, setShelters] = useState<ShelterItem[]>([]);

  const [snapshot, setSnapshot] = useState<UnifiedHazardSnapshot | null>(null);
  const [krbByRegion, setKrbByRegion] = useState<Record<string, OfficialKrbZones>>({});
  const officialKrbZones = krbByRegion[selectedRegionId];
  const [snapshotLoading, setSnapshotLoading] = useState(false);
  const [snapshotError, setSnapshotError] = useState<string | null>(null);

  const [scenarios, setScenarios] = useState<SimulationScenario[]>(() =>
    getFallbackSimulations("merapi"),
  );
  const [activeScenarioIds, setActiveScenarioIds] = useState<string[]>([]);

  const [outboxReports, setOutboxReports] = useState<OutboxReport[]>([]);
  const [serverReports, setServerReports] = useState<VolunteerReport[]>([]);
  const [reportSubmitting, setReportSubmitting] = useState(false);
  const [reportSyncing, setReportSyncing] = useState(false);
  const [reportFeedback, setReportFeedback] = useState<{
    kind: "success" | "error";
    message: string;
  } | null>(null);

  const [userLocation, setUserLocation] = useState(() =>
    defaultLocationForRegion("merapi"),
  );
  const [reportPin, setReportPin] = useState(() => {
    const loc = defaultLocationForRegion("merapi");
    return { lat: loc.lat, lng: loc.lng };
  });

  const [locationCheck, setLocationCheck] = useState<LocationCheckResponse | null>(null);
  const [locationLoading, setLocationLoading] = useState(false);
  const [locationError, setLocationError] = useState<string | null>(null);
  const [gpsError, setGpsError] = useState<string | null>(null);
  const [navigationFix, setNavigationFix] = useState<NavigationFix | null>(null);
  const navigationFixRef = useRef<NavigationFix | null>(null);
  const [gpsRerouteRequest, setGpsRerouteRequest] = useState(0);
  const [navigationGpsStatus, setNavigationGpsStatus] = useState<string | null>(null);

  const [evacuationPlan, setEvacuationPlan] = useState<EvacuationPlanResponse | null>(
    null,
  );
  const routeClosedByPosko = evacuationPlan?.selected?.edgeIds.some((id) => closedPoskoEdgeIds.includes(id));
  const [previousBlockedRoute, setPreviousBlockedRoute] =
    useState<CandidateShelterRoute | null>(null);
  const [selectedTargetShelterId, setSelectedTargetShelterId] = useState<string | null>(
    null,
  );
  const [routingLoading, setRoutingLoading] = useState(false);
  const [routingError, setRoutingError] = useState<string | null>(null);
  const [voiceEnabled, setVoiceEnabled] = useState(true);
  const voiceEnabledRef = useRef(voiceEnabled);
  voiceEnabledRef.current = voiceEnabled;

  const lastRouteRef = useRef<CandidateShelterRoute | null>(null);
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

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem("sigap-theme", theme);
    } catch {
      // Ignore storage persistence errors.
    }
  }, [theme]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setSimulatorOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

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
      if (!forcedOfflineState) {
        void handleFlushOutbox(selectedRegionId);
      }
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
  }, [forcedOfflineState, handleFlushOutbox, selectedRegionId]);

  useEffect(() => {
    let cancelled = false;
    void refreshAllPackStatuses(FALLBACK_REGIONS);

    if (!isOffline) {
      fetchRegions()
        .then((list) => {
          if (!cancelled && list.length > 0) {
            setRegions(list);
            void refreshAllPackStatuses(list);
          }
        })
        .catch(() => {
          // Keep fallback region definitions.
        });
    }

    return () => {
      cancelled = true;
    };
  }, [isOffline, refreshAllPackStatuses]);

  const loadRegionData = useCallback(
    async (regionId: string, offlineNow: boolean) => {
      const seq = regionLoadSeqRef.current + 1;
      regionLoadSeqRef.current = seq;
      const isRegionChange = loadedRegionIdRef.current !== regionId;

      setSnapshotError(null);
      setRoutingError(null);

      if (isRegionChange) {
        setSnapshotLoading(true);
        setGraphLoading(true);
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

      if (isRegionChange) {
        try {
          const [tileRec, graphRec, cachedShelters, cachedSnap, localOutbox] =
            await Promise.all([
              db.vectorTiles.get(regionId),
              db.roadGraphs.get(regionId),
              db.shelters.where("region_id").equals(regionId).toArray(),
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
          setShelters(cachedShelters);

          if (graphRec?.graph) {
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

        setScenarios(getFallbackSimulations(regionId));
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

      const simTask = fetchSimulations(regionId)
        .then((list) => {
          if (regionLoadSeqRef.current === seq && list.length > 0) {
            setScenarios(list);
          }
        })
        .catch(() => {
          // Keep deterministic fallback simulations.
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

      const packTask = hasGraphReady && cachedKrbZones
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
              setShelters(manifest.shelters);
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

      await Promise.all([snapshotTask, simTask, reportsTask, packTask]);
      await refreshAllPackStatuses(regionsRef.current);
    },
    [refreshAllPackStatuses],
  );

  useEffect(() => {
    void loadRegionData(selectedRegionId, isOffline);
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

  useEffect(() => {
    const activeScenarios = scenarios.filter((s) => activeScenarioIds.includes(s.scenario_id));
    const detected = detectDisasterAlert({
      regionName: currentRegion.name,
      snapshot,
      locationCheck,
      activeScenarios,
      isOffline,
    });
    if (detected) {
      disasterAlerts.notifyDisaster(detected);
    }
  }, [
    currentRegion.name,
    snapshot,
    locationCheck,
    scenarios,
    activeScenarioIds,
    isOffline,
    disasterAlerts.notifyDisaster,
  ]);

  const combinedHazardCollection = useMemo<GeoJsonFeatureCollection>(() => {
    const baseFeatures = snapshot?.hazard_polygons.features ?? [];
    const simFeatures = scenarios
      .filter((s) => activeScenarioIds.includes(s.scenario_id))
      .flatMap((s) => s.hazard_polygons.features);
    return {
      type: "FeatureCollection",
      features: [...baseFeatures, ...(officialKrbZones?.features ?? []), ...simFeatures],
    };
  }, [snapshot, officialKrbZones, scenarios, activeScenarioIds]);

  const mergedVolunteerMarkers = useMemo(
    () => mergeVolunteerReports(outboxReports, serverReports, selectedRegionId),
    [outboxReports, serverReports, selectedRegionId],
  );

  const volunteerHazardCollection = useMemo(
    () => buildVolunteerHazardCollection(mergedVolunteerMarkers),
    [mergedVolunteerMarkers],
  );

  const effectiveSnapshotForCheck = useMemo<UnifiedHazardSnapshot | null>(() => {
    if (!snapshot && combinedHazardCollection.features.length === 0) {
      return null;
    }
    if (!snapshot) {
      return {
        snapshot_id: "local-sim",
        region_id: selectedRegionId,
        generated_at: new Date().toISOString(),
        source: "simulation",
        volcano_summary: {
          ga_code: currentRegion.volcano_code,
          smithsonian_id: currentRegion.smithsonian_id,
          name: currentRegion.name,
          status_level: 3,
          status_label: "Simulasi Aktif",
          vona_color: null,
          last_var_noticenumber: null,
          official_recommendations: [],
        },
        hazard_polygons: combinedHazardCollection,
        advisories_and_press: { press_releases: [], visual_cameras: [] },
      };
    }
    return {
      ...snapshot,
      hazard_polygons: combinedHazardCollection,
    };
  }, [snapshot, combinedHazardCollection, selectedRegionId, currentRegion]);

  const runLocationCheck = useCallback(async () => {
    setLocationLoading(true);
    setLocationError(null);
    try {
      const result = await checkLocation(
        userLocation.lat,
        userLocation.lng,
        effectiveSnapshotForCheck,
        shelters,
        officialKrbZones,
      );
      setLocationCheck(result);
    } catch (err) {
      setLocationError(
        err instanceof Error ? err.message : "Gagal memeriksa lokasi.",
      );
      setLocationCheck(null);
    } finally {
      setLocationLoading(false);
    }
  }, [userLocation.lat, userLocation.lng, effectiveSnapshotForCheck, shelters, officialKrbZones]);

  useEffect(() => {
    void runLocationCheck();
  }, [runLocationCheck]);

  useEffect(() => {
    if (!isNavigating) return;
    setNavigationGpsStatus("Mencari posisi GPS…");
    if (!navigator.geolocation) {
      setNavigationGpsStatus("GPS tidak tersedia di browser ini.");
      return;
    }
    const bounds = [minLng, minLat, maxLng, maxLat] as const;
    let active = true;
    const watchId = navigator.geolocation.watchPosition(({ coords }) => {
      if (!active) return;
      const { latitude: lat, longitude: lng, accuracy } = coords;
      if (![lat, lng, accuracy].every(Number.isFinite) || Math.abs(lat) > 90 || Math.abs(lng) > 180 || accuracy < 0 || accuracy > 60) {
        setNavigationGpsStatus("Sinyal GPS kurang akurat. Peta memakai posisi terakhir yang tersedia.");
        return;
      }
      setNavigationGpsStatus(null);
      const previous = navigationFixRef.current;
      const route = lastRouteRef.current;
      const previousProgress = previous?.match?.route === route ? previous?.match?.progress.positionAlongRouteM : undefined;
      const match = route ? { route, progress: navigationProgress(route, [lng, lat], previousProgress) } : undefined;
      const fix = { lat, lng, accuracy, match };
      navigationFixRef.current = fix;
      setNavigationFix(fix);

      const inBounds = isWithinNavigationBounds(fix, bounds);
      if (!previous || isWithinNavigationBounds(previous, bounds) !== inBounds) {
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
  }, [isNavigating, minLng, minLat, maxLng, maxLat]);

  useEffect(() => {
    if (activeScreen !== "navigate") {
      wasNavigatingRef.current = false;
      return;
    }
    if (!graphReady || shelters.length === 0) {
      return;
    }
    if (poskoHydrating) {
      routeRequestIdRef.current += 1;
      return;
    }
    const position = navigationFixRef.current ?? userLocation;
    if (!isWithinNavigationBounds(position, [minLng, minLat, maxLng, maxLat])) {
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
      .findRoute({
        startLat: position.lat,
        startLng: position.lng,
        shelters,
        hazardCollections: [combinedHazardCollection, volunteerHazardCollection],
        targetShelterId: selectedTargetShelterId,
        previousEdgeIds: prevRoute?.edgeIds,
        closedPoskoEdgeIds,
        topK: 3,
      })
      .then((plan) => {
        if (routeRequestIdRef.current !== reqId) {
          return;
        }
        setEvacuationPlan(plan);
        if (plan.rerouteReason && prevRoute) {
          setPreviousBlockedRoute(prevRoute);
          if (voiceEnabledRef.current && plan.selected) {
            speakIndonesian(
              `Perhatian. Pengalihan jalur otomatis. ${plan.rerouteReason}. Ikuti jalur aman menuju ${plan.selected.shelter.name}.`,
            );
          }
        } else if (isInitialEntry) {
          setPreviousBlockedRoute(null);
          if (voiceEnabledRef.current && plan.selected) {
            const firstStep =
              plan.selected.steps.length > 2 &&
              plan.selected.steps[1].maneuver !== "arrive"
                ? plan.selected.steps[1]
                : plan.selected.steps[0];
            if (firstStep) {
              speakIndonesian(
                `Evakuasi dimulai menuju ${plan.selected.shelter.name}. ${firstStep.instruction}.`,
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
    graphReady,
    userLocation.lat,
    userLocation.lng,
    minLng,
    minLat,
    maxLng,
    maxLat,
    gpsRerouteRequest,
    shelters,
    combinedHazardCollection,
    volunteerHazardCollection,
    closedPoskoEdgeIds,
    poskoHydrating,
    selectedTargetShelterId,
  ]);

  const handleSelectRegion = (nextRegionId: string) => {
    if (nextRegionId === selectedRegionId) {
      return;
    }
    stopSpeech();
    setSelectedRegionId(nextRegionId);
    setActiveScenarioIds([]);
    setSelectedTargetShelterId(null);
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    lastRouteRef.current = null;
    const defaultLoc = defaultLocationForRegion(nextRegionId);
    setUserLocation(defaultLoc);
    setReportPin({ lat: defaultLoc.lat, lng: defaultLoc.lng });
    if (activeScreen === "navigate") {
      setActiveScreen("situation");
    }
  };

  const handleSelectPreset = (preset: PilotPresetLocation) => {
    setGpsError(null);
    navigationFixRef.current = null;
    setNavigationFix(null);
    if (preset.regionId !== selectedRegionId) {
      stopSpeech();
      setSelectedRegionId(preset.regionId);
      setActiveScenarioIds([]);
      setSelectedTargetShelterId(null);
      setEvacuationPlan(null);
      setPreviousBlockedRoute(null);
      lastRouteRef.current = null;
    }
    setUserLocation({
      lat: preset.lat,
      lng: preset.lng,
      label: preset.label,
    });
    setReportPin({ lat: preset.lat, lng: preset.lng });
  };

  const handleUseGps = () => {
    setGpsError(null);
    if (typeof navigator === "undefined" || !navigator.geolocation) {
      setGpsError(
        "Geolocation tidak tersedia di browser ini. Gunakan preset posisi pilot.",
      );
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (position) => {
        setUserLocation({
          lat: position.coords.latitude,
          lng: position.coords.longitude,
          label: "GPS Perangkat",
        });
        setReportPin({
          lat: position.coords.latitude,
          lng: position.coords.longitude,
        });
      },
      () => {
        setGpsError(
          "Izin lokasi ditolak atau sinyal GPS lemah di dalam ruangan. Gunakan preset posisi pilot.",
        );
      },
      { enableHighAccuracy: true, timeout: 6000 },
    );
  };

  const handleStartEvacuation = async () => {
    setSelectedTargetShelterId(null);
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    setRoutingError(null);
    lastRouteRef.current = null;
    setActiveScreen("navigate");

    if (!graphReady && isOffline) {
      setRoutingError(
        "Graf jalan wilayah ini belum tersimpan di perangkat. Unduh paket offline saat sinyal tersedia.",
      );
      return;
    }

    if (!graphReady && !isOffline) {
      const regionLoadSeq = regionLoadSeqRef.current;
      setGraphLoading(true);
      try {
        const manifest = await fetchRegionPack(selectedRegionId);
        if (regionLoadSeqRef.current !== regionLoadSeq) return;
        setShelters(manifest.shelters);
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

  const handleSelectShelterOnMap = (shelter: ShelterItem) => {
    setSelectedTargetShelterId(shelter.shelter_id);
    setPreviousBlockedRoute(null);
    setActiveScreen("navigate");
  };

  const handleSelectAlternativeShelter = (shelterId: string) => {
    setPreviousBlockedRoute(null);
    setSelectedTargetShelterId(shelterId || null);
  };

  const handleEndNavigation = () => {
    stopSpeech();
    routeRequestIdRef.current += 1;
    setRoutingLoading(false);
    setRoutingError(null);
    setActiveScreen("situation");
    setEvacuationPlan(null);
    setPreviousBlockedRoute(null);
    setSelectedTargetShelterId(null);
    lastRouteRef.current = null;
  };

  const handleDownloadPack = async (region: RegionDefinition) => {
    setPackError(null);
    setDownloadProgress({
      regionId: region.region_id,
      stage: "Mengunduh manifest, graf OSM & 15 TES...",
      loadedBytes: 0,
      totalBytes: region.pmtiles_bytes + region.graph_bytes,
      percent: 5,
    });

    try {
      const manifest = await fetchRegionPack(region.region_id);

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

      if (region.region_id === selectedRegionId) {
        setShelters(manifest.shelters);
        setRoadGraph(manifest.road_graph_sample);
        await routerClient.loadGraph(manifest.road_graph_sample);
        setGraphReady(true);
        if (freshSnap) {
          setSnapshot(freshSnap);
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
        message: "Blokir lokal dihapus. Mesin routing menghitung ulang jalur aman.",
      });
    } catch {
      setReportFeedback({
        kind: "error",
        message: "Gagal menghapus blokir lokal dari IndexedDB.",
      });
    }
  };

  const handleToggleForcedOffline = () => {
    const next = !forcedOfflineState;
    setForcedOffline(next);
    setForcedOfflineState(next);
    if (!next && browserOnline) {
      void handleFlushOutbox(selectedRegionId);
    }
  };

  const handleToggleScenario = (scenarioId: string) => {
    setActiveScenarioIds((prev) =>
      prev.includes(scenarioId)
        ? prev.filter((id) => id !== scenarioId)
        : [...prev, scenarioId],
    );
  };

  const handleResetSimulations = () => {
    setActiveScenarioIds([]);
    setForcedOffline(false);
    setForcedOfflineState(false);
    setPreviousBlockedRoute(null);
    if (browserOnline) {
      void loadRegionData(selectedRegionId, false);
    }
  };

  const pmtilesUrl = isOffline ? offlinePmtilesUrls[selectedRegionId] ?? null : null;
  const livePosition = isNavigating && navigationFix
    ? { ...navigationFix, label: "GPS Perangkat" }
    : userLocation;
  const outsideRouteCoverage = !isWithinNavigationBounds(livePosition, currentRegion.bbox);
  const navigationError = outsideRouteCoverage
    ? `Posisi Anda di luar cakupan paket ${currentRegion.name}. Pilih wilayah yang sesuai.`
    : routingError ?? (!graphLoading && !graphReady
    ? "Graf jalan wilayah ini belum tersedia. Buka paket offline untuk memeriksa unduhan."
    : !graphLoading && graphReady && shelters.length === 0
      ? "Belum ada titik evakuasi untuk wilayah ini."
      : null);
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
        theme={theme}
        onToggleTheme={toggleTheme}
        isOffline={isOffline}
        regions={regions}
        selectedRegionId={selectedRegionId}
        onSelectRegion={handleSelectRegion}
        pwaInstall={pwaInstall}
        disasterAlerts={disasterAlerts}
        onStartEvacuation={() => {
          setShowLanding(false);
          void handleStartEvacuation();
        }}
        onEnterApp={(initialScreen) => {
          if (initialScreen) {
            setActiveScreen(initialScreen);
          }
          setShowLanding(false);
        }}
      />
    );
  }

  return (
    <div className="flex h-dvh w-full max-w-full flex-col overflow-x-hidden bg-[var(--bg-canvas)] text-[var(--ink-primary)]">
      {!isNavigating && (
        <TopStatusBar
          regions={regions}
          selectedRegionId={selectedRegionId}
          onSelectRegion={handleSelectRegion}
          isOffline={isOffline}
          forcedOffline={forcedOfflineState}
          snapshotUpdatedAt={snapshot?.generated_at ?? null}
          theme={theme}
          onToggleTheme={toggleTheme}
          simulatorOpen={simulatorOpen}
          activeSimulationCount={activeScenarioIds.length}
          onToggleSimulator={() => setSimulatorOpen((prev) => !prev)}
          onOpenPosko={() => setPoskoOpen(true)}
          onOpenLanding={() => setShowLanding(true)}
        />
      )}
      {disasterAlerts.activeAlert && (
        <DisasterAlertBanner
          alert={disasterAlerts.activeAlert}
          onEvacuate={() => {
            disasterAlerts.dismissAlert();
            void handleStartEvacuation();
          }}
          onDismiss={disasterAlerts.dismissAlert}
        />
      )}

      <main className="relative flex flex-1 min-h-0 flex-col lg:flex-row-reverse overflow-hidden">
        <div
          className={`relative flex min-w-0 transition-all duration-150 ${
            isNavigating
              ? "h-full flex-1"
              : mobileMapExpanded
                ? "h-[68dvh] shrink-0"
                : "h-[40dvh] min-h-[210px] shrink-0"
          } lg:h-full lg:flex-1`}
        >
          <EvacuationMap
            theme={theme}
            region={currentRegion}
            pmtilesUrl={pmtilesUrl}
            isOffline={isOffline}
            navigationActive={isNavigating}
            followGps={isNavigating && Boolean(navigationFix)}
            volcanoSummary={snapshot?.volcano_summary ?? null}
            shelters={shelters}
            selectedShelterId={(isNavigating ? navigationPlan : evacuationPlan)?.selected?.shelter.shelter_id ?? null}
            userLocation={livePosition}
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
            reportPin={reportPin}
            onPickReportCoordinate={(lat, lng) => setReportPin({ lat, lng })}
            onSelectShelter={handleSelectShelterOnMap}
          />
        </div>

        <div className={isNavigating ? "hidden" : "flex min-h-0 flex-1 flex-col border-t-2 border-[var(--border-strong)] bg-[var(--bg-canvas)] lg:w-[420px] lg:flex-none lg:border-t-0 lg:border-r-2"}>
          <div className="flex items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-1 lg:hidden">
            <span className="text-[11px] font-bold text-[var(--ink-secondary)]">
              Panel Komando Evakuasi
            </span>
            <button
              type="button"
              onClick={() => setMobileMapExpanded((prev) => !prev)}
              className="min-h-[44px] rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 text-xs font-bold text-[var(--ink-primary)]"
            >
              {mobileMapExpanded ? "Perbesar Panel" : "Perluas Peta"}
            </button>
          </div>

          <div className="order-1 min-h-0 flex-1 overflow-y-auto lg:order-2">
            {activeScreen === "situation" && (
              <SituationPanel
                region={currentRegion}
                snapshot={snapshot}
                snapshotLoading={snapshotLoading}
                snapshotError={snapshotError}
                activeHazardCount={
                  combinedHazardCollection.features.length +
                  volunteerHazardCollection.features.length
                }
                activeSimulationCount={activeScenarioIds.length}
                packStatus={packStatuses[selectedRegionId] ?? null}
                graphReady={graphReady}
                graphLoading={graphLoading}
                userLocation={userLocation}
                locationCheck={locationCheck}
                locationLoading={locationLoading}
                locationError={locationError}
                gpsError={gpsError}
                isOffline={isOffline}
                onStartEvacuation={() => void handleStartEvacuation()}
                onUseGps={handleUseGps}
                onSelectPreset={handleSelectPreset}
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
                  onOpenPack: (regionId) => {
                    handleSelectRegion(regionId);
                    setActiveScreen("packs");
                  },
                }}
              />
            )}

            {activeScreen === "report" && (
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
                  setReportPin({ lat: userLocation.lat, lng: userLocation.lng })
                }
                onSubmitReport={handleSubmitReport}
                onSyncNow={() => void handleFlushOutbox(selectedRegionId)}
                onDeleteLocalReport={(id) => void handleDeleteLocalReport(id)}
              />
            )}
          </div>

          <nav
            aria-label="Navigasi Utama"
            className="order-2 shrink-0 grid grid-cols-4 border-t-2 border-[var(--border-strong)] bg-[var(--bg-surface)] lg:order-1 lg:border-t-0 lg:border-b-2"
          >
            {navItems.map((item) => (
              <button
                key={item.label}
                type="button"
                onClick={() => {
                  setActiveScreen(item.id);
                  if (item.id === "report") {
                    setReportPin({ lat: userLocation.lat, lng: userLocation.lng });
                  }
                }}
                aria-current={item.activeMatch ? "page" : undefined}
                className={`flex min-h-[52px] flex-col items-center justify-center gap-1.5 px-2 py-2 text-[11px] font-extrabold transition-colors ${
                  item.activeMatch
                    ? "bg-[var(--ink-primary)] text-[var(--bg-surface)]"
                    : "text-[var(--ink-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--ink-primary)]"
                }`}
              >
                {item.icon}
                <span className="truncate max-w-full">{item.label}</span>
              </button>
            ))}
          </nav>
        </div>

        {isNavigating && (
          <ActiveNavigationPanel
            plan={navigationPlan}
            isOffline={isOffline}
            gpsFix={navigationFix}
            gpsStatus={navigationGpsStatus}
            routingLoading={!outsideRouteCoverage && (graphLoading || routingLoading || poskoHydrating || Boolean(routeClosedByPosko && !routingError))}
            routingError={navigationError}
            voiceEnabled={voiceEnabled}
            activeSimulationCount={activeScenarioIds.length}
            selectedTargetShelterId={selectedTargetShelterId}
            onToggleVoice={() => {
              setVoiceEnabled((prev) => {
                if (prev) stopSpeech();
                return !prev;
              });
            }}
            onSpeakInstruction={speakIndonesian}
            onSelectAlternativeShelter={handleSelectAlternativeShelter}
            onOpenReportFromNav={() => {
              stopSpeech();
              setReportPin({ lat: livePosition.lat, lng: livePosition.lng });
              setActiveScreen("report");
            }}
            onEndNavigation={handleEndNavigation}
            onOpenOfflinePacks={() => setActiveScreen("packs")}
            onOpenSimulator={() => setSimulatorOpen(true)}
            onOpenPosko={() => setPoskoOpen(true)}
            onSelectPreset={handleSelectPreset}
            onResetSimulations={handleResetSimulations}
          />
        )}
      </main>

      <SimulatorPanel
        open={simulatorOpen}
        scenarios={scenarios}
        activeScenarioIds={activeScenarioIds}
        forcedOffline={forcedOfflineState}
        userLocation={userLocation}
        onClose={() => setSimulatorOpen(false)}
        onToggleScenario={handleToggleScenario}
        onToggleForcedOffline={handleToggleForcedOffline}
        onSelectPreset={handleSelectPreset}
        onResetAll={handleResetSimulations}
      />
      {poskoOpen && (
        <PoskoPanel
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
