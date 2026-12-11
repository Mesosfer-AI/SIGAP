export type TokenStatus =
  | { state: "missing_credentials" }
  | { state: "valid"; expires_at: string }
  | { state: "backoff"; retry_after_secs: number }
  | { state: "uninitialized" };

export interface StorageStatus {
  postgres_connected: boolean;
  redis_connected: boolean;
}

export interface HealthResponse {
  status: string;
  last_sync_at: string | null;
  token_status: TokenStatus;
  estimated_daily_quota_used: number;
  daily_quota_limit: number;
  cached_regions: string[];
  storage: StorageStatus;
}

export type HazardType =
  | "VOLCANO_EXCLUSION_RADIUS"
  | "VOLCANO_SECTOR_HAZARD"
  | "VONA_ASH_PLUME"
  | "GROUND_MOVEMENT"
  | "GROUND_MOVEMENT_RELOCATION_INFO"
  | "VOLUNTEER_VERIFIED_BLOCK";

export type RoutingAction = "HARD_BLOCK" | "SOFT_PENALTY" | "INFO_ONLY";

export interface VolcanoSummary {
  ga_code: string;
  smithsonian_id: number | null;
  name: string;
  status_level: number;
  status_label: string;
  vona_color: string | null;
  last_var_noticenumber: string | null;
  official_recommendations: string[];
}

export interface PressReleaseSummary {
  id: string;
  title: string;
  route: string;
  letter_number: string | null;
  date: string | null;
  volcano_code: string | null;
  volcano_name: string | null;
  detail_url: string | null;
  sanitized_summary: string | null;
}

export interface VisualCameraSummary {
  id: string;
  volcano_code: string;
  volcano_name: string;
  station: string;
  sensor: string;
  captured_at: string | null;
  status_label: string;
  image_url: string | null;
}

export interface AdvisoriesAndPress {
  press_releases: PressReleaseSummary[];
  visual_cameras: VisualCameraSummary[];
}

export type Position = [number, number];

export type GeoJsonGeometry =
  | { type: "Point"; coordinates: Position }
  | { type: "LineString"; coordinates: Position[] }
  | { type: "Polygon"; coordinates: Position[][] }
  | { type: "MultiPolygon"; coordinates: Position[][][] };

export interface HazardFeatureProperties {
  hazard_type?: HazardType | string;
  routing_action?: RoutingAction;
  penalty_multiplier?: number | null;
  severity?: string;
  title?: string;
  vona_color?: string;
  radius_km?: number;
  sector_label?: string;
  bearing_deg?: number;
  half_angle_deg?: number;
  ash_direction?: string;
  ash_height_above_summit_m?: number;
  ash_height_asl_m?: number;
  reach_km?: number;
  buffer_radius_m?: number;
  source_endpoint?: string;
  is_simulated?: boolean;
  [key: string]: unknown;
}

export interface GeoJsonFeature<
  G extends GeoJsonGeometry = GeoJsonGeometry,
  P extends Record<string, unknown> = HazardFeatureProperties,
> {
  type: "Feature";
  id?: string | number;
  geometry: G;
  properties: P;
}

export interface GeoJsonFeatureCollection<
  G extends GeoJsonGeometry = GeoJsonGeometry,
  P extends Record<string, unknown> = HazardFeatureProperties,
> {
  type: "FeatureCollection";
  features: GeoJsonFeature<G, P>[];
}

export interface OfficialKrbZones extends GeoJsonFeatureCollection {
  source: string;
  edition: number;
}

export interface UnifiedHazardSnapshot {
  snapshot_id: string;
  region_id: string;
  generated_at: string;
  source: string;
  volcano_summary: VolcanoSummary;
  hazard_polygons: GeoJsonFeatureCollection;
  advisories_and_press: AdvisoriesAndPress;
}

export interface VolcanoKrb {
  namobj: string | null;
  indga: number | null;
  remark: string | null;
}

export interface ProvisionalAdvisoryNotice {
  name: string | null;
  indga: number;
  remark: string;
  is_provisional: boolean;
  disclaimer_required: boolean;
  label_warning: string;
}

export interface GroundMovementZone {
  unsur: string | null;
  keterangan: string | null;
  wilayah: string | null;
  zona: string | null;
}

export interface LocationCheckResponse {
  lat: number;
  lng: number;
  provinsi: string | null;
  kab_kota: string | null;
  official_krb: VolcanoKrb | null;
  provisional_advisory: ProvisionalAdvisoryNotice | null;
  ground_movement: GroundMovementZone | null;
  earthquake: Record<string, unknown> | null;
  tsunami: Record<string, unknown> | null;
  offline_fallback?: boolean;
  offline_has_official_krb?: boolean;
  offline_matching_hazards?: string[];
  nearest_shelter?: {
    shelter_id: string;
    name: string;
    distance_m: number;
  } | null;
}

export interface RegionDefinition {
  region_id: string;
  name: string;
  volcano_code: string;
  smithsonian_id: number;
  center_lat: number;
  center_lng: number;
  bbox: [number, number, number, number];
  version: string;
  pmtiles_bytes: number;
  graph_bytes: number;
  shelters_count: number;
}

export interface VolcanoCatalogItem {
  code: string;
  name: string;
  province: string | null;
  regency: string | null;
  latitude: number | null;
  longitude: number | null;
  elevation_m: number | null;
  activity_level: number | null;
  has_vona: boolean;
  region_id: string | null;
}

export interface VolcanoCatalog {
  fetched_at: string | null;
  volcanoes: VolcanoCatalogItem[];
}

