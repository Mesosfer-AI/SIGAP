import { useCallback, useEffect, useRef, useState } from "react";
import type { EvacuationSiteProposal, VerifiedEvacuationSite } from "../types/models";
import { fetchJsonWithTimeout } from "./bffClient";

export interface SiteForReview extends EvacuationSiteProposal {
  status: "pending" | "verified";
  valid_until: string | null;
}

export function fetchSitesForReview(regionId: string, token: string): Promise<SiteForReview[]> {
  return fetchJsonWithTimeout(`/bff/v1/sites/review?region=${encodeURIComponent(regionId)}`, {
    headers: { "X-Admin-Token": token },
    cache: "no-store",
  });
}

export async function reviewSite(id: string, action: "verify" | "revoke", token: string): Promise<void> {
  await fetchJsonWithTimeout(`/bff/v1/sites/${encodeURIComponent(id)}/${action}`, {
    method: "POST",
    headers: { "X-Admin-Token": token },
  });
}

export async function submitEvacuationSite(proposal: EvacuationSiteProposal): Promise<void> {
  await fetchJsonWithTimeout("/bff/v1/sites", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(proposal),
  });
}

export function useEvacuationSites(regionId: string, offline: boolean) {
  const [result, setResult] = useState<{
    regionId: string;
    sites: VerifiedEvacuationSite[];
    error: boolean;
  } | null>(null);
  const [now, setNow] = useState(Date.now);
  const refreshRef = useRef<(() => Promise<void>) | null>(null);
  const reload = useCallback(() => { void refreshRef.current?.(); }, []);
  useEffect(() => {
    setResult(null);
    if (offline) return;
    const controller = new AbortController();
    let refreshing = false;
    const refresh = async () => {
      setNow(Date.now());
      if (document.visibilityState === "hidden" || refreshing) return;
      refreshing = true;
      try {
        const sites = await fetchJsonWithTimeout<VerifiedEvacuationSite[]>(
          `/bff/v1/sites?region=${encodeURIComponent(regionId)}`,
          { cache: "no-store", signal: controller.signal },
        );
        if (!Array.isArray(sites)) throw new Error("Respons daftar pos tidak valid.");
        if (!controller.signal.aborted) {
          setResult((previous) => previous?.regionId === regionId && !previous.error &&
            JSON.stringify(previous.sites) === JSON.stringify(sites) ? previous : { regionId, sites, error: false });
        }
      } catch {
        if (!controller.signal.aborted) setResult({ regionId, sites: [], error: true });
      } finally {
        refreshing = false;
      }
    };
    refreshRef.current = refresh;
    void refresh();
    const refreshId = window.setInterval(() => void refresh(), 30_000);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      refreshRef.current = null;
      controller.abort();
      window.clearInterval(refreshId);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [regionId, offline]);

  const current = !offline && result?.regionId === regionId ? result : null;
  const sites = current?.sites.filter((site) =>
    site.status === "verified" && site.region_id === regionId && Date.parse(site.valid_until) > now &&
    Number.isFinite(site.lat) && Number.isFinite(site.lng),
  ) ?? [];
  useEffect(() => {
    const nextExpiry = current?.sites.reduce((soonest, site) => {
      const expiry = Date.parse(site.valid_until);
      return expiry > now ? Math.min(soonest, expiry) : soonest;
    }, Infinity) ?? Infinity;
    if (!Number.isFinite(nextExpiry)) return;
    const timeout = window.setTimeout(() => setNow(Date.now()), Math.max(0, nextExpiry - Date.now()));
    return () => window.clearTimeout(timeout);
  }, [current, now]);
  return {
    sites,
    reload,
    status: offline ? "offline" : !current ? "loading" : current.error ? "error" : "ready",
  } as const;
}
