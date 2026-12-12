import { describe, expect, test } from "bun:test";
import { createPoskoClosureAlert, detectDisasterAlert } from "../utils/disasterAlert";
import type {
  LocationCheckResponse,
  UnifiedHazardSnapshot,
} from "../types/models";

function makeSnapshot(statusLevel: number, vonaColor: string | null): UnifiedHazardSnapshot {
  return {
    snapshot_id: "snap-1",
    region_id: "merapi",
    generated_at: "2026-12-12T00:00:00Z",
    source: "MAGMA Indonesia (PVMBG)",
    volcano_summary: {
      ga_code: "MER",
      smithsonian_id: 263250,
      name: "Merapi",
      status_level: statusLevel,
      status_label: statusLevel >= 4 ? "Level IV (Awas)" : statusLevel === 3 ? "Level III (Siaga)" : "Level II (Waspada)",
      vona_color: vonaColor,
      last_var_noticenumber: null,
      official_recommendations: [],
    },
    hazard_polygons: { type: "FeatureCollection", features: [] },
    advisories_and_press: { visual_cameras: [], press_releases: [] },
  };
}

function makeKrbLocationCheck(): LocationCheckResponse {
  return {
    lat: -7.54,
    lng: 110.446,
    kab_kota: "Sleman",
    provinsi: "DI Yogyakarta",
    official_krb: {
      namobj: "KRB III Merapi",
      remark: "Kawasan Rawan Bencana III",
      indga: 3,
    },
    provisional_advisory: null,
    ground_movement: null,
    earthquake: null,
    tsunami: null,
    nearest_shelter: null,
  };
}

describe("Offline Disaster Alert Detection", () => {
  test("prioritizes official KRB location over PVMBG summary when no simulation is active", () => {
    const alert = detectDisasterAlert({
      regionName: "G. Merapi",
      snapshot: makeSnapshot(3, "ORANGE"),
      locationCheck: makeKrbLocationCheck(),
      isOffline: true,
    });

    expect(alert).not.toBeNull();
    expect(alert?.source).toBe("zone");
    expect(alert?.timestamp).toBe(makeSnapshot(3, "ORANGE").generated_at);
    expect(detectDisasterAlert({
      regionName: "Merapi", snapshot: null,
      locationCheck: makeKrbLocationCheck(), isOffline: true,
    })?.timestamp).toBeNull();
    expect(alert?.severity).toBe("critical");
  });

  test("detects PVMBG Level III/IV or VONA RED/ORANGE when outside KRB", () => {
    const alert = detectDisasterAlert({
      regionName: "G. Semeru",
      snapshot: makeSnapshot(3, "ORANGE"),
      locationCheck: null,
      isOffline: false,
    });

    expect(alert).not.toBeNull();
    expect(alert?.source).toBe("pvmbg");
    expect(alert?.severity).toBe("warning");
    expect(alert?.offline).toBe(false);
  });

  test("automatic refresh deduplicates reports and preserves new notices and escalations", () => {
    const snapshot = makeSnapshot(3, "ORANGE");
    snapshot.volcano_summary.last_var_noticenumber = "var-1";
    snapshot.volcano_summary.vona_notice_id = "vona-1";

    const alertFor = (nextSnapshot: UnifiedHazardSnapshot) => detectDisasterAlert({
      regionName: "G. Merapi",
      snapshot: nextSnapshot,
      locationCheck: null,
      isOffline: false,
    });
    const initial = alertFor(snapshot);
    const refreshed = {
      ...snapshot,
      snapshot_id: "snap-2",
      generated_at: "2026-12-12T00:10:00Z",
    };

    expect(initial?.severity).toBe("warning");
    expect(alertFor(refreshed)?.id).toBe(initial?.id);
    expect(alertFor({
      ...refreshed,
      volcano_summary: { ...snapshot.volcano_summary, last_var_noticenumber: "var-2" },
    })?.id).not.toBe(initial?.id);
    expect(alertFor({
      ...refreshed,
      volcano_summary: { ...snapshot.volcano_summary, vona_notice_id: "vona-2" },
    })?.id).not.toBe(initial?.id);

    const escalation = alertFor({
      ...refreshed,
      volcano_summary: { ...snapshot.volcano_summary, status_level: 4 },
    });
    expect(escalation?.severity).toBe("critical");
    expect(escalation?.id).not.toBe(initial?.id);
  });

  test("returns null when conditions are normal", () => {
    const alert = detectDisasterAlert({
      regionName: "G. Merapi",
      snapshot: makeSnapshot(2, "YELLOW"),
      locationCheck: null,
      isOffline: true,
    });

    expect(alert).toBeNull();
  });

  test("createPoskoClosureAlert creates critical offline posko alert", () => {
    const alert = createPoskoClosureAlert("G. Merapi", 2, true);
    expect(alert.source).toBe("posko");
    expect(alert.severity).toBe("critical");
    expect(alert.offline).toBe(true);
    expect(alert.body).toContain("2 ruas");
  });
});
