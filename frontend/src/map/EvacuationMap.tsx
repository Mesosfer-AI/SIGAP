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
import { CloseIcon, GpsTargetIcon, LayersIcon } from "../components/Icons";
import type {
  CandidateShelterRoute,
  GeoJsonFeatureCollection,
  RegionDefinition,
  RoadGraph,
  ShelterItem,
  VolcanoSummary,
} from "../types/models";
import type { MergedVolunteerMarker } from "../utils/format";
import { buildBasemapStyle, type MapTheme } from "./basemapStyle";
import { ensurePmtilesProtocolRegistered } from "./pmtilesProtocol";

export interface MapLayerVisibility {
  officialHazards: boolean;
  vonaAsh: boolean;
  shelters: boolean;
  volunteerReports: boolean;
  wmsPvmbg: boolean;
}

export interface EvacuationMapProps {
  theme: MapTheme;
  region: RegionDefinition;
  pmtilesUrl: string | null;
  isOffline: boolean;
  navigationActive: boolean;
  followGps: boolean;
  volcanoSummary: VolcanoSummary | null;
  shelters: ShelterItem[];
  selectedShelterId: string | null;
  userLocation: { lat: number; lng: number; label: string };
  hazardCollection: GeoJsonFeatureCollection;
  poskoClosedLines: GeoJsonFeatureCollection;
  volunteerHazards: GeoJsonFeatureCollection;
  volunteerMarkers: MergedVolunteerMarker[];
  activeRoute: CandidateShelterRoute | null;
  previousBlockedRoute: CandidateShelterRoute | null;
  roadGraph: RoadGraph | null;
  isReportPinMode: boolean;
  reportPin: { lat: number; lng: number };
  onPickReportCoordinate: (lat: number, lng: number) => void;
  onSelectShelter: (shelter: ShelterItem) => void;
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

function buildRouteCollection(route: CandidateShelterRoute | null): GeoJsonFeatureCollection {
  if (!route || route.geometry.coordinates.length < 2) {
    return EMPTY_COLLECTION;
  }
  return {
    type: "FeatureCollection",
    features: [
      {
        type: "Feature",
        id: `route-${route.shelter.shelter_id}`,
        geometry: route.geometry,
        properties: {
          shelter_id: route.shelter.shelter_id,
          shelter_name: route.shelter.name,
        },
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
  pmtilesUrl,
  isOffline,
  navigationActive,
  followGps,
  volcanoSummary,
  shelters,
  selectedShelterId,
  userLocation,
  hazardCollection,
  poskoClosedLines,
  volunteerHazards,
  volunteerMarkers,
  activeRoute,
  previousBlockedRoute,
  roadGraph,
  isReportPinMode,
  reportPin,
  onPickReportCoordinate,
  onSelectShelter,
}: EvacuationMapProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const mapRef = useRef<MapLibreMap | null>(null);
  const previousCameraRef = useRef<{ regionId: string; camera: JumpToOptions } | null>(null);
  const wasFollowingGpsRef = useRef(false);
  const styleReadyRef = useRef(false);
  const styleSignatureRef = useRef<string>("");
  const lastRegionIdRef = useRef<string>("");
  const reportPinModeRef = useRef(isReportPinMode);
  const onPickReportRef = useRef(onPickReportCoordinate);
  const onSelectShelterRef = useRef(onSelectShelter);

  const summitMarkerRef = useRef<Marker | null>(null);
  const userMarkerRef = useRef<Marker | null>(null);
  const reportPinMarkerRef = useRef<Marker | null>(null);
  const shelterMarkersRef = useRef<Marker[]>([]);
  const volunteerMarkersRef = useRef<Marker[]>([]);

  const [webglError, setWebglError] = useState<string | null>(null);
  const [layerMenuOpen, setLayerMenuOpen] = useState(false);
  const [layerVisibility, setLayerVisibility] = useState<MapLayerVisibility>({
    officialHazards: true,
    vonaAsh: true,
    shelters: true,
    volunteerReports: true,
    wmsPvmbg: false,
  });

  reportPinModeRef.current = isReportPinMode;
  onPickReportRef.current = onPickReportCoordinate;
  onSelectShelterRef.current = onSelectShelter;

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
        if (reportPinModeRef.current) {
          onPickReportRef.current(event.lngLat.lat, event.lngLat.lng);
        }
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
        reportPinMarkerRef.current?.remove();
        for (const m of shelterMarkersRef.current) m.remove();
        for (const m of volunteerMarkersRef.current) m.remove();
        shelterMarkersRef.current = [];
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
    const map = mapRef.current;
    if (!map || lastRegionIdRef.current === region.region_id) {
      return;
    }
    lastRegionIdRef.current = region.region_id;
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
  }, [region]);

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

  useEffect(() => {
    const map = mapRef.current;
    const wasFollowing = wasFollowingGpsRef.current;
    wasFollowingGpsRef.current = followGps;
    if (!map || !followGps) return;
    map.easeTo({
      center: [userLocation.lng, userLocation.lat],
      zoom: wasFollowing ? undefined : Math.max(15, map.getZoom()),
      duration: 350,
    });
  }, [followGps, userLocation.lng, userLocation.lat]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    const canvas = map.getCanvas();
    canvas.style.cursor = isReportPinMode ? "crosshair" : "";
  }, [isReportPinMode]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    summitMarkerRef.current?.remove();

    const el = document.createElement("div");
    el.className = "pointer-events-none select-none";
    const statusChip = volcanoSummary?.vona_color
      ? `${volcanoSummary.status_label} · VONA ${volcanoSummary.vona_color}`
      : volcanoSummary?.status_label ?? "Puncak Gunung Api";
    const volcanoTitle = volcanoSummary?.name
      ? `G. ${volcanoSummary.name.replace(/^G\.\s*/i, "")}`
      : region.region_id === "semeru"
        ? "G. Semeru"
        : "G. Merapi";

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
  }, [region, volcanoSummary]);

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    userMarkerRef.current?.remove();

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
    if (!map) {
      return;
    }
    for (const marker of shelterMarkersRef.current) {
      marker.remove();
    }
    shelterMarkersRef.current = [];

    if (!layerVisibility.shelters) {
      return;
    }

    const created: Marker[] = [];
    for (const shelter of shelters) {
      const isSelected = shelter.shelter_id === selectedShelterId;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.setAttribute(
        "aria-label",
        `TES ${shelter.name}, kapasitas ${shelter.capacity} jiwa. Klik untuk arahkan evakuasi.`,
      );
      btn.title = `${shelter.name} (${shelter.capacity} jiwa)`;
      btn.style.cssText = [
        "display:inline-flex",
        "align-items:center",
        "gap:4px",
        "padding:3px 6px",
        "border-radius:4px",
        "font-size:11px",
        "font-weight:800",
        "cursor:pointer",
        "white-space:nowrap",
        "box-shadow:0 2px 5px rgba(0,0,0,0.3)",
        isSelected
          ? "background:#166534;color:#FFFFFF;border:2px solid #FFFFFF;transform:scale(1.08);"
          : "background:#14532D;color:#FFFFFF;border:1.5px solid #DCFCE7;",
      ].join(";");
      btn.innerHTML = `<span style="font-family:'IBM Plex Mono',monospace;">[H]</span><span>${escapeHtml(
        isSelected ? shelter.name : shelter.name.split(" ").slice(0, 2).join(" "),
      )}</span>`;

      btn.addEventListener("click", (event) => {
        event.stopPropagation();
        onSelectShelterRef.current(shelter);
      });

      const marker = new Marker({ element: btn, anchor: "center" })
        .setLngLat([shelter.lng, shelter.lat])
        .addTo(map);
      created.push(marker);
    }

    shelterMarkersRef.current = created;
  }, [shelters, selectedShelterId, layerVisibility.shelters]);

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

  useEffect(() => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    reportPinMarkerRef.current?.remove();
    reportPinMarkerRef.current = null;

    if (!isReportPinMode) {
      return;
    }

    const el = document.createElement("div");
    el.className = "pointer-events-none select-none";
    el.innerHTML = `
      <div style="display:flex;flex-direction:column;align-items:center;gap:2px;">
        <div style="background:#FACC15;color:#141413;border:2px solid #141413;border-radius:4px;padding:2px 6px;font-size:10px;font-weight:800;white-space:nowrap;">
          Pin Hambatan Relawan
        </div>
        <div style="width:16px;height:16px;background:#FACC15;border:3px solid #141413;transform:rotate(45deg);"></div>
      </div>
    `;
    reportPinMarkerRef.current = new Marker({ element: el, anchor: "bottom" })
      .setLngLat([reportPin.lng, reportPin.lat])
      .addTo(map);
  }, [isReportPinMode, reportPin]);

  const handleRecenterUser = () => {
    const map = mapRef.current;
    if (!map) {
      return;
    }
    map.flyTo({
      center: [userLocation.lng, userLocation.lat],
      zoom: 12.6,
      duration: 350,
    });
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
        aria-label="Peta interaktif situasi bahaya dan jalur evakuasi"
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
            {webglError}. Mesin routing offline, daftar TES, dan petunjuk belokan tetap
            berfungsi penuh melalui panel navigasi.
          </p>
        </div>
      )}

      {isReportPinMode && (
        <div className="pointer-events-none absolute top-16 left-3 right-3 z-10 max-w-[calc(100%-1.5rem)] rounded-[4px] border-2 border-[var(--border-strong)] bg-[var(--caution-bg)] px-3 py-1.5 text-xs font-bold text-[var(--caution)] shadow-sm">
          Klik titik di peta untuk memindahkan pin hambatan jalan (radius blokir 100 m)
        </div>
      )}

      {isOffline && !pmtilesUrl && !webglError && (
        <div
          className={`pointer-events-none absolute left-3 right-3 z-10 max-w-[calc(100%-1.5rem)] rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 py-1 text-xs font-semibold text-[var(--ink-secondary)] shadow-sm ${
            navigationActive ? "bottom-28" : isReportPinMode ? "top-28" : "top-16"
          }`}
        >
          Mode Latar Offline Ringan · Unduh Paket PMTiles untuk peta dasar lengkap
        </div>
      )}

      <div className={`absolute right-3 flex flex-col items-end gap-2 ${navigationActive ? "top-[max(0.75rem,env(safe-area-inset-top))] z-40" : "top-3 z-10"}`}>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={handleRecenterUser}
            aria-label="Pusatkan peta ke posisi Anda"
            className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-2.5 text-[var(--ink-primary)] shadow-sm hover:bg-[var(--bg-elevated)]"
          >
            <GpsTargetIcon size={18} />
          </button>

          <button
            type="button"
            onClick={() => setLayerMenuOpen((prev) => !prev)}
            aria-expanded={layerMenuOpen}
            aria-controls="map-layers-popover"
            className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-surface)] px-3 text-xs font-bold text-[var(--ink-primary)] shadow-sm hover:bg-[var(--bg-elevated)]"
          >
            <LayersIcon size={16} />
            <span className={navigationActive ? "sr-only sm:not-sr-only" : undefined}>Layer Peta</span>
          </button>
        </div>

        {layerMenuOpen && (
          <section
            id="map-layers-popover"
            aria-label="Pengaturan Layer dan Legenda Peta"
            className="w-72 max-w-[calc(100vw-24px)] rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--bg-surface)] p-3 shadow-lg"
          >
            <div className="mb-2 flex items-center justify-between border-b border-[var(--border-subtle)] pb-2">
              <span className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
                Layer & Legenda Peta
              </span>
              <button
                type="button"
                onClick={() => setLayerMenuOpen(false)}
                aria-label="Tutup panel layer peta"
                className="inline-flex min-h-[44px] min-w-[44px] items-center justify-center rounded-[4px] border border-[var(--border-subtle)] text-[var(--ink-primary)] hover:bg-[var(--bg-elevated)]"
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
                    className="inline-flex h-4 w-5 items-center justify-center rounded-[2px] bg-[#14532D] font-telemetry text-[9px] font-bold text-white"
                  >
                    H
                  </span>
                  Titik Evakuasi (TES)
                </span>
                <input
                  type="checkbox"
                  checked={layerVisibility.shelters}
                  onChange={() => toggleLayer("shelters")}
                  className="h-4 w-4 accent-[var(--safe)]"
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
                <span>Jalur Evakuasi Aktif Aman</span>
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
    </div>
  );
}
