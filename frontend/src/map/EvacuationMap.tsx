import { useEffect, useMemo, useRef, useState } from "react";
import {
  LngLatBounds,
  Map as MapLibreMap,
  Marker,
  NavigationControl,
  ScaleControl,
  type GeoJSONSource,
  type JumpToOptions,
  type MapMouseEvent,
} from "maplibre-gl";
import {
  CloseIcon,
  ExitFullscreenIcon,
  FullscreenIcon,
  GpsTargetIcon,
  InfoCircleIcon,
  LayersIcon,
} from "../components/Icons";
import type {
  GeoJsonFeatureCollection,
  RegionDefinition,
  RoadGraph,
  VolcanoSummary,
  ZoneExitRoute,
} from "../types/models";
import type { MergedVolunteerMarker } from "../utils/format";
import { buildBasemapStyle, type MapTheme } from "./basemapStyle";
import { ensurePmtilesProtocolRegistered } from "./pmtilesProtocol";

export interface MapLayerVisibility {
  officialHazards: boolean;
  vonaAsh: boolean;
  volunteerReports: boolean;
  wmsPvmbg: boolean;
}

export interface EvacuationMapProps {
  theme: MapTheme;
  region: Pick<RegionDefinition, "region_id" | "name" | "center_lat" | "center_lng" | "bbox">;
  summitName?: string;
  overviewOnly?: boolean;
  overviewZonesLoading?: boolean;
  pmtilesUrl: string | null;
  isOffline: boolean;
  navigationActive: boolean;
  followGps: boolean;
  centerOnFirstLocation?: boolean;
  volcanoSummary: VolcanoSummary | null;
  userLocation: { lat: number; lng: number; label: string } | null;
  hazardCollection: GeoJsonFeatureCollection;
  overviewRecommendationZones?: GeoJsonFeatureCollection;
  poskoClosedLines: GeoJsonFeatureCollection;
  volunteerHazards: GeoJsonFeatureCollection;
  volunteerMarkers: MergedVolunteerMarker[];
  activeRoute: ZoneExitRoute | null;
  previousBlockedRoute: ZoneExitRoute | null;
  roadGraph: RoadGraph | null;
  isReportPinMode: boolean;
  reportPin: { lat: number; lng: number } | null;
  reportPinLabel?: string;
  onPickReportCoordinate: (lat: number, lng: number) => void;
  manualLocationPicking?: boolean;
  manualLocationPin?: { lat: number; lng: number } | null;
  onPickManualLocation?: (lat: number, lng: number) => void;
  isFullscreen?: boolean;
  isHidden?: boolean;
  layoutKey?: string;
  mobileInfoOpen?: boolean;
  onToggleMobileInfo?: () => void;
  onToggleFullscreen?: () => void;
  onCloseMap?: () => void;
}

const EMPTY_COLLECTION: GeoJsonFeatureCollection = {
  type: "FeatureCollection",
  features: [],
};

function buildRoadGraphCollection(graph: RoadGraph | null): GeoJsonFeatureCollection {
  if (!graph || graph.edges.length === 0) {
    return EMPTY_COLLECTION;
  }
  return {
    type: "FeatureCollection",
    features: graph.edges.map((edge) => ({
      type: "Feature",
      id: edge.id,
      geometry: {
        type: "LineString",
        coordinates: edge.coordinates,
      },
      properties: {
        highway_type: edge.highway_type,
      },
    })),
  };
}

function buildRouteCollection(route: ZoneExitRoute | null): GeoJsonFeatureCollection {
  if (!route || route.geometry.coordinates.length < 2) {
    return EMPTY_COLLECTION;
  }
  return {
    type: "FeatureCollection",
    features: [
      {
        type: "Feature",
        id: `route-${route.targetNodeId}`,
        geometry: route.geometry,
        properties: {},
      },
    ],
  };
}

function splitHazardsByAction(collection: GeoJsonFeatureCollection): {
  hard: GeoJsonFeatureCollection;
  soft: GeoJsonFeatureCollection;
  info: GeoJsonFeatureCollection;
} {
  const hard: GeoJsonFeatureCollection["features"] = [];
  const soft: GeoJsonFeatureCollection["features"] = [];
  const info: GeoJsonFeatureCollection["features"] = [];

  for (const feature of collection.features) {
    const action = feature.properties?.routing_action;
    if (action === "HARD_BLOCK") {
      hard.push(feature);
    } else if (action === "SOFT_PENALTY") {
      soft.push(feature);
    } else if (action === "INFO_ONLY") {
      info.push(feature);
    }
  }

  return {
    hard: { type: "FeatureCollection", features: hard },
    soft: { type: "FeatureCollection", features: soft },
    info: { type: "FeatureCollection", features: info },
  };
}

