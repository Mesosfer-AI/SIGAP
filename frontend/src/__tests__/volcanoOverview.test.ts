import { expect, test } from "bun:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { FALLBACK_REGIONS } from "../api/bffClient";
import { HazardCredit } from "../components/HazardCredit";
import { ExitFullscreenIcon, FullscreenIcon, InfoCircleIcon, MapPanelIcon, MenuIcon } from "../components/Icons";
import { LandingPage } from "../components/LandingPage";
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
  expect(html).toContain("MAGMA PVMBG");
  expect(html).toContain("Bukan kanal resmi.");
  expect(html).toContain("Update belum tersedia");
});

test("renders non-sticky headers and map view control icons", () => {
  const topBarHtml = renderToStaticMarkup(createElement(TopStatusBar, {
    regions: [...FALLBACK_REGIONS],
    selectedRegionId: "merapi",
    onSelectRegion: () => {},
    catalog: [],
    selectedVolcanoCode: null,
    onSelectVolcano: () => {},
    isOffline: false,
    theme: "light",
    onToggleTheme: () => {},
    onOpenPosko: () => {},
  }));
  const topHeaderMatch = topBarHtml.match(/<header[^>]*>/);
  expect(topHeaderMatch?.[0]).toBeTruthy();
  expect(topHeaderMatch?.[0]).not.toContain("sticky");
  expect(topHeaderMatch?.[0]).not.toContain("fixed");
  expect(topBarHtml.match(/id="region-selector"/g)?.length).toBe(1);
  expect(topBarHtml).toContain('aria-label="Buka menu navigasi"');
  expect(topBarHtml).toContain('aria-expanded="false"');
  expect(topBarHtml).not.toContain('role="menu"');

  const landingHtml = renderToStaticMarkup(createElement(LandingPage, {
    updatedAt: null,
    theme: "light",
    onToggleTheme: () => {},
    isOffline: false,
    onEnterApp: () => {},
    onStartEvacuation: () => {},
    regions: [...FALLBACK_REGIONS],
    selectedRegionId: "merapi",
    onSelectRegion: () => {},
    catalog: [],
    selectedVolcanoCode: null,
    onSelectVolcano: () => {},
    pwaInstall: {
      isStandalone: false,
      isInstalled: false,
      canPrompt: false,
      installing: false,
      isIos: false,
      installOutcome: "idle",
      promptInstall: async () => "manual" as const,
    },
    disasterAlerts: {
      permission: "default",
      activeAlert: null,
      notifyDisaster: () => {},
      dismissAlert: () => {},
    },
  }));
  const landingHeaderMatch = landingHtml.match(/<header[^>]*>[\s\S]*?<\/header>/);
  expect(landingHeaderMatch?.[0]).toBeTruthy();
  expect(landingHeaderMatch?.[0]).not.toContain("sticky");
  expect(landingHeaderMatch?.[0]).not.toContain("fixed");
  expect(landingHeaderMatch?.[0]).not.toContain("Buka menu navigasi");
  expect(landingHeaderMatch?.[0]).toContain('role="status"');

  const iconsHtml = renderToStaticMarkup(createElement("div", null,
    createElement(FullscreenIcon, { size: 18 }),
    createElement(ExitFullscreenIcon, { size: 18 }),
    createElement(MapPanelIcon, { size: 18 }),
    createElement(MenuIcon, { size: 18 }),
    createElement(InfoCircleIcon, { size: 18 }),
  ));
  expect(iconsHtml.match(/<svg/g)?.length).toBe(5);
});
