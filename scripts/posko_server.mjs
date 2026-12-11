import { createHash, createPrivateKey, generateKeyPairSync, sign } from "node:crypto";
import { appendFile, open, readFile, unlink, writeFile } from "node:fs/promises";
import { createServer } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const FEED_PATH = "/posko/v1/updates";
const MAX_LOG_BYTES = 2 * 1024 * 1024;
const MAX_MESSAGES = 512;
const MAX_TOKEN_CHARS = 220;
const MAX_TTL_SEC = 7 * 24 * 60 * 60;
const TOKEN_PATTERN = /^s1\.([A-Za-z0-9_-]+)\.([A-Za-z0-9_-]{86})$/;
const EDGE_ID_PATTERN = /^[A-Za-z0-9_.:/-]{1,48}$/;
const REGIONS = new Set(["merapi", "semeru"]);

const usage = `Usage:
  node scripts/posko_server.mjs keygen <private-key.pem>
  node scripts/posko_server.mjs graph-id <graph-or-manifest.json>
  node scripts/posko_server.mjs find-edge <graph-or-manifest.json> <road-name>
  node scripts/posko_server.mjs issue <private-key.pem> <feed.ndjson> <region> <graph-id> <edge-id> <close|open> [ttl-seconds]
  node scripts/posko_server.mjs serve <feed.ndjson> [port=8780] [bind=127.0.0.1]`;

function isGraphId(value) {
  return typeof value === "string" && /^[A-Za-z0-9_-]{22}$/.test(value) &&
    Buffer.from(value, "base64url").toString("base64url") === value;
}

function validUpdate({ region, graphId, edgeId, sequence, issuedAt, expiresAt, closed }) {
  return REGIONS.has(region) && isGraphId(graphId) &&
    typeof edgeId === "string" && EDGE_ID_PATTERN.test(edgeId) &&
    Number.isSafeInteger(sequence) && sequence > 0 &&
    Number.isSafeInteger(issuedAt) && issuedAt > 0 && Number.isSafeInteger(expiresAt) &&
    expiresAt > issuedAt && expiresAt - issuedAt <= MAX_TTL_SEC &&
    (closed === 0 || closed === 1);
}

function readUpdateToken(token) {
  const match = token.length <= MAX_TOKEN_CHARS ? TOKEN_PATTERN.exec(token) : null;
  if (!match) throw new Error("The feed contains a malformed update token.");

  const payload = Buffer.from(match[1], "base64url");
  const signature = Buffer.from(match[2], "base64url");
  if (payload.toString("base64url") !== match[1] || signature.toString("base64url") !== match[2]) {
    throw new Error("The feed contains a non-canonical update token.");
  }

  const tuple = JSON.parse(payload.toString("utf8"));
  if (!Array.isArray(tuple) || tuple.length !== 7) {
    throw new Error("The feed contains an invalid update.");
  }
  const [region, graphId, edgeId, sequence, issuedAt, expiresAt, closed] = tuple;
  const event = { region, graphId, edgeId, sequence, issuedAt, expiresAt, closed };
  if (!validUpdate(event)) throw new Error("The feed contains an invalid update.");
  return event;
}

async function readFeed(path) {
  let file;
  try {
    file = await open(path, "r");
  } catch (error) {
    if (error.code === "ENOENT") return { events: new Map(), byteLength: 0, incomplete: false };
    throw error;
  }
  try {
    const stat = await file.stat();
    if (!stat.isFile() || stat.size > MAX_LOG_BYTES) throw new Error("The posko log is too large or invalid.");
    const buffer = Buffer.alloc(stat.size);
    let size = 0;
    while (size < stat.size) {
      const { bytesRead } = await file.read(buffer, size, stat.size - size, size);
      if (bytesRead === 0) break;
      size += bytesRead;
    }

    const events = new Map();
    const lines = buffer.subarray(0, size).toString("utf8").split("\n");
    // A concurrent relay may still be writing its last line.
    const incomplete = lines.pop().length > 0;
    for (const line of lines) {
      const token = line.trim();
      if (!token) continue;
      const event = readUpdateToken(token);
      const key = eventKey(event);
      const prior = events.get(key);
      if (prior?.sequence === event.sequence && prior.token !== token) {
        throw new Error("Conflicting posko updates use the same sequence.");
      }
      if (!prior || event.sequence > prior.sequence) events.set(key, { ...event, token });
      if (events.size > MAX_MESSAGES) throw new Error("The posko feed contains too many distinct updates.");
    }
    return { events, byteLength: size, incomplete };
  } finally {
    await file.close();
  }
}

function eventKey(event) {
  return `${event.region}/${event.graphId}/${event.edgeId}`;
}

async function readGraph(filename) {
  const parsed = JSON.parse(await readFile(filename, "utf8"));
  const graph = parsed.road_graph_sample ?? parsed;
  if (!REGIONS.has(graph.region_id) || typeof graph.version !== "string" || !Array.isArray(graph.nodes) || !Array.isArray(graph.edges)) {
    throw new Error("Expected a Merapi or Semeru road graph, or its pack manifest.");
  }
  return graph;
}

async function graphId(filename) {
  const graph = await readGraph(filename);
  const topology = JSON.stringify([
    graph.region_id,
    graph.version,
    graph.nodes.map((node) => [node.id, node.lat, node.lng]),
    graph.edges.map((edge) => [edge.id, edge.from, edge.to, edge.coordinates ?? []]),
  ]);
  return createHash("sha256").update(topology).digest().subarray(0, 16).toString("base64url");
}

