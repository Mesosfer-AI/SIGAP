import { useEffect, useMemo, useState } from "react";
import { fetchHazardSnapshot, fetchJsonWithTimeout } from "../api/bffClient";
import { CATALOG_KRB_KEY } from "../api/volcanoCatalog";
import { db, getCachedSnapshot, getMeta, setMeta } from "../db/database";
import type { OfficialKrbZones, RegionDefinition, VolcanoCatalogHazards } from "../types/models";
import { evacuationZones } from "./dijkstraAStar";
import { GPS_ROUTE_MAX_AGE_MS } from "./evacuationOrigin";
import { parseActiveHazards } from "./geometry";
import { candidateCodes, detectGpsZone, freshPosition, readZoneIndex, type GpsPoint, type ZoneCandidate, type ZoneIndex } from "./gpsZone";

const INDEX_KEY = "pvmbg-zone-index-v1";

async function storedKrb(code: string, region?: RegionDefinition) {
  const pack = region ? await db.regionPacks.get(region.region_id) : null;
  return pack?.official_krb_zones ?? getMeta<OfficialKrbZones>(CATALOG_KRB_KEY + ":" + code);
}

async function loadCandidate(code: string, region: RegionDefinition | undefined, offline: boolean, limited: boolean, signal: AbortSignal) {
  const [krb, overlay] = await Promise.all([
    offline ? storedKrb(code, region) : fetchJsonWithTimeout<VolcanoCatalogHazards>(
      "/bff/v1/volcanoes/" + encodeURIComponent(code) + "/hazards",
      { signal, cache: "no-store" }, 50_000,
    ).catch(() => storedKrb(code, region)),
    region && !limited ? (offline ? getCachedSnapshot(region.region_id) : fetchHazardSnapshot(region.region_id)).catch(() => null) : null,
  ]);
  const response = krb && "hazard_polygons" in krb ? krb : null;
  if (response?.official_krb_zones && !signal.aborted) {
    void setMeta(CATALOG_KRB_KEY + ":" + code, response.official_krb_zones).catch(() => undefined);
  }
  const krbOnly = limited || (!offline && (!response || response.recommendation_status === "unavailable" ||
    (!!region && overlay?.delivery !== "current")));
  const published = krb && "hazard_polygons" in krb ? krb.official_krb_zones : krb;
  const collections = krbOnly ? [published] : [published, response?.hazard_polygons, overlay?.hazard_polygons];
  const zones = evacuationZones(parseActiveHazards(collections, true));
  if (!zones.length || zones.some((zone) => zone.isSimulated)) throw new Error("Zona tidak tersedia");
  return { code, zones, limited: krbOnly };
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
  const [index, setIndex] = useState<{ session: typeof session; bounds: ZoneIndex | null; limited: boolean }>();
  useEffect(() => {
    if (!session) return;
    const controller = new AbortController();
    const restore = async () => {
      const saved = readZoneIndex(await getMeta<ZoneIndex>(INDEX_KEY).catch(() => null));
      if (!controller.signal.aborted) setIndex({ session, bounds: saved?.bounds ?? null, limited: true });
    };
    if (session.offline) {
      void restore();
      return () => controller.abort();
    }
    fetchJsonWithTimeout<unknown>("/bff/v1/volcanoes/zone-index",
      { signal: controller.signal, cache: "no-store" }, 30_000)
      .then((payload) => {
        if (controller.signal.aborted) return;
        const next = readZoneIndex(payload);
        if (!next) return restore();
        setIndex({ session, ...next });
        void setMeta(INDEX_KEY, next.bounds).catch(() => undefined);
      }).catch(restore);
    return () => controller.abort();
  }, [session]);
  const bounds = index && index.session === session ? index.bounds : undefined;
  const limited = !offline && !!index?.limited;
  const codes = position && bounds !== undefined ? candidateCodes(position, bounds ?? {}, regions).join(",") : null;
  // Reuse parsed polygons across GPS fixes until the candidate set changes.
  const query = useMemo(() => session && codes !== null ? { session, codes, regions, limited } : null, [session, codes, regions, limited]);
  const [result, setResult] = useState<{ query: typeof query; items: ZoneCandidate[]; failed: boolean; limited: boolean }>();
  useEffect(() => {
    if (!query) return;
    const controller = new AbortController();
    const requests = query.codes.split(",").filter(Boolean).map((code) =>
      loadCandidate(code, query.regions.find((r) => r.volcano_code === code), query.session.offline, query.limited, controller.signal));
    Promise.allSettled(requests).then((values) => {
      if (controller.signal.aborted) return;
      const items = values.flatMap((v) => v.status === "fulfilled" ? [v.value] : []);
      setResult({ query, items, limited: query.limited || items.some(i => i.limited), failed: items.length !== values.length });
    });
    return () => controller.abort();
  }, [query]);
  if (!position) return null;
  if (!enabled) return { message: "Lokasi GPS kedaluwarsa. Perbarui GPS.", code: null };
  if (!query || result?.query !== query) return { message: "Memeriksa zona bahaya di lokasi GPS…", code: null };
  const match = detectGpsZone(position, result.items, Date.now());
  if (match.status === "overlap") return { message: "Lokasi masuk zona beberapa gunung. Rute otomatis ditunda. Ikuti arahan petugas.", code: null };
  if (result.limited || (offline && match.status === "inside" && !regions.some(r => r.volcano_code === match.code))) {
    if (match.status === "inside") return {
      code: match.code, limited: true,
      message: "GPS berada dalam KRB tersimpan (" + match.code + "). Data terkini belum lengkap. Rute otomatis ditunda.",
    };
    return { code: null, message: "Pemeriksaan terbatas pada KRB tersimpan. Status bahaya terkini belum dapat dipastikan." };
  }
  if (result.failed || (!offline && !bounds) || (offline && !codes)) {
    return { message: "Pemeriksaan zona belum lengkap. Periksa koneksi atau paket offline.", code: null };
  }
  if (match.status !== "inside") return { message: offline
    ? "GPS di luar zona dalam paket tersimpan. Cakupan offline terbatas."
    : "GPS di luar zona yang terpetakan. Tetap ikuti arahan petugas.", code: null };
  return { code: match.code, message: "GPS berada di dalam zona yang terpetakan." };
}
