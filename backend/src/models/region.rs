use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::models::snapshot::RoutingAction;

/// Supported volcanic evacuation region metadata and offline pack sizing.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegionDefinition {
    pub region_id: String,
    pub name: String,
    pub volcano_code: String,
    pub smithsonian_id: i64,
    pub center_lat: f64,
    pub center_lng: f64,
    /// Bounding box in `[min_lng, min_lat, max_lng, max_lat]` order.
    #[schema(value_type = Vec<f64>, min_items = 4, max_items = 4)]
    pub bbox: [f64; 4],
    pub version: String,
    pub pmtiles_bytes: u64,
    pub graph_bytes: u64,
    pub shelters_count: usize,
}

/// Curated BPBD evacuation shelter within a volcanic region.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ShelterItem {
    pub shelter_id: String,
    pub region_id: String,
    pub name: String,
    pub lat: f64,
    pub lng: f64,
    pub capacity: u32,
    pub facilities: Vec<String>,
    pub krb_status: String,
    pub validated_safe: bool,
}

/// Offline region pack manifest containing shelters, map archive metadata, and sample road graph.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegionPackManifest {
    pub region_id: String,
    pub version: String,
    #[schema(value_type = String, format = DateTime)]
    pub generated_at: Timestamp,
    /// Bounding box in `[min_lng, min_lat, max_lng, max_lat]` order.
    #[schema(value_type = Vec<f64>, min_items = 4, max_items = 4)]
    pub bbox: [f64; 4],
    pub pmtiles_url: String,
    pub pmtiles_available_locally: bool,
    /// Whether the manifest uses a road graph loaded from disk.
    #[serde(default)]
    pub graph_available_locally: bool,
    pub shelters: Vec<ShelterItem>,
    /// Sample OSM road network graph JSON used for client-side evacuation routing.
    #[schema(value_type = Object)]
    pub road_graph_sample: serde_json::Value,
    /// PVMBG KRB zoning with edition and routing actions, available independently of live MAGMA feeds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub official_krb_zones: Option<serde_json::Value>,
    pub notes: String,
}

/// Simulated disaster drill scenario with synthetic hazard polygons.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SimulationScenario {
    pub scenario_id: String,
    pub region_id: String,
    pub title: String,
    pub description: String,
    pub is_simulated: bool,
    /// RFC 7946 GeoJSON FeatureCollection of simulated hazard polygons.
    #[schema(value_type = Object)]
    pub hazard_polygons: serde_json::Value,
}

/// One hazard polygon that affects a road edge (FR-03 blocking attribution).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BlockingHazard {
    pub hazard_id: String,
    pub hazard_type: String,
    pub routing_action: RoutingAction,
}

/// Road edge classification against the active hazard polygons (FR-03).
/// `routing_action` is `INFO_ONLY` when the edge is clear of all hazards.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EdgeBlock {
    pub edge_id: String,
    pub from: u64,
    pub to: u64,
    pub name: String,
    pub highway_type: String,
    pub length_m: f64,
    pub speed_mps: f64,
    pub routing_action: RoutingAction,
    pub penalty_multiplier: Option<f64>,
    pub blocking_hazards: Vec<BlockingHazard>,
}

/// Aggregate counts of edge blocking outcomes (FR-03).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EdgeBlockSummary {
    pub hard_blocked: usize,
    pub soft_penalized: usize,
    pub clear: usize,
}

/// FR-03 response mapping active hazard polygons onto the region road graph.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EdgeBlockResponse {
    pub region_id: String,
    pub snapshot_id: String,
    #[schema(value_type = String, format = DateTime)]
    pub generated_at: Timestamp,
    pub edges: Vec<EdgeBlock>,
    pub summary: EdgeBlockSummary,
}