export interface ShelterItem {
  shelter_id: string;
  region_id: string;
  name: string;
  lat: number;
  lng: number;
  capacity: number;
  facilities: string[];
  krb_status: string;
  validated_safe: boolean;
}

export interface RoadNode {
  id: number;
  lat: number;
  lng: number;
  label?: string;
  shelter_id?: string | null;
}

export interface RoadEdge {
  id: string;
  from: number;
  to: number;
  bidirectional?: boolean;
  name: string;
  highway_type: string;
  length_m: number;
  speed_mps: number;
  coordinates: Position[];
}

export interface RoadGraph {
  region_id: string;
  version: string;
  max_speed_mps: number;
  nodes: RoadNode[];
  edges: RoadEdge[];
}

export interface RegionPackManifest {
  region_id: string;
  version: string;
  generated_at: string;
  bbox: [number, number, number, number];
  pmtiles_url: string;
  pmtiles_available_locally: boolean;
  shelters: ShelterItem[];
  road_graph_sample: RoadGraph;
  official_krb_zones?: OfficialKrbZones;
  notes: string;
}

export interface SimulationScenario {
  scenario_id: string;
  region_id: string;
  title: string;
  description: string;
  is_simulated: boolean;
  hazard_polygons: GeoJsonFeatureCollection;
}

export interface AreaItem {
  id: string;
  name: string;
}

export type ReportCategory =
  | "longsor"
  | "aliran_lahar"
  | "jembatan_putus"
  | "pohon_tumbang_abu_tebal";

export interface CreateReportRequest {
  local_id: string;
  region_id: string;
  lat: number;
  lng: number;
  category: ReportCategory;
  note: string;
  reported_at: string;
}

export interface CreateReportResponse {
  accepted: boolean;
  report_id: string;
  status: string;
}

export interface VolunteerReport {
  report_id: string;
  local_id: string;
  region_id: string;
  lat: number;
  lng: number;
  category: ReportCategory;
  note: string;
  status: string;
  source_badge: string;
  reported_at: string;
}

export type OutboxSyncStatus = "pending" | "synced" | "failed";

export interface OutboxReport extends CreateReportRequest {
  sync_status: OutboxSyncStatus;
  server_report_id?: string | null;
  server_status?: string | null;
  last_error?: string | null;
  updated_at: string;
}

export interface RegionPackRecord {
  region_id: string;
  version: string;
  generated_at: string;
  bbox: [number, number, number, number];
  pmtiles_url: string;
  pmtiles_available_locally: boolean;
  pmtiles_bytes: number;
  graph_bytes: number;
  shelters_count: number;
  official_krb_zones?: OfficialKrbZones;
  notes: string;
  downloaded_at: string;
}

export interface VectorTileRecord {
  region_id: string;
  version: string;
  blob: Blob;
  byte_length: number;
  saved_at: string;
}

export interface RoadGraphRecord {
  region_id: string;
  version: string;
  graph: RoadGraph;
  saved_at: string;
}

export interface HazardSnapshotRecord {
  region_id: string;
  generated_at: string;
  snapshot: UnifiedHazardSnapshot;
  saved_at: string;
}

export interface AppMetaRecord {
  key: string;
  value: unknown;
  updated_at: string;
}

export type TurnManeuver =
  | "depart"
  | "straight"
  | "slight_left"
  | "left"
  | "sharp_left"
  | "slight_right"
  | "right"
  | "sharp_right"
  | "u_turn"
  | "arrive";

export interface RouteStep {
  coordinateIndex: number;
  maneuver: TurnManeuver;
  instruction: string;
  roadName: string;
  distanceM: number;
  durationSec: number;
  location: Position;
  traversesSoftPenalty: boolean;
}

export interface CandidateShelterRoute {
  shelter: ShelterItem;
  targetNodeId: number;
  distanceM: number;
  etaSeconds: number;
  weightedCostSec: number;
  traversesSoftPenalty: boolean;
  escapedFromHazard: boolean;
  softPenaltyHazardTitles: string[];
  edgeIds: string[];
  nodeIds: number[];
  geometry: {
    type: "LineString";
    coordinates: Position[];
  };
  steps: RouteStep[];
}

export interface EvacuationPlanResponse {
  mode: "multi_target_dijkstra" | "single_target_astar" | "escape_from_hazard";
  startNodeId: number;
  startSnapDistanceM: number;
  selected: CandidateShelterRoute | null;
  candidates: CandidateShelterRoute[];
  excludedShelterIds: string[];
  escapedFromHazard: boolean;
  rerouteReason: string | null;
  blockedEdgesCount: number;
  penalizedEdgesCount: number;
  computeTimeMs: number;
}

export interface PilotPresetLocation {
  id: string;
  regionId: "merapi" | "semeru";
  label: string;
  description: string;
  lat: number;
  lng: number;
}

export const PILOT_PRESET_LOCATIONS: readonly PilotPresetLocation[] = [
  {
    id: "merapi-kaliurang-km15",
    regionId: "merapi",
    label: "Kaliurang KM 15",
    description: "Koridor selatan Merapi (Sleman)",
    lat: -7.605,
    lng: 110.426,
  },
  {
    id: "merapi-kinahrejo",
    regionId: "merapi",
    label: "Kinahrejo",
    description: "Lereng selatan dekat zona KRB III Merapi",
    lat: -7.591,
    lng: 110.448,
  },
  {
    id: "semeru-supiturang",
    regionId: "semeru",
    label: "Supiturang",
    description: "Koridor tenggara Semeru (Pronojiwo, Lumajang)",
    lat: -8.176,
    lng: 112.968,
  },
] as const;
