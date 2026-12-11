import { expect, test } from "bun:test";
import { fetchJsonWithTimeout, setForcedOffline } from "../api/bffClient";
import { fetchPoskoMessages } from "../posko/lan";

const token = `s1.YQ.${"A".repeat(86)}`;

test("the posko feed uses local fetch without the WAN guard or credentials", async () => {
  const original = globalThis.fetch;
  try {
    setForcedOffline(true);
    globalThis.fetch = async (input, options) => {
      expect(String(input)).toBe("http://192.168.4.1:8780/posko/v1/updates");
      const request = options as RequestInit & { targetAddressSpace: string };
      expect(request.targetAddressSpace).toBe("local");
      expect(request.credentials).toBe("omit");
      expect(request.redirect).toBe("error");
      expect(request.cache).toBe("no-store");
      return Response.json({ messages: [token] });
    };
    await expect(fetchJsonWithTimeout("/bff/v1/regions")).rejects.toThrow();
    expect(await fetchPoskoMessages("http://192.168.4.1:8780")).toEqual([token]);
  } finally {
    setForcedOffline(false);
    globalThis.fetch = original;
  }
});

test("the posko feed rejects public URLs and embedded credentials before making requests", async () => {
  const original = globalThis.fetch;
  let calls = 0;
  try {
    globalThis.fetch = async () => {
      calls += 1;
      return Response.json({ messages: [] });
    };
    for (const url of ["http://example.com", "http://192.168.1.2.example.com", "https://user@10.1.1.1", "http://10.1.1.1/private?token=x", "http://169.254.169.254"]) {
      await expect(fetchPoskoMessages(url)).rejects.toThrow();
    }
    expect(calls).toBe(0);
  } finally {
    globalThis.fetch = original;
  }
});

test("the posko feed rejects oversized streamed responses and malformed message lists", async () => {
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async (_input, options) => {
      expect((options as RequestInit & { targetAddressSpace: string }).targetAddressSpace).toBe("loopback");
      return new Response("x".repeat(128 * 1024 + 1), { headers: { "Content-Type": "application/json" } });
    };
    await expect(fetchPoskoMessages("http://127.0.0.1:8780")).rejects.toThrow();
    globalThis.fetch = async () => Response.json({ messages: [token, "invalid"] });
    await expect(fetchPoskoMessages("http://127.0.0.1:8780")).rejects.toThrow();
  } finally {
    globalThis.fetch = original;
  }
});
