import { expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { FALLBACK_REGIONS } from "../api/bffClient";
import { HazardCredit } from "../components/HazardCredit";
import { TopStatusBar } from "../components/TopStatusBar";
import { VolcanoOverview } from "../components/VolcanoOverview";
import type { VolcanoCatalogItem } from "../types/models";

const volcano = {
  code: "AWU",
  name: "Awu",
  latitude: 3.682,
  longitude: 125.455,
  elevation_m: 1320,
  province: "Sulawesi Utara",
  regency: "Kepulauan Sangihe",
  activity_level: 3,
  has_vona: false,
  region_id: null,
} satisfies VolcanoCatalogItem;

test("includes catalog entries in the map selector without duplicating packaged regions", () => {
  const markup = renderToStaticMarkup(createElement(TopStatusBar, {
    regions: [...FALLBACK_REGIONS],
    selectedRegionId: "merapi",
    onSelectRegion: () => {},
    catalog: [volcano, { ...volcano, code: "MER", name: "Merapi", region_id: "merapi" }],
    selectedVolcanoCode: "AWU",
    onSelectVolcano: () => {},
    isOffline: false,
    theme: "light",
    onToggleTheme: () => {},
    onOpenPosko: () => {},
  }));
  expect(markup).toContain('value="volcano:AWU" selected=""');
  expect(markup).toContain('value="merapi"');
  expect(markup).not.toContain('value="volcano:MER"');
  expect(markup).not.toContain("<optgroup");
  expect(markup.indexOf(">Awu<")).toBeLessThan(markup.indexOf(">Merapi<"));
});

test("shows catalog status alongside the exit route panel", () => {
  const markup = renderToStaticMarkup(createElement(VolcanoOverview, {
    volcano,
    fetchedAt: null,
    cached: true,
    onRefresh: () => {},
    loading: false,
    error: null,
    isOffline: true,
    zones: { response: null, officialKrbZones: null, krbCached: false, loading: false },
    children: "Rute keluar zona",
  }));
  expect(markup).toContain("Level III · Siaga");
  expect(markup).toContain("Salinan katalog MAGMA");
  expect(markup).toContain("Zona rekomendasi MAGMA perlu koneksi internet.");
  expect(markup).toContain("Rute keluar zona");
});

test("credits MAGMA and does not invent a missing update time", () => {
  const html = renderToStaticMarkup(createElement(HazardCredit, { updatedAt: null }));
  expect(html).toContain("MAGMA Indonesia, PVMBG");
  expect(html).toContain("bukan kanal peringatan resmi PVMBG");
  expect(html).toContain("waktu belum tersedia");
});
