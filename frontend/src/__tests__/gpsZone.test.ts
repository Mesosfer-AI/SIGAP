import { expect, test } from "bun:test";
import { GPS_ROUTE_MAX_AGE_MS } from "../routing/evacuationOrigin";
import { candidateCodes, detectGpsZone, readZoneIndex, validZoneIndex } from "../routing/gpsZone";
import { parseActiveHazards } from "../routing/geometry";
import { FALLBACK_REGIONS } from "../api/bffClient";

test("KRB-only bounds are distinct from full coverage and reject malformed data", () => {
  const bounds = { BRO: [112, -8, 113, -7] };
  expect(readZoneIndex({ krb_only: bounds })).toEqual({ bounds, limited: true });
  expect(readZoneIndex(bounds)).toEqual({ bounds, limited: false });
  expect(readZoneIndex({ krb_only: {} })).toBeNull();
  expect(readZoneIndex(null)).toBeNull();
});

const now = 1000000;
const point = { lat: -7.94, lng: 112.95, acquiredAt: now };
const polygon = parseActiveHazards({
  type: "FeatureCollection",
  features: [{
    type: "Feature", id: "krb", properties: {
      hazard_type: "OFFICIAL_VOLCANO_KRB", routing_action: "INFO_ONLY",
    },
    geometry: { type: "Polygon", coordinates: [
      [[112.9, -8], [113, -8], [113, -7.9], [112.9, -8]],
      [[112.92, -7.99], [112.94, -7.99], [112.94, -7.98], [112.92, -7.99]],
    ] },
  }],
}, true);
const candidate = { code: "BRO", zones: polygon };

test("an empty or malformed zone index is not evidence of being outside", () => {
  expect(validZoneIndex({})).toBe(false);
  expect(validZoneIndex({ BRO: [113, -8, 112, -7] })).toBe(false);
  expect(validZoneIndex({ BRO: [112, -8, 113, -7] })).toBe(true);
});

test("GPS checks regional and catalog candidates even when the selected region is Merapi", () => {
  expect(candidateCodes(point, { BRO: [112.9, -8, 113, -7.9] }, FALLBACK_REGIONS)).toEqual(["BRO", "SMR"]);
  expect(candidateCodes({ lat: -6.2, lng: 106.8 }, {}, FALLBACK_REGIONS)).toEqual([]);
});

test("a bounding box alone, a polygon hole and an empty list do not trigger routing", () => {
  expect(detectGpsZone(point, [candidate], now).status).toBe("outside");
  expect(detectGpsZone({ ...point, lat: -7.988, lng: 112.935 }, [candidate], now).status).toBe("outside");
  expect(detectGpsZone(point, [], now).status).toBe("outside");
});

test("only a fresh GPS position inside a single volcano selects its route engine", () => {
  const inside = { ...point, lat: -7.97 };
  expect(detectGpsZone(inside, [candidate], now)).toEqual({ status: "inside", code: "BRO" });
  expect(detectGpsZone(inside, [candidate], now + GPS_ROUTE_MAX_AGE_MS).status).toBe("expired");
  expect(detectGpsZone(inside, [candidate], now - 1).status).toBe("expired");
  expect(detectGpsZone(inside, [candidate, { ...candidate, code: "SMR" }], now).status).toBe("overlap");
});
