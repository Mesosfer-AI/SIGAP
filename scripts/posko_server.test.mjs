import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, verify } from "node:crypto";
import { appendFile, mkdtemp, unlink, rmdir, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { once } from "node:events";
import { test } from "node:test";

const script = fileURLToPath(new URL("./posko_server.mjs", import.meta.url));

function run(...args) {
  return spawnSync(process.execPath, [script, ...args], { encoding: "utf8" });
}

test("operator signs a closure and reopening for one graph and the local feed serves the latest event", async () => {
  const temp = await mkdtemp(join(tmpdir(), "sigap-posko-test-"));
  const privatePath = join(temp, "station.pem");
  const feedPath = join(temp, "feed.ndjson");
  const graphPath = join(temp, "graph.json");
  let server;
  try {
    const graph = { region_id: "merapi", version: "v1", nodes: [{ id: 1, lat: -1, lng: 110 }], edges: [{ id: "edge-a", from: 1, to: 2, coordinates: [[110, -1], [110, -2]] }] };
    await writeFile(graphPath, JSON.stringify({ road_graph_sample: graph }));
    const expectedGraph = ["merapi", "v1", [[1, -1, 110]], [["edge-a", 1, 2, [[110, -1], [110, -2]]]]];
    const expectedGraphId = createHash("sha256").update(JSON.stringify(expectedGraph)).digest().subarray(0, 16).toString("base64url");
    const graphResult = run("graph-id", graphPath);
    assert.equal(graphResult.status, 0, graphResult.stderr);
    assert.equal(graphResult.stdout.trim(), expectedGraphId);

    const keyResult = run("keygen", privatePath);
    assert.equal(keyResult.status, 0, keyResult.stderr);
    const publicKey = createPublicKey({ type: "spki", format: "der", key: Buffer.from(keyResult.stdout.trim(), "base64url") });
    assert.equal(run("keygen", privatePath).status, 1, "keygen must preserve an existing key");

    const flags = [privatePath, feedPath, "merapi", expectedGraphId, "edge-a"];
    const closure = run("issue", ...flags, "close", "600");
    const reopening = run("issue", ...flags, "open", "600");
    assert.equal(closure.status, 0, closure.stderr);
    assert.equal(reopening.status, 0, reopening.stderr);
    const [closed, opened] = [closure, reopening].map((result) => {
      const token = result.stdout.trim();
      assert.ok(token.length <= 220);
      const [prefix, payload, signature] = token.split(".");
      assert.equal(prefix, "s1");
      assert.ok(verify("sha256", Buffer.from(`${prefix}.${payload}`), { key: publicKey, dsaEncoding: "ieee-p1363" }, Buffer.from(signature, "base64url")));
      const event = JSON.parse(Buffer.from(payload, "base64url"));
      assert.deepEqual(event.slice(0, 3), ["merapi", expectedGraphId, "edge-a"]);
      assert.equal(event[5] - event[4], 600);
      return event;
    });
    assert.equal(closed[6], 1);
    assert.equal(opened[6], 0);
    assert.ok(opened[3] > closed[3]);

    const differentEdge = run("issue", privatePath, feedPath, "merapi", expectedGraphId, "edge-b", "close", "60");
    assert.equal(differentEdge.status, 0, differentEdge.stderr);
    await appendFile(feedPath, `${closure.stdout.trim()}\ns1.interrupted`);
    const { createPoskoServer } = await import("./posko_server.mjs");
    server = createPoskoServer(feedPath).listen(0, "127.0.0.1");
    await once(server, "listening");
    const address = `http://127.0.0.1:${server.address().port}`;
    const response = await fetch(`${address}/posko/v1/updates`, { headers: { Origin: "https://sigap.test" } });
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("cache-control"), "no-store");
    assert.equal(response.headers.get("access-control-allow-origin"), "*");
    assert.deepEqual(await response.json(), { messages: [reopening.stdout.trim(), differentEdge.stdout.trim()] });
    const { fetchPoskoMessages } = await import("../frontend/src/posko/lan.ts");
    const fetchedMessages = await fetchPoskoMessages(address);
    assert.deepEqual(fetchedMessages, [reopening.stdout.trim(), differentEdge.stdout.trim()]);
    const { createPoskoVerifier, poskoGraphId } = await import("../frontend/src/posko/updates.ts");
    const verifyPosko = await createPoskoVerifier(keyResult.stdout.trim());
    const scope = { regionId: graph.region_id, graphId: await poskoGraphId(graph), edgeIds: new Set(["edge-a", "edge-b"]) };
    assert.equal(scope.graphId, expectedGraphId);
    const verified = await Promise.all(fetchedMessages.map((message) => verifyPosko(message, scope)));
    assert.deepEqual(verified.map(({ edgeId, closed }) => [edgeId, closed]), [["edge-a", false], ["edge-b", true]]);
    assert.equal((await fetch(`${address}/posko/v1/updates`, { method: "POST" })).status, 405);
    assert.equal((await fetch(`${address}/station.pem`)).status, 404);
  } finally {
    if (server) {
      await new Promise((resolve) => server.close(resolve));
    }
    for (const file of [privatePath, feedPath, graphPath]) {
      await unlink(file).catch((error) => { if (error.code !== "ENOENT") throw error; });
    }
    await rmdir(temp);
  }
});
