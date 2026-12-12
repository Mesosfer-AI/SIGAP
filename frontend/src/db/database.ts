import Dexie, { type Table } from "dexie";
import type {
  AppMetaRecord,
  HazardSnapshotRecord,
  OutboxReport,
  RegionPackManifest,
  RegionPackRecord,
  RoadGraphRecord,
  ShelterItem,
  UnifiedHazardSnapshot,
  VectorTileRecord,
} from "../types/models";

export class SigapDatabase extends Dexie {
  regionPacks!: Table<RegionPackRecord, string>;
  vectorTiles!: Table<VectorTileRecord, string>;
  roadGraphs!: Table<RoadGraphRecord, string>;
  hazardSnapshots!: Table<HazardSnapshotRecord, string>;
  shelters!: Table<ShelterItem, string>;
  volunteerReportsOutbox!: Table<OutboxReport, string>;
  appMeta!: Table<AppMetaRecord, string>;

  constructor() {
    super("sigap-rute-db");
    this.version(1).stores({
      regionPacks: "region_id",
      vectorTiles: "region_id",
      roadGraphs: "region_id",
      hazardSnapshots: "region_id, generated_at",
      shelters: "shelter_id, region_id",
      volunteerReportsOutbox: "local_id, region_id, sync_status",
      appMeta: "key",
    });
  }
}

export const db = new SigapDatabase();

export async function getMeta<T>(key: string): Promise<T | null> {
  const row = await db.appMeta.get(key);
  return row ? (row.value as T) : null;
}

export async function setMeta<T>(key: string, value: T): Promise<void> {
  await db.appMeta.put({
    key,
    value,
    updated_at: new Date().toISOString(),
  });
}

export interface OfflinePackStatus {
  regionId: string;
  installed: boolean;
  pack: RegionPackRecord | null;
  hasVectorTiles: boolean;
  vectorTilesBytes: number;
  hasRoadGraph: boolean;
  hasRegionRoadGraph: boolean;
  hasSnapshot: boolean;
  snapshotGeneratedAt: string | null;
}

export async function saveRegionPackOffline(
  manifest: RegionPackManifest,
  vectorTileBlob?: Blob | null,
): Promise<RegionPackRecord> {
  const now = new Date().toISOString();
  const graphBytes = new TextEncoder().encode(
    JSON.stringify(manifest.road_graph_sample),
  ).byteLength;
  const pmtilesBytes = vectorTileBlob ? vectorTileBlob.size : 0;

  const packRecord: RegionPackRecord = {
    region_id: manifest.region_id,
    version: manifest.version,
    generated_at: manifest.generated_at,
    bbox: manifest.bbox,
    pmtiles_url: manifest.pmtiles_url,
    pmtiles_available_locally: manifest.pmtiles_available_locally || Boolean(vectorTileBlob),
    pmtiles_bytes: pmtilesBytes,
    graph_bytes: graphBytes,
    shelters_count: 0,
    official_krb_zones: manifest.official_krb_zones,
    notes: manifest.notes,
    downloaded_at: now,
  };

  await db.transaction(
    "rw",
    [db.regionPacks, db.roadGraphs, db.shelters, db.vectorTiles],
    async () => {
      await db.regionPacks.put(packRecord);
      await db.roadGraphs.put({
        region_id: manifest.region_id,
        version: manifest.version,
        graph: manifest.road_graph_sample,
        graph_available_locally: manifest.graph_available_locally,
        saved_at: now,
      });

      await db.shelters.where("region_id").equals(manifest.region_id).delete();

      if (vectorTileBlob) {
        await db.vectorTiles.put({
          region_id: manifest.region_id,
          version: manifest.version,
          blob: vectorTileBlob,
          byte_length: vectorTileBlob.size,
          saved_at: now,
        });
      }
    },
  );

  return packRecord;
}

export async function deleteRegionPackOffline(regionId: string): Promise<void> {
  await db.transaction(
    "rw",
    [db.regionPacks, db.vectorTiles, db.roadGraphs, db.shelters, db.hazardSnapshots],
    async () => {
      await db.regionPacks.delete(regionId);
      await db.vectorTiles.delete(regionId);
      await db.roadGraphs.delete(regionId);
      await db.shelters.where("region_id").equals(regionId).delete();
      await db.hazardSnapshots.delete(regionId);
    },
  );
}

export async function getRegionPackStatus(regionId: string): Promise<OfflinePackStatus> {
  const [pack, tiles, graph, snapshot] = await Promise.all([
    db.regionPacks.get(regionId),
    db.vectorTiles.get(regionId),
    db.roadGraphs.get(regionId),
    db.hazardSnapshots.get(regionId),
  ]);

  return {
    regionId,
    installed: Boolean(pack && graph),
    pack: pack ?? null,
    hasVectorTiles: Boolean(tiles && tiles.byte_length > 0),
    vectorTilesBytes: tiles?.byte_length ?? 0,
    hasRoadGraph: Boolean(graph),
    hasRegionRoadGraph: graph?.graph.region_id === regionId && graph.graph_available_locally === true,
    hasSnapshot: Boolean(snapshot),
    snapshotGeneratedAt: snapshot?.generated_at ?? null,
  };
}

export async function getCachedSnapshot(
  regionId: string,
): Promise<UnifiedHazardSnapshot | null> {
  const record = await db.hazardSnapshots.get(regionId);
  return record?.snapshot.uses_reported_inputs
    ? { ...record.snapshot, delivery: "cached" }
    : null;
}

export async function saveSnapshotCache(snapshot: UnifiedHazardSnapshot): Promise<void> {
  await db.hazardSnapshots.put({
    region_id: snapshot.region_id,
    generated_at: snapshot.generated_at,
    snapshot,
    saved_at: new Date().toISOString(),
  });
}

export async function listOutboxForRegion(regionId: string): Promise<OutboxReport[]> {
  const rows = await db.volunteerReportsOutbox
    .where("region_id")
    .equals(regionId)
    .toArray();
  return rows.sort((a, b) => b.reported_at.localeCompare(a.reported_at));
}

export async function upsertOutboxReport(report: OutboxReport): Promise<void> {
  await db.volunteerReportsOutbox.put(report);
}
