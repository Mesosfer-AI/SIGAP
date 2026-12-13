import { useEffect, useMemo, useState } from "react";
import { fetchHazardSnapshot, fetchJsonWithTimeout } from "../api/bffClient";
import { db, getCachedSnapshot } from "../db/database";
import type { RegionDefinition, VolcanoCatalogHazards } from "../types/models";
import { evacuationZones } from "./dijkstraAStar";
import { GPS_ROUTE_MAX_AGE_MS } from "./evacuationOrigin";
import { parseActiveHazards } from "./geometry";
import { candidateCodes, detectGpsZone, freshPosition, validZoneIndex, type GpsPoint, type ZoneCandidate, type ZoneIndex } from "./gpsZone";

async function loadCandidate(code: string, region: RegionDefinition | undefined, offline: boolean, signal: AbortSignal) {
  const stored = async () => region ? (await db.regionPacks.get(region.region_id))?.official_krb_zones : null;
  const [krb, overlay] = await Promise.all([
    offline ? stored() : fetchJsonWithTimeout<VolcanoCatalogHazards>(
      "/bff/v1/volcanoes/" + encodeURIComponent(code) + "/hazards",
      { signal, cache: "no-store" }, 50_000,
    ),
    region ? (offline ? getCachedSnapshot(region.region_id) : fetchHazardSnapshot(region.region_id)) : null,
  ]);
  const collections = krb && "hazard_polygons" in krb
    ? [krb.official_krb_zones, krb.hazard_polygons, overlay?.hazard_polygons]
    : [krb, overlay?.hazard_polygons];
  const zones = evacuationZones(parseActiveHazards(collections, true));
  if (!zones.length || zones.some((zone) => zone.isSimulated)) throw new Error("Zona tidak tersedia");
  return { code, zones };
}

export function useGpsZone(position: GpsPoint | null, regions: readonly RegionDefinition[], offline: boolean) {
  const [expired, setExpired] = useState<number | null>(null);
  const stamp = position?.acquiredAt;
  useEffect(() => {
    if (stamp == null || !Number.isFinite(stamp)) return;
    const timer = window.setTimeout(() => setExpired(stamp), Math.max(0, stamp + GPS_ROUTE_MAX_AGE_MS - Date.now()));
    return () => window.clearTimeout(timer);
  }, [stamp]);
  const enabled = !!position && stamp !== expired && freshPosition(position, Date.now());
  const [revision, refresh] = useState(0);
  useEffect(() => {
    if (!enabled || offline) return;
    const tick = () => { if (document.visibilityState === "visible") refresh((n) => n + 1); };
    const timer = window.setInterval(tick, 120_000);
    document.addEventListener("visibilitychange", tick);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", tick);
    };
  }, [enabled, offline]);
  const session = useMemo(() => enabled ? { offline, revision } : null, [enabled, offline, revision]);
  const [index, setIndex] = useState<{ session: typeof session; bounds: ZoneIndex | null }>();
  useEffect(() => {
    if (!session || session.offline) return;
    const controller = new AbortController();
    fetchJsonWithTimeout<ZoneIndex>("/bff/v1/volcanoes/zone-index",
      { signal: controller.signal, cache: "no-store" }, 30_000)
      .then((bounds) => {
        if (!controller.signal.aborted) setIndex({ session, bounds: validZoneIndex(bounds) ? bounds : null });
      }).catch(() => {
        if (!controller.signal.aborted) setIndex({ session, bounds: null });
      });
    return () => controller.abort();
  }, [session]);
  const bounds = offline ? {} : index?.session === session ? index.bounds : undefined;
  const codes = position && bounds !== undefined ? candidateCodes(position, bounds ?? {}, regions).join(",") : null;
  // Reuse parsed polygons across GPS fixes until the candidate set changes.
  const query = useMemo(() => session && codes !== null ? { session, codes, regions } : null, [session, codes, regions]);
  const [result, setResult] = useState<{ query: typeof query; items: ZoneCandidate[]; failed: boolean }>();
  useEffect(() => {
    if (!query) return;
    const controller = new AbortController();
    const requests = query.codes.split(",").filter(Boolean).map((code) =>
      loadCandidate(code, query.regions.find((r) => r.volcano_code === code), query.session.offline, controller.signal));
    Promise.allSettled(requests).then((values) => {
      if (controller.signal.aborted) return;
      const items = values.flatMap((v) => v.status === "fulfilled" ? [v.value] : []);
      setResult({ query, items, failed: items.length !== values.length });
    });
    return () => controller.abort();
  }, [query]);
  if (!position) return null;
  if (!enabled) return { message: "Lokasi GPS kedaluwarsa. Perbarui GPS.", code: null };
  if (!query || result?.query !== query) return { message: "Memeriksa zona bahaya di lokasi GPS…", code: null };
  const match = detectGpsZone(position, result.items, Date.now());
  if (match.status === "overlap") return { message: "Lokasi masuk zona beberapa gunung. Rute otomatis ditunda. Ikuti arahan petugas.", code: null };
  if (result.failed || (!offline && !bounds) || (offline && !codes)) {
    return { message: "Pemeriksaan zona belum lengkap. Periksa koneksi atau paket offline.", code: null };
  }
  if (match.status !== "inside") return { message: offline
    ? "GPS di luar zona dalam paket tersimpan. Cakupan offline terbatas."
    : "GPS di luar zona yang terpetakan. Tetap ikuti arahan petugas.", code: null };
  return { code: match.code, message: "GPS berada di dalam zona yang terpetakan." };
}
