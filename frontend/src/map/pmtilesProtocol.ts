import {
  addProtocol,
  setWorkerUrl,
  type AddProtocolResponseData,
  type GetResourceResponse,
  type RequestParameters,
} from "maplibre-gl";
import maplibreWorkerUrl from "maplibre-gl/dist/maplibre-gl-worker.mjs?url";
import { FileSource, PMTiles, Protocol } from "pmtiles";

let singletonProtocol: Protocol | null = null;
let protocolRegistered = false;

export function ensurePmtilesProtocolRegistered(): Protocol {
  if (!singletonProtocol) {
    singletonProtocol = new Protocol();
  }
  if (!protocolRegistered) {
    setWorkerUrl(maplibreWorkerUrl);
    const protocol = singletonProtocol;
    addProtocol(
      "pmtiles",
      (params: RequestParameters, abortController: AbortController) =>
        protocol.tile(params, abortController) as Promise<
          GetResourceResponse<AddProtocolResponseData>
        >,
    );
    protocolRegistered = true;
  }
  return singletonProtocol;
}

export function registerOfflinePmtilesBlob(regionId: string, blob: Blob): string {
  const protocol = ensurePmtilesProtocolRegistered();
  const archiveKey = `${regionId}.pmtiles`;
  const file = new File([blob], archiveKey, {
    type: "application/vnd.pmtiles",
  });
  const archive = new PMTiles(new FileSource(file));
  protocol.add(archive);
  return `pmtiles://${archiveKey}`;
}

export function unregisterOfflinePmtilesBlob(regionId: string): void {
  if (!singletonProtocol) {
    return;
  }
  singletonProtocol.tiles.delete(`${regionId}.pmtiles`);
}

export function getPmtilesSourceUrl(
  regionId: string,
  hasOfflineBlob: boolean,
  isOffline: boolean,
): string | null {
  if (hasOfflineBlob) {
    return `pmtiles://${regionId}.pmtiles`;
  }
  if (!isOffline) {
    const origin =
      typeof window !== "undefined" && window.location?.origin
        ? window.location.origin
        : "";
    return `pmtiles://${origin}/packs/${encodeURIComponent(regionId)}.pmtiles`;
  }
  return null;
}
