import type { StyleSpecification } from "maplibre-gl";

export type MapTheme = "light" | "dark";

interface BasemapPalette {
  background: string;
  earth: string;
  landcoverForest: string;
  landcoverOther: string;
  landusePark: string;
  landuseUrban: string;
  water: string;
  buildingsFill: string;
  buildingsOutline: string;
  roadCasing: string;
  roadHighway: string;
  roadMajor: string;
  roadMedium: string;
  roadMinor: string;
  roadPath: string;
  boundary: string;
}

const LIGHT_PALETTE: BasemapPalette = {
  background: "#F2E4D2",
  earth: "#F2E4D2",
  landcoverForest: "#C2D1B4",
  landcoverOther: "#E8D7C2",
  landusePark: "#BBD0AB",
  landuseUrban: "#E5D4BE",
  water: "#8EB8D6",
  buildingsFill: "#D6C3AC",
  buildingsOutline: "#A68F76",
  roadCasing: "#8C735B",
  roadHighway: "#D97706",
  roadMajor: "#E8A85A",
  roadMedium: "#FFF5E8",
  roadMinor: "#F8ECDC",
  roadPath: "#C4AF97",
  boundary: "#6B5744",
};

const DARK_PALETTE: BasemapPalette = {
  background: "#18181B",
  earth: "#1C1C20",
  landcoverForest: "#1F2B21",
  landcoverOther: "#212126",
  landusePark: "#202E23",
  landuseUrban: "#24242A",
  water: "#1B354A",
  buildingsFill: "#2B2B31",
  buildingsOutline: "#3E3E47",
  roadCasing: "#0D0D10",
  roadHighway: "#D97706",
  roadMajor: "#785A3A",
  roadMedium: "#4B4B54",
  roadMinor: "#36363D",
  roadPath: "#2C2C33",
  boundary: "#8B8B96",
};

export function buildBasemapStyle(
  theme: MapTheme,
  pmtilesUrl: string | null,
  isOffline: boolean,
): StyleSpecification {
  const p = theme === "dark" ? DARK_PALETTE : LIGHT_PALETTE;
  const background = {
    id: "background",
    type: "background" as const,
    paint: { "background-color": p.background },
  };
  const osmAttribution =
    '<a href="https://www.openstreetmap.org/copyright">© OpenStreetMap contributors</a>';

  if (!isOffline) {
    return {
      version: 8,
      name: `sigap-openstreetmap-${theme}`,
      sources: {
        openstreetmap: {
          type: "raster",
          tiles: ["https://tile.openstreetmap.org/{z}/{x}/{y}.png"],
          tileSize: 256,
          maxzoom: 19,
          attribution: osmAttribution,
        },
      },
      layers: [
        background,
        {
          id: "osm-basemap",
          type: "raster",
          source: "openstreetmap",
          paint: { "raster-brightness-max": theme === "dark" ? 0.68 : 1 },
        },
      ],
    };
  }

  if (!pmtilesUrl) {
    return {
      version: 8,
      name: `sigap-offline-fallback-${theme}`,
      sources: {},
      layers: [background],
    };
  }

  return {
    version: 8,
    name: `sigap-protomaps-${theme}`,
    sources: {
      protomaps: {
        type: "vector",
        url: pmtilesUrl,
        attribution: osmAttribution,
      },
    },
    layers: [
      background,
      {
        id: "pm-earth",
        type: "fill",
        source: "protomaps",
        "source-layer": "earth",
        paint: {
          "fill-color": p.earth,
        },
      },
      {
        id: "pm-landcover",
        type: "fill",
        source: "protomaps",
        "source-layer": "landcover",
        paint: {
          "fill-color": [
            "match",
            ["get", "kind"],
            ["forest", "wood", "scrub", "trees"],
            p.landcoverForest,
            p.landcoverOther,
          ],
          "fill-opacity": 0.75,
        },
      },
      {
        id: "pm-landuse",
        type: "fill",
        source: "protomaps",
        "source-layer": "landuse",
        paint: {
          "fill-color": [
            "match",
            ["get", "kind"],
            ["park", "forest", "nature_reserve", "farmland", "meadow"],
            p.landusePark,
            p.landuseUrban,
          ],
          "fill-opacity": 0.65,
        },
      },
      {
        id: "pm-water-fill",
        type: "fill",
        source: "protomaps",
        "source-layer": "water",
        filter: ["in", ["geometry-type"], ["literal", ["Polygon", "MultiPolygon"]]],
        paint: {
          "fill-color": p.water,
        },
      },
      {
        id: "pm-water-line",
        type: "line",
        source: "protomaps",
        "source-layer": "water",
        filter: ["in", ["geometry-type"], ["literal", ["LineString", "MultiLineString"]]],
        paint: {
          "line-color": p.water,
          "line-width": ["interpolate", ["linear"], ["zoom"], 9, 0.8, 14, 2.6],
        },
      },
      {
        id: "pm-buildings",
        type: "fill",
        source: "protomaps",
        "source-layer": "buildings",
        minzoom: 12,
        paint: {
          "fill-color": p.buildingsFill,
          "fill-outline-color": p.buildingsOutline,
          "fill-opacity": ["interpolate", ["linear"], ["zoom"], 12, 0.35, 15, 0.85],
        },
      },
      {
        id: "pm-roads-path",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        minzoom: 12,
        filter: ["in", ["get", "kind"], ["literal", ["path", "rail"]]],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadPath,
          "line-width": ["interpolate", ["linear"], ["zoom"], 12, 0.6, 15, 1.4],
          "line-dasharray": [2, 2],
        },
      },
      {
        id: "pm-roads-casing",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        filter: [
          "in",
          ["get", "kind"],
          ["literal", ["highway", "major_road", "medium_road", "minor_road"]],
        ],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadCasing,
          "line-width": [
            "interpolate",
            ["linear"],
            ["zoom"],
            9,
            ["match", ["get", "kind"], "highway", 2.2, "major_road", 1.8, 0.8],
            14,
            [
              "match",
              ["get", "kind"],
              "highway",
              7.5,
              "major_road",
              6.0,
              "medium_road",
              4.2,
              2.6,
            ],
          ],
        },
      },
      {
        id: "pm-roads-minor",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        minzoom: 11,
        filter: ["==", ["get", "kind"], "minor_road"],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadMinor,
          "line-width": ["interpolate", ["linear"], ["zoom"], 11, 0.6, 15, 2.2],
        },
      },
      {
        id: "pm-roads-medium",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        minzoom: 10,
        filter: ["==", ["get", "kind"], "medium_road"],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadMedium,
          "line-width": ["interpolate", ["linear"], ["zoom"], 10, 0.9, 15, 3.6],
        },
      },
      {
        id: "pm-roads-major",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        filter: ["==", ["get", "kind"], "major_road"],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadMajor,
          "line-width": ["interpolate", ["linear"], ["zoom"], 9, 1.2, 15, 5.0],
        },
      },
      {
        id: "pm-roads-highway",
        type: "line",
        source: "protomaps",
        "source-layer": "roads",
        filter: ["==", ["get", "kind"], "highway"],
        layout: {
          "line-cap": "round",
          "line-join": "round",
        },
        paint: {
          "line-color": p.roadHighway,
          "line-width": ["interpolate", ["linear"], ["zoom"], 8, 1.5, 15, 6.2],
        },
      },
      {
        id: "pm-boundaries",
        type: "line",
        source: "protomaps",
        "source-layer": "boundaries",
        paint: {
          "line-color": p.boundary,
          "line-width": 1.1,
          "line-dasharray": [4, 3],
          "line-opacity": 0.7,
        },
      },
    ],
  };
}
