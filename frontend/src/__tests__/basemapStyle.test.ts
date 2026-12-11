import { expect, test } from "bun:test";
import { buildBasemapStyle } from "../map/basemapStyle";

test("online map uses full-coverage OpenStreetMap tiles even with a local pack", () => {
  const style = buildBasemapStyle("light", "pmtiles://merapi.pmtiles", false);
  expect(Object.keys(style.sources)).toEqual(["openstreetmap"]);
  const layer = style.layers.find((item) => item.id === "osm-basemap");
  expect(layer?.type === "raster" && layer.paint?.["raster-brightness-max"]).toBe(1);
});

test("offline map requests only the local vector pack, or uses a plain background", () => {
  const packed = buildBasemapStyle("dark", "pmtiles://merapi.pmtiles", true);
  const source = packed.sources.protomaps;
  expect(source.type === "vector" && source.url).toBe("pmtiles://merapi.pmtiles");
  expect(Object.keys(packed.sources)).toEqual(["protomaps"]);

  const unpacked = buildBasemapStyle("light", null, true);
  expect(unpacked.sources).toEqual({});
  expect(unpacked.layers.map((layer) => layer.id)).toEqual(["background"]);
});
