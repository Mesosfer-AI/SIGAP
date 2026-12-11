import type { RoadGraph } from "../types/models";

const MAX_TOKEN_LENGTH = 220;
const MAX_VALIDITY_SECONDS = 7 * 86400;
const CLOCK_SKEW_SECONDS = 60;
const BASE64URL = /^[A-Za-z0-9_-]+$/;
const EDGE_ID = /^[A-Za-z0-9_.:/-]{1,48}$/;
const GRAPH_ID = /^[A-Za-z0-9_-]{22}$/;
const encoder = new TextEncoder();

export interface PoskoUpdate {
  edgeId: string;
  sequence: number;
  issuedAt: number;
  expiresAt: number;
  closed: boolean;
}

export interface PoskoGraphScope {
  regionId: string;
  graphId: string;
  edgeIds: ReadonlySet<string>;
}

function encodeBase64url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

function decodeBase64url(value: string): Uint8Array<ArrayBuffer> {
  if (!BASE64URL.test(value)) throw new Error("Data posko tidak valid.");
  const bytes = Uint8Array.from(atob(value.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
  if (encodeBase64url(bytes) !== value) throw new Error("Data posko tidak valid.");
  return bytes;
}

export async function poskoGraphId(graph: RoadGraph): Promise<string> {
  // Keep this ordered representation in sync with the operator's graph-id command.
  const topology = [
    graph.region_id,
    graph.version,
    graph.nodes.map((node) => [node.id, node.lat, node.lng]),
    graph.edges.map((edge) => [edge.id, edge.from, edge.to, edge.coordinates ?? []]),
  ];
  const digest = await crypto.subtle.digest("SHA-256", encoder.encode(JSON.stringify(topology)));
  return encodeBase64url(new Uint8Array(digest, 0, 16));
}

export async function createPoskoVerifier(publicKey: string) {
  if (!globalThis.crypto?.subtle) throw new Error("Buka SIGAP-Rute lewat HTTPS untuk memverifikasi pembaruan posko.");
  let key: CryptoKey;
  try {
    key = await crypto.subtle.importKey(
      "spki", decodeBase64url(publicKey), { name: "ECDSA", namedCurve: "P-256" }, false, ["verify"],
    );
  } catch {
    throw new Error("Kunci publik posko belum tersedia atau tidak valid.");
  }

  return async (
    input: string,
    scope: PoskoGraphScope,
    now = Math.floor(Date.now() / 1000),
  ): Promise<PoskoUpdate> => {
    const token = input.trim();
    const [format, payload, signature, extra] = token.split(".");
    if (token.length > MAX_TOKEN_LENGTH || extra !== undefined || format !== "s1" || !payload || !signature) {
      throw new Error("Format pembaruan posko tidak valid.");
    }

    const signatureBytes = decodeBase64url(signature);
    if (signatureBytes.length !== 64 || !await crypto.subtle.verify(
      { name: "ECDSA", hash: "SHA-256" }, key, signatureBytes, encoder.encode(`s1.${payload}`),
    )) {
      throw new Error("Tanda tangan pembaruan posko tidak valid.");
    }

    let data: unknown;
    try {
      data = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(decodeBase64url(payload)));
    } catch {
      throw new Error("Isi pembaruan posko tidak valid.");
    }
    if (!Array.isArray(data) || data.length !== 7) throw new Error("Isi pembaruan posko tidak valid.");
    const [regionId, graphId, edgeId, sequence, issuedAt, expiresAt, closed] = data;
    if ((regionId !== "merapi" && regionId !== "semeru") ||
        typeof graphId !== "string" || !GRAPH_ID.test(graphId) ||
        typeof edgeId !== "string" || !EDGE_ID.test(edgeId) ||
        !Number.isSafeInteger(sequence) || sequence <= 0 ||
        !Number.isSafeInteger(issuedAt) || issuedAt <= 0 ||
        !Number.isSafeInteger(expiresAt) || expiresAt <= issuedAt ||
        expiresAt - issuedAt > MAX_VALIDITY_SECONDS || (closed !== 0 && closed !== 1)) {
      throw new Error("Isi pembaruan posko tidak valid.");
    }
    if (regionId !== scope.regionId || graphId !== scope.graphId || !scope.edgeIds.has(edgeId)) {
      throw new Error("Pembaruan ini untuk wilayah atau versi graf yang berbeda.");
    }
    if (issuedAt > now + CLOCK_SKEW_SECONDS || expiresAt <= now) {
      throw new Error("Masa berlaku pembaruan posko tidak sesuai dengan waktu perangkat.");
    }
    return { edgeId, sequence, issuedAt, expiresAt, closed: closed === 1 };
  };
}

export function mergePoskoUpdates(current: readonly PoskoUpdate[], updates: readonly PoskoUpdate[]) {
  const byEdge = new Map(current.map((update) => [update.edgeId, update]));
  const changed = new Set<string>();
  for (const update of updates) {
    if ((byEdge.get(update.edgeId)?.sequence ?? 0) >= update.sequence) continue;
    byEdge.set(update.edgeId, update);
    changed.add(update.edgeId);
  }
  return { records: [...byEdge.values()], changed: changed.size };
}