function escapeHtml(input: string): string {
  return input
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

type MapGeoJsonInput = Parameters<GeoJSONSource["setData"]>[0];

function setGeoJsonSourceData(
  map: MapLibreMap,
  sourceId: string,
  data: GeoJsonFeatureCollection,
): void {
  const source = map.getSource(sourceId) as GeoJSONSource | undefined;
  if (source && typeof source.setData === "function") {
    source.setData(data as unknown as MapGeoJsonInput);
  }
}

export function EvacuationMap({
  theme,
  region,
  summitName,
  overviewOnly = false,
  overviewZonesLoading = false,
  pmtilesUrl,
  isOffline,
  navigationActive,
  followGps,
  centerOnFirstLocation = false,
  volcanoSummary,
  userLocation,
  hazardCollection,
  overviewRecommendationZones = EMPTY_COLLECTION,
  poskoClosedLines,
  volunteerHazards,
  volunteerMarkers,
  activeRoute,
  previousBlockedRoute,
  roadGraph,
  isReportPinMode,
  reportPin,
  reportPinLabel = "Pin Hambatan Relawan",
  onPickReportCoordinate,
  manualLocationPicking = false,
  manualLocationPin = null,
  onPickManualLocation,
  isFullscreen = false,
  isHidden = false,
  layoutKey = "",
  mobileInfoOpen = false,
  onToggleMobileInfo,
  onToggleFullscreen,
  onCloseMap,
}: EvacuationMapProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const previousCameraRef = useRef<{ regionId: string; camera: JumpToOptions } | null>(null);
  const wasFollowingGpsRef = useRef(false);
  const centeredOnFirstLocationRef = useRef(false);
  const styleReadyRef = useRef(false);
  const styleSignatureRef = useRef<string>("");
  const lastRegionIdRef = useRef<string>("");
  const overviewZonesFramedRef = useRef(false);
  const onPickCoordinate = manualLocationPicking
    ? onPickManualLocation
    : isReportPinMode
      ? onPickReportCoordinate
      : undefined;
  const onPickCoordinateRef = useRef(onPickCoordinate);

  const summitMarkerRef = useRef<Marker | null>(null);
  const userMarkerRef = useRef<Marker | null>(null);
  const pickedCoordinateMarkerRef = useRef<Marker | null>(null);
  const volunteerMarkersRef = useRef<Marker[]>([]);

  const [webglError, setWebglError] = useState<string | null>(null);
  const [layerMenuOpen, setLayerMenuOpen] = useState(false);
  const [layerVisibility, setLayerVisibility] = useState<MapLayerVisibility>({
    officialHazards: true,
    vonaAsh: true,
    volunteerReports: true,
    wmsPvmbg: false,
  });

  onPickCoordinateRef.current = onPickCoordinate;

  const splitHazards = useMemo(
    () => splitHazardsByAction(hazardCollection),
    [hazardCollection],
  );
  const roadGraphCollection = useMemo(
    () => buildRoadGraphCollection(roadGraph),
    [roadGraph],
  );
  const activeRouteCollection = useMemo(
    () => buildRouteCollection(activeRoute),
    [activeRoute],
  );
  const previousRouteCollection = useMemo(
    () => buildRouteCollection(previousBlockedRoute),
    [previousBlockedRoute],
  );

  const latestDataRef = useRef({
    theme,
    pmtilesUrl,
    isOffline,
    layerVisibility,
    splitHazards,
    overviewRecommendationZones,
    poskoClosedLines,
    volunteerHazards,
    roadGraphCollection,
    activeRouteCollection,
    previousRouteCollection,
  });
  latestDataRef.current = {
    theme,
    pmtilesUrl,
    isOffline,
    layerVisibility,
    splitHazards,
    overviewRecommendationZones,
    poskoClosedLines,
    volunteerHazards,
    roadGraphCollection,
    activeRouteCollection,
    previousRouteCollection,
  };

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setLayerMenuOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const syncOverlaysToMap = (map: MapLibreMap) => {
    if (!map.isStyleLoaded() && !styleReadyRef.current) {
      return;
    }

    const {
      theme: currentTheme,
      pmtilesUrl: currentPmtilesUrl,
      isOffline: currentlyOffline,
      layerVisibility: vis,
      splitHazards: hazards,
      overviewRecommendationZones: recommendationZones,
      poskoClosedLines: poskoFc,
      volunteerHazards: volHazards,
      roadGraphCollection: graphFc,
      activeRouteCollection: activeFc,
      previousRouteCollection: prevFc,
    } = latestDataRef.current;

    const wmsEnabled = vis.wmsPvmbg && !currentlyOffline;
    if (wmsEnabled) {
      if (!map.getSource("pvmbg-wms")) {
        map.addSource("pvmbg-wms", {
          type: "raster",
          tiles: [
            "/bff/v1/wms?layers=stakeholder_pvmbg:Jabar_Zonasi&bbox={bbox-epsg-3857}",
          ],
          tileSize: 256,
        });
      }
      if (!map.getLayer("pvmbg-wms-layer")) {
        const beforeId = map.getLayer("sigap-info-fill")
          ? "sigap-info-fill"
          : map.getLayer("sigap-hard-fill")
            ? "sigap-hard-fill"
            : undefined;
        map.addLayer(
          {
            id: "pvmbg-wms-layer",
            type: "raster",
            source: "pvmbg-wms",
            paint: {
              "raster-opacity": 0.45,
            },
          },
          beforeId,
        );
      }
    } else {
      if (map.getLayer("pvmbg-wms-layer")) {
        map.removeLayer("pvmbg-wms-layer");
      }
      if (map.getSource("pvmbg-wms")) {
        map.removeSource("pvmbg-wms");
      }
    }

    const ensureSource = (id: string, data: GeoJsonFeatureCollection) => {
      if (!map.getSource(id)) {
        map.addSource(id, {
          type: "geojson",
          data: data as unknown as MapGeoJsonInput,
        });
      } else {
        setGeoJsonSourceData(map, id, data);
      }
    };

    ensureSource("sigap-road-fallback", currentPmtilesUrl ? EMPTY_COLLECTION : graphFc);
    ensureSource("sigap-hazards-hard", hazards.hard);
    ensureSource("sigap-hazards-soft", hazards.soft);
    ensureSource("sigap-hazards-info", hazards.info);
    ensureSource("sigap-posko-closures", poskoFc);
    ensureSource("sigap-volunteer-buffers", volHazards);
    ensureSource("sigap-route-previous", prevFc);
    ensureSource("sigap-route-active", activeFc);

    if (!map.getLayer("sigap-road-fallback-line")) {
      map.addLayer({
        id: "sigap-road-fallback-line",
        type: "line",
        source: "sigap-road-fallback",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: {
          "line-color": currentTheme === "dark" ? "#3B3833" : "#B8B1A5",
          "line-width": 1.6,
          "line-opacity": 0.9,
        },
      });
    }

    if (!map.getLayer("sigap-info-fill")) {
      map.addLayer({
        id: "sigap-info-fill",
        type: "fill",
        source: "sigap-hazards-info",
        paint: {
          "fill-color": "#CA8A04",
          "fill-opacity": 0.08,
        },
      });
      map.addLayer({
        id: "sigap-info-line",
        type: "line",
        source: "sigap-hazards-info",
        paint: {
          "line-color": "#CA8A04",
          "line-width": 2,
          "line-dasharray": [3, 3],
        },
      });
    }

    if (!map.getLayer("sigap-soft-fill")) {
      map.addLayer({
        id: "sigap-soft-fill",
        type: "fill",
        source: "sigap-hazards-soft",
        paint: {
          "fill-color": "#EA580C",
          "fill-opacity": 0.18,
        },
      });
      map.addLayer({
        id: "sigap-soft-line",
        type: "line",
        source: "sigap-hazards-soft",
        paint: {
          "line-color": "#EA580C",
          "line-width": 2,
          "line-dasharray": [4, 3],
        },
      });
    }

    if (!map.getLayer("sigap-hard-fill")) {
      map.addLayer({
        id: "sigap-hard-fill",
        type: "fill",
        source: "sigap-hazards-hard",
        paint: {
          "fill-color": "#DC2626",
          "fill-opacity": 0.24,
        },
      });
      map.addLayer({
        id: "sigap-hard-line",
        type: "line",
        source: "sigap-hazards-hard",
        paint: {
          "line-color": "#DC2626",
          "line-width": 2.5,
        },
      });
    }

    if (overviewOnly) {
      ensureSource("sigap-magma-recommendations", recommendationZones);
      if (!map.getLayer("sigap-magma-recommendations-line")) {
        map.addLayer({
          id: "sigap-magma-recommendations-line",
          type: "line",
          source: "sigap-magma-recommendations",
          paint: {
            "line-color": "#C026D3",
            "line-width": 3,
            "line-dasharray": [2, 2],
          },
        });
      }
    }

    if (!map.getLayer("sigap-volunteer-fill")) {
      map.addLayer({
        id: "sigap-volunteer-fill",
        type: "fill",
        source: "sigap-volunteer-buffers",
        paint: {
          "fill-color": "#FACC15",
          "fill-opacity": 0.22,
        },
      });
      map.addLayer({
        id: "sigap-volunteer-casing",
        type: "line",
        source: "sigap-volunteer-buffers",
        paint: {
          "line-color": "#141413",
          "line-width": 3,
        },
      });
      map.addLayer({
        id: "sigap-volunteer-dash",
        type: "line",
        source: "sigap-volunteer-buffers",
        paint: {
          "line-color": "#FACC15",
          "line-width": 2,
          "line-dasharray": [2, 2],
        },
      });
    }

    if (!map.getLayer("sigap-route-previous-line")) {
      map.addLayer({
        id: "sigap-route-previous-line",
        type: "line",
        source: "sigap-route-previous",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: {
          "line-color": "#DC2626",
          "line-width": 4,
          "line-dasharray": [3, 2],
          "line-opacity": 0.92,
        },
      });
    }

    if (!map.getLayer("sigap-posko-closure-line")) {
      map.addLayer({
        id: "sigap-posko-closure-line",
        type: "line",
        source: "sigap-posko-closures",
        layout: { "line-cap": "round" },
        paint: { "line-color": "#B91C1C", "line-width": 6 },
      });
    }

    if (!map.getLayer("sigap-route-active-casing")) {
      map.addLayer({
        id: "sigap-route-active-casing",
        type: "line",
        source: "sigap-route-active",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: {
          "line-color": currentTheme === "dark" ? "#0F0F0E" : "#FFFFFF",
          "line-width": 11,
        },
      });
      map.addLayer({
        id: "sigap-route-active-line",
        type: "line",
        source: "sigap-route-active",
        layout: { "line-cap": "round", "line-join": "round" },
        paint: {
          "line-color": "#16A34A",
          "line-width": 7,
        },
      });
    }

    const setVis = (layerId: string, visible: boolean) => {
      if (map.getLayer(layerId)) {
        map.setLayoutProperty(layerId, "visibility", visible ? "visible" : "none");
      }
    };

    setVis("sigap-hard-fill", vis.officialHazards);
    setVis("sigap-hard-line", vis.officialHazards);
    setVis("sigap-info-fill", vis.officialHazards);
    setVis("sigap-info-line", vis.officialHazards);
    setVis("sigap-soft-fill", vis.vonaAsh);
    setVis("sigap-soft-line", vis.vonaAsh);
    setVis("sigap-volunteer-fill", vis.volunteerReports);
    setVis("sigap-volunteer-casing", vis.volunteerReports);
    setVis("sigap-volunteer-dash", vis.volunteerReports);
  };

  useEffect(() => {
    const container = containerRef.current;
    if (!container || mapRef.current) {
      return;
    }

    try {
      ensurePmtilesProtocolRegistered();
      const initialStyle = buildBasemapStyle(theme, pmtilesUrl, isOffline);
      styleSignatureRef.current = `${theme}|${isOffline}|${pmtilesUrl ?? ""}`;

      const map = new MapLibreMap({
        container,
        style: initialStyle,
        center: [region.center_lng, region.center_lat],
        zoom: 11.4,
        attributionControl: { compact: false },
      });

      map.addControl(
        new NavigationControl({ showCompass: true, showZoom: true }),
        "bottom-right",
      );
      map.addControl(
        new ScaleControl({ maxWidth: 110, unit: "metric" }),
        "bottom-left",
      );

      map.on("style.load", () => {
        styleReadyRef.current = true;
        syncOverlaysToMap(map);
      });

      map.on("click", (event: MapMouseEvent) => {
        const { lat, lng } = event.lngLat.wrap();
        onPickCoordinateRef.current?.(lat, lng);
      });

      mapRef.current = map;
      lastRegionIdRef.current = region.region_id;
      setWebglError(null);

      const resizeObserver =
        typeof ResizeObserver !== "undefined"
          ? new ResizeObserver(() => {
              map.resize();
            })
          : null;
      resizeObserver?.observe(container);

      return () => {
        resizeObserver?.disconnect();
        summitMarkerRef.current?.remove();
        userMarkerRef.current?.remove();
        pickedCoordinateMarkerRef.current?.remove();
        for (const m of volunteerMarkersRef.current) m.remove();
        volunteerMarkersRef.current = [];
        map.remove();
        mapRef.current = null;
        styleReadyRef.current = false;
      };
    } catch (err) {
      setWebglError(
        err instanceof Error
          ? err.message
          : "WebGL tidak tersedia di perangkat atau browser ini.",
      );
      return;
    }
  }, []);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    const nextSignature = `${theme}|${isOffline}|${pmtilesUrl ?? ""}`;
    if (styleSignatureRef.current === nextSignature) {
      return;
    }
    styleSignatureRef.current = nextSignature;
    styleReadyRef.current = false;
    map.setStyle(buildBasemapStyle(theme, pmtilesUrl, isOffline), { diff: false });
  }, [theme, pmtilesUrl, isOffline]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    syncOverlaysToMap(map);
  }, [
    splitHazards,
    overviewRecommendationZones,
    poskoClosedLines,
    volunteerHazards,
    roadGraphCollection,
    activeRouteCollection,
    previousRouteCollection,
    layerVisibility,
    isOffline,
    pmtilesUrl,
    theme,
  ]);

  useEffect(() => {
    if (isHidden) return;
    const map = mapRef.current;
    if (!map) return;
    map.resize();
    const frame = window.requestAnimationFrame(() => {
      mapRef.current?.resize();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [isFullscreen, isHidden, layoutKey]);

  useEffect(() => {
    const map = mapRef.current;
    const container = containerRef.current;
    if (
      !map ||
      isHidden ||
      !container ||
      container.clientWidth === 0 ||
      container.clientHeight === 0 ||
      lastRegionIdRef.current === region.region_id
    ) {
      return;
    }
    lastRegionIdRef.current = region.region_id;
    overviewZonesFramedRef.current = false;
    const [minLng, minLat, maxLng, maxLat] = region.bbox;
    map.fitBounds(
      [
        [minLng, minLat],
        [maxLng, maxLat],
      ],
      {
        padding: { top: 64, bottom: 52, left: 24, right: 56 },
        duration: 450,
        maxZoom: 12,
      },
    );
  }, [region, isHidden, layoutKey]);

  useEffect(() => {
    const map = mapRef.current;
    const container = containerRef.current;
    if (
      !map ||
      isHidden ||
      !container ||
      container.clientWidth === 0 ||
      container.clientHeight === 0 ||
      !overviewOnly ||
      overviewZonesLoading ||
      overviewZonesFramedRef.current
    ) {
      return;
    }
    const features = [...hazardCollection.features, ...overviewRecommendationZones.features];
    const polygons = features.flatMap(({ geometry }) => {
      if (geometry.type === "Polygon") return [geometry.coordinates];
      if (geometry.type === "MultiPolygon") return geometry.coordinates;
      return [];
    });
    if (polygons.length === 0) return;

    const summit: [number, number] = [region.center_lng, region.center_lat];
    const bounds = new LngLatBounds(summit, summit);
    for (const polygon of polygons) {
      for (const position of polygon[0] ?? []) bounds.extend(position);
    }
    overviewZonesFramedRef.current = true;
    map.fitBounds(bounds, { padding: 32, duration: 450, maxZoom: 13.5 });
  }, [hazardCollection, overviewOnly, overviewRecommendationZones, overviewZonesLoading, region, isHidden, layoutKey]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) return;
    if (navigationActive) {
      previousCameraRef.current ??= {
        regionId: region.region_id,
        camera: {
          center: map.getCenter(),
          zoom: map.getZoom(),
          bearing: map.getBearing(),
          pitch: map.getPitch(),
          padding: map.getPadding(),
        },
      };
    } else {
      const previous = previousCameraRef.current;
      previousCameraRef.current = null;
      if (previous?.regionId === region.region_id) {
        map.resize();
        map.jumpTo(previous.camera);
      }
    }
  }, [navigationActive, region.region_id]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map || followGps || !activeRoute || activeRoute.geometry.coordinates.length < 2) {
      return;
    }
    const coords = activeRoute.geometry.coordinates;
    const bounds = new LngLatBounds(
      [coords[0][0], coords[0][1]],
      [coords[0][0], coords[0][1]],
    );
    for (const pt of coords) {
      bounds.extend([pt[0], pt[1]]);
    }
    map.resize();
    const height = map.getContainer().clientHeight;
    map.fitBounds(bounds, {
      absolutePadding: true,
      padding: navigationActive
        ? { top: Math.min(190, height * 0.28), bottom: Math.min(118, height * 0.22), left: 24, right: 56 }
        : { top: 64, bottom: 52, left: 24, right: 56 },
      duration: 400,
      maxZoom: 14,
    });
  }, [activeRoute, navigationActive, followGps]);

  const userLat = userLocation?.lat;
  const userLng = userLocation?.lng;
  useEffect(() => {
    const map = mapRef.current;
    if (!map || !centerOnFirstLocation || centeredOnFirstLocationRef.current ||
      userLat === undefined || userLng === undefined) return;
    centeredOnFirstLocationRef.current = true;
    map.easeTo({ center: [userLng, userLat], zoom: Math.max(12.6, map.getZoom()), duration: 350 });
  }, [centerOnFirstLocation, userLat, userLng]);

  useEffect(() => {
    const map = mapRef.current;
    const wasFollowing = wasFollowingGpsRef.current;
    wasFollowingGpsRef.current = followGps;
    if (!map || !followGps || userLat === undefined || userLng === undefined) return;
    map.easeTo({
      center: [userLng, userLat],
      zoom: wasFollowing ? undefined : Math.max(15, map.getZoom()),
      duration: 350,
    });
  }, [followGps, userLat, userLng]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    const canvas = map.getCanvas();
    canvas.style.cursor = isReportPinMode || manualLocationPicking ? "crosshair" : "";
  }, [isReportPinMode, manualLocationPicking]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    summitMarkerRef.current?.remove();
    if (overviewOnly && !summitName) return;

    const el = document.createElement("div");
    el.className = "pointer-events-none select-none";
    const statusChip = volcanoSummary?.vona_color
      ? `${volcanoSummary.status_label} · VONA ${volcanoSummary.vona_color}`
      : volcanoSummary?.status_label ?? "Puncak Gunung Api";
    const volcanoTitle = summitName || (volcanoSummary?.name
      ? `G. ${volcanoSummary.name.replace(/^G\.\s*/i, "")}`
      : region.region_id === "semeru"
        ? "G. Semeru"
        : region.region_id === "merapi" ? "G. Merapi" : region.name);

    el.innerHTML = `
      <div style="display:flex;flex-direction:column;align-items:center;gap:3px;">
        <div style="background:#8B1818;color:#FFFFFF;border:2px solid #FFFFFF;border-radius:4px;padding:3px 7px;font-size:11px;font-weight:800;line-height:1.2;white-space:nowrap;box-shadow:0 2px 6px rgba(0,0,0,0.35);">
          ${escapeHtml(volcanoTitle)} · ${escapeHtml(statusChip)}
        </div>
        <svg width="26" height="22" viewBox="0 0 26 22" aria-hidden="true">
          <polygon points="13,1 25,21 1,21" fill="#DC2626" stroke="#FFFFFF" stroke-width="2" />
          <polygon points="10,7 16,7 13,2" fill="#FEF3C7" />
        </svg>
      </div>
    `;

    summitMarkerRef.current = new Marker({ element: el, anchor: "bottom" })
      .setLngLat([region.center_lng, region.center_lat])
      .addTo(map);
  }, [region, summitName, volcanoSummary, overviewOnly]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    userMarkerRef.current?.remove();
    userMarkerRef.current = null;
    if (!userLocation) return;

    const el = document.createElement("div");
    el.className = "pointer-events-none select-none";
    el.innerHTML = `
      <div style="display:flex;flex-direction:column;align-items:center;gap:2px;">
        <div style="background:#141413;color:#F5F3EE;border:1.5px solid #FFFFFF;border-radius:4px;padding:2px 6px;font-size:10px;font-weight:700;white-space:nowrap;box-shadow:0 2px 5px rgba(0,0,0,0.3);">
          Posisi Anda · ${escapeHtml(userLocation.label)}
        </div>
        <div style="width:18px;height:18px;border-radius:9999px;background:#1D4ED8;border:3px solid #FFFFFF;box-shadow:0 0 0 2px #141413;"></div>
      </div>
    `;

    userMarkerRef.current = new Marker({ element: el, anchor: "bottom" })
      .setLngLat([userLocation.lng, userLocation.lat])
      .addTo(map);
  }, [userLocation]);

  useEffect(() => {
    const map = mapRef.current;
    const destination = activeRoute?.destination;
    if (!map || !destination) return;
    const label = document.createElement("span");
    label.textContent = destination.name;
    label.className = "pointer-events-none whitespace-nowrap rounded border border-white bg-[#14532D] px-2 py-1 text-xs font-bold text-white";
    const marker = new Marker({ element: label, anchor: "bottom" })
      .setLngLat([destination.lng, destination.lat])
      .addTo(map);
    return () => { marker.remove(); };
  }, [activeRoute?.destination]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    for (const marker of volunteerMarkersRef.current) {
      marker.remove();
    }
    volunteerMarkersRef.current = [];

    if (!layerVisibility.volunteerReports) {
      return;
    }

    const created: Marker[] = [];
    for (const report of volunteerMarkers) {
      const el = document.createElement("div");
      el.className = "pointer-events-none select-none";
      el.title = `${report.categoryLabel}${report.note ? `: ${report.note}` : ""}`;
      el.innerHTML = `
        <div style="display:flex;flex-direction:column;align-items:center;gap:2px;">
          <svg width="24" height="22" viewBox="0 0 24 22" aria-hidden="true">
            <polygon points="12,1 23,21 1,21" fill="#FACC15" stroke="#141413" stroke-width="2.2" />
            <rect x="11" y="7" width="2" height="7" fill="#141413" />
            <rect x="11" y="16" width="2" height="2.2" fill="#141413" />
          </svg>
        </div>
      `;
      const marker = new Marker({ element: el, anchor: "bottom" })
        .setLngLat([report.lng, report.lat])
        .addTo(map);
      created.push(marker);
    }
    volunteerMarkersRef.current = created;
  }, [volunteerMarkers, layerVisibility.volunteerReports]);

  const pickedCoordinate = manualLocationPicking ? manualLocationPin : isReportPinMode ? reportPin : null;
  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    pickedCoordinateMarkerRef.current?.remove();
    pickedCoordinateMarkerRef.current = null;

    if (!pickedCoordinate) {
      return;
    }

    const el = document.createElement("div");
    el.className = "pointer-events-none select-none";
    el.innerHTML = `
      <div style="display:flex;flex-direction:column;align-items:center;gap:2px;">
        <div style="background:#FACC15;color:#141413;border:2px solid #141413;border-radius:4px;padding:2px 6px;font-size:10px;font-weight:800;white-space:nowrap;">
          ${manualLocationPicking ? "Pratinjau Titik Awal" : escapeHtml(reportPinLabel)}
        </div>
        <div style="width:16px;height:16px;background:#FACC15;border:3px solid #141413;transform:rotate(45deg);"></div>
      </div>
    `;
    pickedCoordinateMarkerRef.current = new Marker({ element: el, anchor: "bottom" })
      .setLngLat([pickedCoordinate.lng, pickedCoordinate.lat])
      .addTo(map);
  }, [manualLocationPicking, pickedCoordinate, reportPinLabel]);

  const handleRecenterUser = () => {
    const map = mapRef.current;
    if (!map || !userLocation) {
      return;
    }
    map.flyTo({
      center: [userLocation.lng, userLocation.lat],
      zoom: 12.6,
      duration: 350,
    });
  };

  const handlePickMapCenter = () => {
    const center = mapRef.current?.getCenter().wrap();
    if (center) onPickManualLocation?.(center.lat, center.lng);
  };

  const toggleLayer = (key: keyof MapLayerVisibility) => {
    setLayerVisibility((prev) => ({
      ...prev,
      [key]: !prev[key],
    }));
  };

  return (
    <div className="relative flex-1 min-h-0 min-w-0 w-full h-full bg-[var(--bg-canvas)] overflow-hidden">
      <div
        ref={containerRef}
        role="region"
        className="w-full h-full"
        aria-label={overviewOnly ? "Peta lokasi dan zona bahaya gunung api" : "Peta interaktif situasi bahaya dan jalur evakuasi"}
      />

      {webglError && (
        <div
          role="alert"
          className="absolute inset-4 z-20 flex flex-col items-center justify-center rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-6 text-center shadow-md"
        >
          <p className="text-base font-bold text-[var(--ink-primary)]">
            Kanvas Peta WebGL Tidak Tersedia
          </p>
          <p className="mt-2 max-w-md text-sm text-[var(--ink-secondary)]">
            {webglError}. {overviewOnly ? "Koordinat gunung tetap dapat dilihat di panel informasi."
              : "Jika lokasi dan graf jalan tersedia, buka panel navigasi untuk melihat rute dan petunjuk belokan."}
          </p>
        </div>
      )}

      {isReportPinMode && (
        <div className="pointer-events-none absolute top-3 left-3 z-10 w-fit max-w-[calc(100%-13.5rem)] sm:max-w-[calc(100%-22rem)] rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--caution-bg)] px-3 py-2 text-xs font-extrabold leading-snug text-[var(--caution)] shadow-sm">
          Klik titik di peta untuk memindahkan pin hambatan jalan (radius blokir 100 m)
        </div>
      )}

      {isOffline && !pmtilesUrl && !webglError && (
        <div
          className={`pointer-events-none absolute left-3 z-10 w-fit max-w-[calc(100%-1.5rem)] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 py-1 text-xs font-semibold text-[var(--ink-secondary)] shadow-sm ${
            navigationActive
              ? "bottom-28"
              : isReportPinMode
                ? "bottom-10 sm:bottom-auto sm:top-16"
                : "bottom-10 sm:bottom-auto sm:top-3 sm:max-w-[calc(100%-22rem)]"
          }`}
        >
          {overviewOnly ? "Peta dasar wilayah ini memerlukan internet."
            : "Mode Latar Offline Ringan · Unduh Paket PMTiles untuk peta dasar lengkap"}
        </div>
      )}

      {manualLocationPicking && !webglError && (
        <>
          <span
            aria-hidden="true"
            className="pointer-events-none absolute left-1/2 top-1/2 z-10 -translate-x-1/2 -translate-y-1/2 rounded-full bg-[var(--bg-surface)] text-[var(--ink-primary)] shadow-sm"
          >
            <GpsTargetIcon size={24} />
          </span>
          <button
            type="button"
            onClick={handlePickMapCenter}
            className="absolute bottom-9 left-1/2 z-10 min-h-[44px] -translate-x-1/2 whitespace-nowrap rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--cta-primary)] px-3.5 text-xs font-extrabold text-[var(--cta-ink)] shadow-[0_2px_0_var(--border-strong)]"
          >
            Pilih Tengah Peta
          </button>
        </>
      )}

      {(!overviewOnly || Boolean(userLocation) || Boolean(onToggleFullscreen) || Boolean(onCloseMap) || Boolean(onToggleMobileInfo)) && (
        <div
          className={`absolute right-3 flex flex-col items-end gap-2 ${
            navigationActive || isFullscreen
              ? "top-[max(0.75rem,env(safe-area-inset-top))] z-40"
              : "top-3 z-10"
          }`}
        >
          <div className="flex flex-wrap items-center justify-end gap-1.5 sm:gap-2">
            {onToggleMobileInfo && !navigationActive && (
              <button
                type="button"
                onClick={onToggleMobileInfo}
                aria-expanded={Boolean(mobileInfoOpen)}
                aria-label={mobileInfoOpen ? "Sembunyikan info situasi" : "Tampilkan info situasi"}
                title="Info Situasi & Rute"
                className={`inline-flex sm:hidden min-h-[44px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] px-3 text-xs font-extrabold shadow-[0_2px_0_var(--border-strong)] ${
                  mobileInfoOpen
                    ? "bg-[var(--cta-primary)] text-[var(--cta-ink)]"
                    : "bg-[var(--bg-surface)] text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)]"
                }`}
              >
                <InfoCircleIcon size={17} />
                <span>Info</span>
              </button>
            )}

            {(!overviewOnly || Boolean(userLocation)) && (
              <button
                type="button"
                onClick={handleRecenterUser}
                disabled={!userLocation}
                aria-label="Pusatkan peta ke posisi Anda"
                title="Pusatkan ke Lokasi Anda"
                className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 text-[var(--ink-primary)] shadow-[0_2px_0_var(--border-strong)] disabled:opacity-60"
              >
                <GpsTargetIcon size={18} />
              </button>
            )}

            {!overviewOnly && (
              <button
                type="button"
                onClick={() => setLayerMenuOpen((prev) => !prev)}
                aria-expanded={layerMenuOpen}
                aria-controls="map-layers-popover"
                className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--ink-primary)] shadow-[0_2px_0_var(--border-strong)]"
              >
                <LayersIcon size={16} />
                <span className={navigationActive ? "sr-only sm:not-sr-only" : "hidden sm:inline"}>
                  Layer Peta
                </span>
              </button>
            )}

            {onToggleFullscreen && (
              <button
                type="button"
                onClick={onToggleFullscreen}
                aria-pressed={isFullscreen}
                aria-label={isFullscreen ? "Keluar dari peta layar penuh" : "Buka peta layar penuh"}
                title={isFullscreen ? "Keluar Layar Penuh (Esc)" : "Peta Layar Penuh"}
                className="inline-flex min-h-[44px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--ink-primary)] shadow-[0_2px_0_var(--border-strong)] hover:bg-[var(--bg-elevated)]"
              >
                {isFullscreen ? <ExitFullscreenIcon size={18} /> : <FullscreenIcon size={18} />}
                <span className={isFullscreen ? "inline" : "hidden sm:inline"}>
                  {isFullscreen ? "Keluar Penuh" : "Layar Penuh"}
                </span>
              </button>
            )}

            {onCloseMap && !navigationActive && (
              <button
                type="button"
                onClick={onCloseMap}
                aria-label="Tutup tampilan peta"
                title="Tutup Peta"
                className="inline-flex lg:hidden min-h-[44px] items-center gap-1.5 rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-extrabold text-[var(--ink-primary)] shadow-[0_2px_0_var(--border-strong)] hover:bg-[var(--bg-elevated)]"
              >
                <CloseIcon size={18} />
                <span className="hidden sm:inline">Tutup Peta</span>
              </button>
            )}
          </div>

          {!overviewOnly && layerMenuOpen && (
          <section
            id="map-layers-popover"
            aria-label="Pengaturan Layer dan Legenda Peta"
            className="w-72 max-w-[calc(100vw-24px)] rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-elevated)] p-3 shadow-lg"
          >
            <div className="mb-2 flex items-center justify-between border-b border-[var(--border-subtle)] pb-2">
              <span className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
                Layer & Legenda Peta
              </span>
              <button
                type="button"
                onClick={() => setLayerMenuOpen(false)}
                aria-label="Tutup panel layer peta"
                className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-[4px] border border-[var(--border-subtle)] text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)]"
              >
                <CloseIcon size={16} />
              </button>
            </div>

            <div className="space-y-1 text-xs text-[var(--ink-primary)]">
              <label className="flex min-h-[44px] items-center justify-between gap-2">
                <span className="flex items-center gap-2 font-semibold">
                  <span
                    aria-hidden="true"
                    className="inline-block h-3.5 w-5 border-2 border-[#DC2626] bg-[#DC2626]/25"
                  />
                  Bahaya Resmi (HARD_BLOCK)
                </span>
                <input
                  type="checkbox"
                  checked={layerVisibility.officialHazards}
                  onChange={() => toggleLayer("officialHazards")}
                  className="h-4 w-4 accent-[var(--danger)]"
                />
              </label>

              <label className="flex min-h-[44px] items-center justify-between gap-2">
                <span className="flex items-center gap-2 font-semibold">
                  <span
                    aria-hidden="true"
                    className="inline-block h-3.5 w-5 border-2 border-dashed border-[#EA580C] bg-[#EA580C]/20"
                  />
                  Abu VONA (Penalti 5x)
                </span>
                <input
                  type="checkbox"
                  checked={layerVisibility.vonaAsh}
                  onChange={() => toggleLayer("vonaAsh")}
                  className="h-4 w-4 accent-[var(--caution)]"
                />
              </label>

              <label className="flex min-h-[44px] items-center justify-between gap-2">
                <span className="flex items-center gap-2 font-semibold">
                  <span
                    aria-hidden="true"
                    className="inline-block h-3.5 w-5 border-2 border-dashed border-[#141413] bg-[#FACC15]"
                  />
                  Laporan Relawan (100 m)
                </span>
                <input
                  type="checkbox"
                  checked={layerVisibility.volunteerReports}
                  onChange={() => toggleLayer("volunteerReports")}
                  className="h-4 w-4 accent-[var(--warn)]"
                />
              </label>

              <label
                className={`flex min-h-[44px] items-center justify-between gap-2 ${
                  isOffline ? "opacity-60" : ""
                }`}
              >
                <span className="flex flex-col">
                  <span className="font-semibold">WMS Zonasi PVMBG (Online)</span>
                  {isOffline && (
                    <span className="text-[10px] text-[var(--ink-secondary)]">
                      Dinonaktifkan otomatis saat offline
                    </span>
                  )}
                </span>
                <input
                  type="checkbox"
                  checked={layerVisibility.wmsPvmbg && !isOffline}
                  disabled={isOffline}
                  onChange={() => toggleLayer("wmsPvmbg")}
                  className="h-4 w-4"
                />
              </label>
            </div>

            <div className="mt-3 space-y-1.5 border-t border-[var(--border-subtle)] pt-2 text-[11px] text-[var(--ink-secondary)]">
              <div className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className="inline-block h-1.5 w-6 rounded-full bg-[#16A34A]"
                />
                <span>Jalur Evakuasi yang Dipilih</span>
              </div>
              <div className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className="inline-block h-0 w-6 border-t-[3px] border-dashed border-[#DC2626]"
                />
                <span>Rute Lama Terputus (Auto-Reroute)</span>
              </div>
              <div className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className="inline-block h-3 w-5 border-2 border-dashed border-[#CA8A04]"
                />
                <span>Info Relokasi (INFO_ONLY)</span>
              </div>
            </div>
          </section>
        )}
        </div>
      )}
    </div>
  );
}
