import { useEffect, useMemo, useState } from "react";
import { getMeta, setMeta } from "../db/database";
import type { OfficialKrbZones, VolcanoCatalog, VolcanoCatalogHazards } from "../types/models";
import { fetchJsonWithTimeout } from "./bffClient";

const CATALOG_KEY = "magma-volcano-catalog-v1";
export const CATALOG_KRB_KEY = "pvmbg-catalog-krb-v1";

interface VolcanoHazardRequest {
  code: string;
  response: VolcanoCatalogHazards | null;
  savedKrb: OfficialKrbZones | null;
  loading: boolean;
}

function useVolcanoHazards(code: string | null, isOffline: boolean, refreshCount: number) {
  const [result, setResult] = useState<VolcanoHazardRequest | null>(null);

  useEffect(() => {
    if (!code) return;
    const volcanoCode = code;
    const request = new AbortController();
    const storageKey = `${CATALOG_KRB_KEY}:${volcanoCode}`;
    async function load() {
      setResult((previous) => ({
        code: volcanoCode,
        response: null,
        savedKrb: previous?.code === volcanoCode ? previous.savedKrb : null,
        loading: true,
      }));
      const savedKrb = await getMeta<OfficialKrbZones>(storageKey).catch(() => null);
      if (request.signal.aborted) return;
      setResult({ code: volcanoCode, response: null, savedKrb, loading: !isOffline });
      if (isOffline) {
        return;
      }
      try {
        const response = await fetchJsonWithTimeout<VolcanoCatalogHazards>(
          `/bff/v1/volcanoes/${encodeURIComponent(volcanoCode)}/hazards`,
          { cache: "no-store", signal: request.signal },
          50_000,
        );
        if (request.signal.aborted) return;
        setResult({ code: volcanoCode, response, savedKrb: response.official_krb_zones, loading: false });
        await setMeta(storageKey, response.official_krb_zones).catch(() => undefined);
      } catch {
        if (!request.signal.aborted) {
          setResult({ code: volcanoCode, response: null, savedKrb, loading: false });
        }
      }
    }
    void load();
    return () => request.abort();
  }, [code, isOffline, refreshCount]);

  const selected = result?.code === code ? result : null;
  const response = isOffline ? null : selected?.response;
  const officialKrbZones = selected?.savedKrb ?? null;
  return {
    response: response ?? null,
    officialKrbZones,
    krbCached: Boolean(officialKrbZones && !response),
    loading: Boolean(code && (selected?.loading ?? true)),
  };
}

export function useVolcanoCatalog(isOffline: boolean, selectedCode: string | null) {
  const [catalog, setCatalog] = useState<VolcanoCatalog | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [refreshCount, setRefreshCount] = useState(0);
  const hazards = useVolcanoHazards(selectedCode, isOffline, refreshCount);

  useEffect(() => {
    if (isOffline) return;
    const refreshVisibleCatalog = () => {
      if (document.visibilityState === "visible") setRefreshCount((count) => count + 1);
    };
    const timer = window.setInterval(refreshVisibleCatalog, 5 * 60_000);
    document.addEventListener("visibilitychange", refreshVisibleCatalog);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", refreshVisibleCatalog);
    };
  }, [isOffline]);

  useEffect(() => {
    const request = new AbortController();
    async function load() {
      setLoading(true);
      setError(null);
      try {
        const saved = await getMeta<VolcanoCatalog>(CATALOG_KEY).catch(() => null);
        if (request.signal.aborted) return;
        if (saved) setCatalog({ ...saved, source: saved.source === "krb" ? "krb" : "saved" });
        if (isOffline) return;

        const fresh = await fetchJsonWithTimeout<VolcanoCatalog>(
          "/bff/v1/volcanoes",
          { signal: request.signal, cache: "no-store" },
          10_000,
        );
        if (request.signal.aborted) return;
        if (!Array.isArray(fresh.volcanoes) || fresh.volcanoes.length === 0) {
          throw new Error("Katalog MAGMA belum tersedia.");
        }
        if (saved?.fetched_at && (!fresh.fetched_at || Date.parse(fresh.fetched_at) < Date.parse(saved.fetched_at))) {
          return;
        }
        setCatalog(fresh);
        await setMeta(CATALOG_KEY, fresh).catch(() => undefined);
      } catch (cause) {
        if (!request.signal.aborted) {
          setError(cause instanceof Error ? cause.message : "Gagal mengambil katalog MAGMA.");
        }
      } finally {
        if (!request.signal.aborted) setLoading(false);
      }
    }
    void load();
    return () => request.abort();
  }, [isOffline, refreshCount]);

  const displayCatalog = useMemo(() => catalog?.source === "saved" ? {
    ...catalog, volcanoes: catalog.volcanoes.map(v => ({ ...v, activity_level: null, has_vona: false })),
  } : catalog, [catalog]);
  return { catalog: displayCatalog, hazards, loading, error, refresh: () => setRefreshCount((count) => count + 1) };
}
