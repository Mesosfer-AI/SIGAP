import { expect, test } from "bun:test";
import type { CandidateShelterRoute, RouteStep } from "../types/models";
import { isWithinNavigationBounds, navigationProgress } from "../routing/navigationProgress";

test("GPS progress advances to the next maneuver along the route", () => {
  const route: Pick<CandidateShelterRoute, "geometry" | "steps"> = {
    geometry: { type: "LineString", coordinates: [[110, -7], [110.001, -7], [110.001, -7.001]] },
    steps: [],
  };
  const step = (maneuver: RouteStep["maneuver"], coordinateIndex: number): RouteStep => ({
    maneuver, coordinateIndex, location: route.geometry.coordinates[coordinateIndex],
    roadName: "Jalan Lokal", instruction: "", distanceM: 0, durationSec: 0, traversesSoftPenalty: false,
  });
  route.steps = [step("depart", 0), step("right", 1), step("arrive", 2)];

  const first = navigationProgress(route, [110.0005, -7]);
  expect(first.step?.maneuver).toBe("right");
  expect(first.nextDistanceM).toBeGreaterThan(50);
  const second = navigationProgress(route, [110.001, -7.0005]);
  expect(second.step?.maneuver).toBe("arrive");
  expect(second.nextDistanceM).toBeGreaterThan(50);
  expect(navigationProgress(route, [110.002, -7.0005]).nearestDistanceM).toBeGreaterThan(100);
});

test("a nearby crossing does not skip ahead to a later leg", () => {
  const route: Pick<CandidateShelterRoute, "geometry" | "steps"> = {
    geometry: { type: "LineString", coordinates: [
      [110, -7], [110.001, -7], [110.001, -7.001],
      [110.0005, -7.001], [110.0005, -6.999],
    ] },
    steps: [],
  };
  const crossing: [number, number] = [110.0005, -7.00003];
  const prior = navigationProgress(route, [110.0004, -7]).positionAlongRouteM;
  expect(navigationProgress(route, crossing).positionAlongRouteM).toBeGreaterThan(300);
  const continuous = navigationProgress(route, crossing, prior);
  expect(continuous.positionAlongRouteM).toBeLessThan(100);
  expect(continuous.nearestDistanceM).toBeLessThan(1);
  expect(navigationProgress(route, [110.0005, -7.0004], prior).positionAlongRouteM).toBeGreaterThan(300);
});

test("navigation coverage includes its boundary and rejects distant GPS positions", () => {
  const merapi = [110.1, -7.85, 110.75, -7.25] as const;
  expect(isWithinNavigationBounds({ lng: 110.1, lat: -7.25 }, merapi)).toBe(true);
  expect(isWithinNavigationBounds({ lng: 106.82, lat: -6.18 }, merapi)).toBe(false);
});