async function generateKey(path) {
  const { publicKey, privateKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  await writeFile(path, privateKey.export({ type: "pkcs8", format: "pem" }), { flag: "wx", mode: 0o600 });
  return publicKey.export({ type: "spki", format: "der" }).toString("base64url");
}

async function lockFeed(feed) {
  const lockPath = `${feed}.lock`;
  for (let attempt = 0; attempt < 20; attempt += 1) {
    try {
      const lock = await open(lockPath, "wx", 0o600);
      return async () => {
        await lock.close();
        await unlink(lockPath);
      };
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      await delay(50);
    }
  }
  throw new Error("The posko feed is locked by another publisher.");
}

async function issue(keyPath, feedPath, region, graphIdValue, edgeId, operation, ttlSec = "86400") {
  const privateKey = createPrivateKey(await readFile(keyPath));
  if (privateKey.asymmetricKeyType !== "ec" || privateKey.asymmetricKeyDetails?.namedCurve !== "prime256v1") {
    throw new Error("Expected the P-256 private key generated by keygen.");
  }

  const unlock = await lockFeed(feedPath);
  try {
    const { events, byteLength, incomplete } = await readFeed(feedPath);
    if (incomplete) throw new Error("The last posko log entry is incomplete.");
    const nowMs = Date.now();
    const issuedAt = Math.floor(nowMs / 1000);
    const expiresAt = issuedAt + (/^\d+$/.test(ttlSec) ? Number(ttlSec) : NaN);
    const closed = operation === "close" ? 1 : operation === "open" ? 0 : NaN;
    let sequence = nowMs;
    for (const previous of events.values()) sequence = Math.max(sequence, previous.sequence + 1);
    const event = { region, graphId: graphIdValue, edgeId, sequence, issuedAt, expiresAt, closed };
    if (!validUpdate(event)) throw new Error("Invalid region, graph ID, edge ID, operation or TTL.");
    if (events.size === MAX_MESSAGES && !events.has(eventKey(event))) {
      throw new Error("The posko feed has reached its limit of distinct updates.");
    }

    const payload = Buffer.from(JSON.stringify([region, graphIdValue, edgeId, sequence, issuedAt, expiresAt, closed])).toString("base64url");
    const unsigned = `s1.${payload}`;
    const signature = sign("sha256", Buffer.from(unsigned), { key: privateKey, dsaEncoding: "ieee-p1363" });
    const token = `${unsigned}.${signature.toString("base64url")}`;
    if (token.length > MAX_TOKEN_CHARS) throw new Error("The edge ID makes this update too large for the radio transport.");
    if (byteLength + token.length + 1 > MAX_LOG_BYTES) throw new Error("The posko log has reached its size limit.");
    await appendFile(feedPath, `${token}\n`, { mode: 0o600, flush: true });
    return token;
  } finally {
    await unlock();
  }
}

export function createPoskoServer(feedFile) {
  return createServer({ requestTimeout: 10_000, headersTimeout: 5_000, maxHeaderSize: 8192 }, async (req, res) => {
    const reply = (status, body, headers = {}) => {
      res.writeHead(status, {
        "Access-Control-Allow-Origin": "*",
        "Cache-Control": "no-store",
        "Content-Type": "application/json; charset=utf-8",
        "X-Content-Type-Options": "nosniff",
        ...headers,
      });
      res.end(JSON.stringify(body));
    };
    if (req.url !== FEED_PATH) return reply(404, { error: "Not found" });
    if (req.method !== "GET") return reply(405, { error: "Method not allowed" }, { Allow: "GET" });
    try {
      const { events } = await readFeed(feedFile);
      const messages = [...events.values()].sort((a, b) => a.sequence - b.sequence).map(({ token }) => token);
      reply(200, { messages });
    } catch (error) {
      console.error(`Unable to read the update feed: ${error.message}`);
      reply(503, { error: "Posko feed unavailable" });
    }
  });
}

async function main([command, ...args]) {
  if (command === "keygen" && args.length === 1) {
    console.log(await generateKey(args[0]));
    return;
  }
  if (command === "graph-id" && args.length === 1) {
    console.log(await graphId(args[0]));
    return;
  }
  if (command === "find-edge" && args.length === 2 && args[1].trim()) {
    const graph = await readGraph(args[0]);
    const roadName = args[1].trim().toLowerCase();
    const matches = graph.edges.filter((edge) => (edge.name ?? "").toLowerCase().includes(roadName));
    const preview = matches.slice(0, 50).map(({ id, name, from, to, coordinates }) => ({
      id,
      name,
      from,
      to,
      endpoints: coordinates?.length ? [coordinates[0], coordinates.at(-1)] : [],
    }));
    console.log(JSON.stringify(preview, null, 2));
    if (matches.length > 50) console.error(`Showing 50 of ${matches.length} matching edges.`);
    return;
  }
  if (command === "issue" && (args.length === 6 || args.length === 7)) {
    console.log(await issue(...args));
    return;
  }
  if (command === "serve" && args.length >= 1 && args.length <= 3) {
    const [path, port = "8780", host = "127.0.0.1"] = args;
    if (!/^\d+$/.test(port) || Number(port) <= 0 || Number(port) > 65_535) throw new Error("Invalid port.");
    const server = createPoskoServer(path);
    server.on("error", (error) => {
      console.error(error.message);
      process.exitCode = 1;
    });
    server.listen(Number(port), host, () => console.error(`Posko feed listening on ${host}:${port}${FEED_PATH}`));
    return;
  }
  throw new Error(usage);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch((error) => {
    console.error(error.message);
    process.exitCode = 1;
  });
}
