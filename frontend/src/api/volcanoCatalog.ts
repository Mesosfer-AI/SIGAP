import { useEffect, useState } from "react";
import { getMeta, setMeta } from "../db/database";
import type { VolcanoCatalog } from "../types/models";
import { fetchJsonWithTimeout } from "./bffClient";

const CATALOG_KEY = "magma-volcano-catalog-v1";

export function useVolcanoCatalog(isOffline: boolean) {
  const [catalog, setCatalog] = useState<VolcanoCatalog | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [refreshCount, setRefreshCount] = useState(0);

  useEffect(() => {
    const request = new AbortController();
    async function load() {
      setLoading(true);
      setError(null);
      try {
        const saved = await getMeta<VolcanoCatalog>(CATALOG_KEY).catch(() => null);
        if (request.signal.aborted) return;
        if (saved) setCatalog(saved);
        if (isOffline) return;

        const fresh = await fetchJsonWithTimeout<VolcanoCatalog>(
          "/bff/v1/volcanoes",
          { signal: request.signal },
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

  return { catalog, loading, error, refresh: () => setRefreshCount((count) => count + 1) };
}
