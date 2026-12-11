import { describe, expect, test } from "bun:test";

interface BunRuntimeLike {
  Glob: new (pattern: string) => {
    scanSync: (options: { cwd: string; onlyFiles?: boolean }) => Iterable<string>;
  };
  file: (path: string) => {
    text: () => Promise<string>;
  };
}

function getBunRuntime(): BunRuntimeLike {
  const rt = (globalThis as { Bun?: BunRuntimeLike }).Bun;
  if (!rt) {
    throw new Error("antislop.test.ts must be executed with Bun (`bun test`).");
  }
  return rt;
}

function urlToFsPath(url: URL): string {
  const decoded = decodeURIComponent(url.pathname);
  return decoded.replace(/^\/([A-Za-z]:)/, "$1");
}

const FRONTEND_ROOT = urlToFsPath(new URL("../..", import.meta.url));
const INDEX_HTML_PATH = urlToFsPath(new URL("../../index.html", import.meta.url));

function collectTargetFiles(): string[] {
  const bun = getBunRuntime();
  const glob = new bun.Glob("src/**/*");
  const files: string[] = [];
  for (const relPath of glob.scanSync({ cwd: FRONTEND_ROOT, onlyFiles: true })) {
    const normalized = relPath.replace(/\\/g, "/");
    files.push(`${FRONTEND_ROOT.replace(/\/$/, "")}/${normalized}`);
  }
  files.push(INDEX_HTML_PATH);
  return files;
}

// Construct forbidden phrases dynamically so this gate file never triggers itself.
const FORBIDDEN_PHRASES = [
  ["AI", "Powered"].join(" "),
  ["Revo", "lutionary"].join(""),
  ["Next", "Generation"].join(" "),
  ["Seam", "less"].join(""),
  ["Cutting", "Edge"].join(" "),
  ["Intelli", "gent"].join(""),
  ["Ulti", "mate"].join(""),
  ["Power", "ful"].join(""),
  ["Effort", "less"].join(""),
  ["Get", "Started"].join(" "),
  ["Learn", "More"].join(" "),
  ["Try", "Now"].join(" "),
  ["Exp", "lore"].join(""),
  ["Disc", "over"].join(""),
];

const FORBIDDEN_EXTERNAL_URLS = [
  ["fonts", "googleapis", "com"].join("."),
  ["fonts", "gstatic", "com"].join("."),
  ["protomaps", "github", "io/basemaps-assets"].join("."),
];

describe("Antislop Hard Quality Gates (R-02, R-15, R-23, R-39, R-40)", () => {
  test("ZERO em-dash characters (U+2014) across frontend/src/** and frontend/index.html", async () => {
    const bun = getBunRuntime();
    const files = collectTargetFiles();
    expect(files.length).toBeGreaterThan(10);

    const violations: string[] = [];
    for (const filePath of files) {
      const content = await bun.file(filePath).text();
      if (content.includes("\u2014")) {
        violations.push(filePath);
      }
    }
    expect(violations).toEqual([]);
  });

  test("ZERO forbidden AI buzzwords or generic CTAs across frontend/src/** and frontend/index.html", async () => {
    const bun = getBunRuntime();
    const files = collectTargetFiles();
    const violations: string[] = [];

    for (const filePath of files) {
      const content = await bun.file(filePath).text();
      for (const phrase of FORBIDDEN_PHRASES) {
        const regex = new RegExp(`\\b${phrase.replace(/\s+/g, "\\s+")}\\b`, "i");
        if (regex.test(content)) {
          violations.push(`${filePath}: matched "${phrase}"`);
        }
      }
    }
    expect(violations).toEqual([]);
  });

  test("ZERO external Google Fonts or external Protomaps CDN glyphs URLs", async () => {
    const bun = getBunRuntime();
    const files = collectTargetFiles();
    const violations: string[] = [];

    for (const filePath of files) {
      const content = await bun.file(filePath).text();
      for (const forbiddenUrl of FORBIDDEN_EXTERNAL_URLS) {
        if (content.toLowerCase().includes(forbiddenUrl.toLowerCase())) {
          violations.push(`${filePath}: matched "${forbiddenUrl}"`);
        }
      }
    }
    expect(violations).toEqual([]);
  });

  test("index.html sets lang='id', unique title, and zoom-friendly viewport", async () => {
    const bun = getBunRuntime();
    const html = await bun.file(INDEX_HTML_PATH).text();
    expect(html).toContain('<html lang="id"');
    expect(/<title>[^<]+<\/title>/i.test(html)).toBe(true);
    expect(html.toLowerCase().includes("user-scalable=no")).toBe(false);
    expect(html.toLowerCase().includes("maximum-scale=1")).toBe(false);
  });
});
