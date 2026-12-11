const FEED_PATH = "/posko/v1/updates";
const MAX_FEED_BYTES = 128 * 1024;
const MAX_MESSAGES = 512;
const MAX_TOKEN_CHARS = 220;
const TOKEN_PATTERN = /^s1\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/;

function poskoAddressSpace(host: string): "local" | "loopback" | null {
  if (host === "localhost" || host.endsWith(".localhost") || host === "[::1]") {
    return "loopback";
  }
  if (/^\[[fc][cd][\da-f]*:/i.test(host) || /^[a-z\d-]+(?:\.[a-z\d-]+)*\.local$/i.test(host)) {
    return "local";
  }
  if (/^\d{1,3}(?:\.\d{1,3}){3}$/.test(host)) {
    const [a, b] = host.split(".").map(Number);
    if (a === 127) return "loopback";
    if (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168)) {
      return "local";
    }
  }
  return null;
}

async function readPoskoFeed(response: Response): Promise<string[]> {
  if (!response.ok || !response.body) {
    throw new Error("Posko tidak dapat mengirim pembaruan.");
  }

  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let bytes = 0;
  let body = "";
  try {
    if (Number(response.headers.get("Content-Length")) > MAX_FEED_BYTES) {
      throw new Error("Pembaruan posko terlalu besar.");
    }
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.byteLength;
      if (bytes > MAX_FEED_BYTES) {
        throw new Error("Pembaruan posko terlalu besar.");
      }
      body += decoder.decode(value, { stream: true });
    }
    body += decoder.decode();
  } finally {
    void reader.cancel().catch(() => undefined);
    reader.releaseLock();
  }

  const feed: { messages?: unknown } | null = JSON.parse(body);
  const messages = feed?.messages;
  if (
    !Array.isArray(messages) || messages.length > MAX_MESSAGES ||
    !messages.every((item) => typeof item === "string" && item.length <= MAX_TOKEN_CHARS && TOKEN_PATTERN.test(item))
  ) {
    throw new Error("Format pembaruan posko tidak valid.");
  }
  return messages;
}

export async function fetchPoskoMessages(baseUrl: string): Promise<string[]> {
  const invalidAddress = "Masukkan alamat lokal posko, misalnya http://192.168.4.1:8780.";
  let candidate: URL;
  try {
    candidate = new URL(baseUrl);
  } catch {
    throw new Error(invalidAddress);
  }
  const addressSpace = poskoAddressSpace(candidate.hostname);
  if (
    !addressSpace || !["http:", "https:"].includes(candidate.protocol) ||
    candidate.username || candidate.password || candidate.pathname !== "/" ||
    candidate.search || candidate.hash
  ) {
    throw new Error(invalidAddress);
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 8_000);
  const options: RequestInit & { targetAddressSpace: "local" | "loopback" } = {
    mode: "cors",
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    referrerPolicy: "no-referrer",
    signal: controller.signal,
    targetAddressSpace: addressSpace,
  };
  try {
    const response = await fetch(new URL(FEED_PATH, candidate.origin), options).catch(() => {
      throw new Error("Posko tidak terjangkau. Periksa Wi-Fi dan izin jaringan lokal pada browser.");
    });
    return await readPoskoFeed(response);
  } finally {
    clearTimeout(timer);
  }
}
