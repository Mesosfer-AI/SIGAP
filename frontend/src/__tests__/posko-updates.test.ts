import { expect, test } from "bun:test";
import { createPoskoVerifier, mergePoskoUpdates, poskoGraphId } from "../posko/updates";
import type { RoadGraph } from "../types/models";

function encode(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

test("A posko update is accepted only for its signed graph, known edge and validity window", async () => {
  const keys = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign", "verify"]);
  const publicKey = encode(new Uint8Array(await crypto.subtle.exportKey("spki", keys.publicKey)));
  const verify = await createPoskoVerifier(publicKey);
  const scope = { regionId: "merapi", graphId: "END68fUXQ-NydBPGRCVW6w", edgeIds: new Set(["mrp-e00002"]) };
  const now = 1796952700;
  const signedPart = `s1.${encode(new TextEncoder().encode(JSON.stringify([
    "merapi", scope.graphId, "mrp-e00002", 5, now - 1, now + 100, 1,
  ])))}`;
  const signature = encode(new Uint8Array(await crypto.subtle.sign(
    { name: "ECDSA", hash: "SHA-256" }, keys.privateKey, new TextEncoder().encode(signedPart),
  )));
  const token = `${signedPart}.${signature}`;
  const closure = await verify(token, scope, now);
  expect(closure.closed).toBe(true);
  await expect(verify(token, { ...scope, graphId: "dgH9kEmZcMbNUDF_PE4UcQ" }, now)).rejects.toThrow();
  await expect(verify(token, { ...scope, edgeIds: new Set() }, now)).rejects.toThrow();
  await expect(verify(token, scope, now + 100)).rejects.toThrow();
  await expect(verify(`${signedPart}.${signature[0] === "A" ? "B" : "A"}${signature.slice(1)}`, scope, now)).rejects.toThrow();

  const reopened = { ...closure, sequence: 6, closed: false };
  const merged = mergePoskoUpdates([], [closure, reopened, closure]);
  expect(merged.records).toEqual([reopened]);
  expect(mergePoskoUpdates(merged.records, [closure, reopened]).changed).toBe(0);
});

test("A regenerated edge cannot reuse the posko graph ID even if the pack version is unchanged", async () => {
  const graph: RoadGraph = {
    region_id: "merapi", version: "2026.12.1", max_speed_mps: 15,
    nodes: [{ id: 1, lat: -7.61, lng: 110.43 }, { id: 2, lat: -7.62, lng: 110.44 }],
    edges: [{ id: "mrp-e00002", from: 1, to: 2, coordinates: [[110.43, -7.61], [110.44, -7.62]], name: "Jalan Desa", highway_type: "local", length_m: 1000, speed_mps: 10 }],
  };
  const id = await poskoGraphId(graph);
  expect(id.length).toBe(22);
  expect(await poskoGraphId({ ...graph, edges: [{ ...graph.edges[0], coordinates: [[110.43, -7.61], [110.45, -7.62]] }] })).not.toBe(id);
});
