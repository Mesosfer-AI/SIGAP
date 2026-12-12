import { expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { SnapshotStatusBanner } from "../components/SnapshotStatusBanner";
import { getSnapshotFreshness, SNAPSHOT_MAX_AGE_MS } from "../utils/snapshotFreshness";

const builtAt = "2026-12-12T07:00:00+07:00";
const builtAtMs = Date.parse(builtAt);

test("hazard snapshot ages past the cache lifetime at the exact boundary", () => {
  expect(getSnapshotFreshness(builtAt, builtAtMs + SNAPSHOT_MAX_AGE_MS - 1)).toBe("recent");
  expect(getSnapshotFreshness(builtAt, builtAtMs + SNAPSHOT_MAX_AGE_MS)).toBe("stale");
});

test("hazard snapshot without a usable timestamp is unavailable", () => {
  expect(getSnapshotFreshness(null, builtAtMs)).toBe("unavailable");
  expect(getSnapshotFreshness("invalid", builtAtMs)).toBe("unavailable");
  expect(getSnapshotFreshness(builtAt, builtAtMs - SNAPSHOT_MAX_AGE_MS - 1)).toBe("unavailable");
});

test("freshly built snapshot still warns when volcano activity status is missing", () => {
  const html = renderToStaticMarkup(createElement(SnapshotStatusBanner, {
    snapshotUpdatedAt: new Date().toISOString(),
    statusLevel: 0,
    isLoading: false,
    isOffline: false,
  }));

  expect(html).toContain("Status aktivitas gunung api belum tersedia.");
  expect(html).not.toContain("Buka MAGMA PVMBG");
});

test("an old offline snapshot shows its age warning and posko guidance", () => {
  const html = renderToStaticMarkup(createElement(SnapshotStatusBanner, {
    snapshotUpdatedAt: new Date(Date.now() - SNAPSHOT_MAX_AGE_MS - 1000).toISOString(),
    isLoading: false,
    isOffline: true,
  }));

  expect(html).toContain("Data bahaya perlu diperbarui");
  expect(html).toContain("Ikuti arahan petugas posko.");
  expect(html).not.toContain("href=");
});

test("a recently assembled cached snapshot is labelled even while the device is online", () => {
  const html = renderToStaticMarkup(createElement(SnapshotStatusBanner, {
    snapshotUpdatedAt: new Date().toISOString(),
    statusLevel: 2,
    isCached: true,
    isLoading: false,
    isOffline: false,
  }));
  expect(html).toContain("Menampilkan salinan data MAGMA");
});
