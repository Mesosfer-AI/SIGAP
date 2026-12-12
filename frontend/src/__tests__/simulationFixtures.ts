import { circlePolygon, sectorWedgePolygon, pointBufferPolygon } from "../routing/geometry";
import type { SimulationScenario } from "../types/models";

export function getFallbackSimulations(regionId: string): SimulationScenario[] {
  const id = regionId.trim().toLowerCase() === "semeru" ? "semeru" : "merapi";
  const isMerapi = id === "merapi";
  const centerLat = isMerapi ? -7.542 : -8.108;
  const centerLng = isMerapi ? 110.446 : 112.92;
  const volcanoCode = isMerapi ? "MER" : "SMR";

  const sectorBearing = isMerapi ? 210.0 : 135.0;
  const sectorHalfAngle = isMerapi ? 25.0 : 20.0;
  const sectorRadiusKm = isMerapi ? 8.0 : 15.0;
  const sectorLabel = isMerapi
    ? "Selatan-Barat Daya (Kali Boyong - Bebeng)"
    : "Tenggara (Besuk Kobokan)";

  const ashBearing = isMerapi ? 180.0 : 150.0;
  const ashRadiusKm = isMerapi ? 16.0 : 18.0;
  const ashDir = isMerapi ? "south" : "south-southeast";
  const ashSummitM = isMerapi ? 2000.0 : 2500.0;
  const ashAslM = isMerapi ? 4930.0 : 6176.0;

  const bridgeLat = isMerapi ? -7.624 : -8.21;
  const bridgeLng = isMerapi ? 110.427 : 113.005;
  const bridgeName = isMerapi
    ? "Jembatan Kali Kuning (Jl. Kaliurang KM 18)"
    : "Jembatan Gladak Perak (Jalur Lintas Selatan)";

  return [
    {
      scenario_id: `${id}-eruption-lv4`,
      region_id: id,
      title: "Erupsi Level IV & Perluasan Aliran Lahar",
      description: `Menyimulasikan kenaikan status ke Level IV (Awas) dengan perluasan radius eksklusi puncak 5 km dan koridor lahar sektor ${sectorLabel}.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-eruption-radius-5km`,
            geometry: circlePolygon(centerLat, centerLng, 5.0, 32),
            properties: {
              hazard_type: "VOLCANO_EXCLUSION_RADIUS",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Level IV: Radius Eksklusi 5 km (${volcanoCode})`,
              radius_km: 5.0,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
          {
            type: "Feature",
            id: `sim-${id}-eruption-lahar-sector`,
            geometry: sectorWedgePolygon(
              centerLat,
              centerLng,
              sectorBearing,
              sectorHalfAngle,
              sectorRadiusKm,
              16,
            ),
            properties: {
              hazard_type: "VOLCANO_SECTOR_HAZARD",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Aliran Lahar & Awan Panas Sektor ${sectorLabel}`,
              sector_label: sectorLabel,
              bearing_deg: sectorBearing,
              half_angle_deg: sectorHalfAngle,
              radius_km: sectorRadiusKm,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
    {
      scenario_id: `${id}-vona-red-shift`,
      region_id: id,
      title: "Pergeseran Sebaran Abu Vulkanik VONA RED",
      description: `Menyimulasikan kolom abu VONA RED mengarah ke ${ashDir} melintasi koridor evakuasi utama dengan penalti rute 5x.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-vona-red-plume`,
            geometry: sectorWedgePolygon(
              centerLat,
              centerLng,
              ashBearing,
              30.0,
              ashRadiusKm,
              16,
            ),
            properties: {
              hazard_type: "VONA_ASH_PLUME",
              routing_action: "SOFT_PENALTY",
              penalty_multiplier: 5.0,
              severity: "HIGH",
              vona_color: "RED",
              title: `Simulasi VONA RED: Sebaran Abu Vulkanik ke Arah ${ashDir}`,
              ash_direction: ashDir,
              ash_height_above_summit_m: ashSummitM,
              ash_height_asl_m: ashAslM,
              bearing_deg: ashBearing,
              reach_km: ashRadiusKm,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
    {
      scenario_id: `${id}-bridge-landslide`,
      region_id: id,
      title: `Longsor Memutus ${bridgeName}`,
      description: `Menyimulasikan longsor aktif beradius 400 m yang memblokir total akses ${bridgeName} dan memicu pengalihan jalur otomatis.`,
      is_simulated: true,
      hazard_polygons: {
        type: "FeatureCollection",
        features: [
          {
            type: "Feature",
            id: `sim-${id}-bridge-landslide-400m`,
            geometry: pointBufferPolygon(bridgeLat, bridgeLng, 400.0, 24),
            properties: {
              hazard_type: "GROUND_MOVEMENT",
              routing_action: "HARD_BLOCK",
              penalty_multiplier: null,
              severity: "CRITICAL",
              title: `Simulasi Longsor Memutus ${bridgeName}`,
              buffer_radius_m: 400.0,
              source_endpoint: "simulation",
              is_simulated: true,
            },
          },
        ],
      },
    },
  ];
}
