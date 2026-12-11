import type {
  LocationCheckResponse,
  SimulationScenario,
  UnifiedHazardSnapshot,
} from "../types/models";

export type DisasterAlertSeverity = "critical" | "warning";
export type DisasterAlertSource = "pvmbg" | "posko" | "simulator" | "zone" | "test";

export interface DisasterAlertEvent {
  id: string;
  severity: DisasterAlertSeverity;
  title: string;
  body: string;
  source: DisasterAlertSource;
  timestamp: string;
  offline: boolean;
}

export function detectDisasterAlert(params: {
  regionName: string;
  snapshot: UnifiedHazardSnapshot | null;
  locationCheck: LocationCheckResponse | null;
  activeScenarios: SimulationScenario[];
  isOffline: boolean;
}): DisasterAlertEvent | null {
  const { regionName, snapshot, locationCheck, activeScenarios, isOffline } = params;
  const nowIso = new Date().toISOString();

  if (activeScenarios.length > 0) {
    const latest = activeScenarios[activeScenarios.length - 1];
    const firstAction = latest.hazard_polygons.features[0]?.properties?.routing_action;
    const severity: DisasterAlertSeverity =
      firstAction === "SOFT_PENALTY" ? "warning" : "critical";
    return {
      id: `sim-${latest.scenario_id}`,
      severity,
      title: `Peringatan Simulasi Bencana (${regionName}): ${latest.title}`,
      body: latest.description,
      source: "simulator",
      timestamp: nowIso,
      offline: isOffline,
    };
  }

  if (locationCheck?.official_krb) {
    const zoneName =
      locationCheck.official_krb.remark ||
      locationCheck.official_krb.namobj ||
      `KRB Indeks ${locationCheck.official_krb.indga ?? "-"}`;
    return {
      id: `krb-${regionName}-${zoneName}`,
      severity: "critical",
      title: `Posisi di Zona Rawan Bencana (${regionName})`,
      body: `Lokasi Anda terdeteksi berada di dalam ${zoneName}. Segera aktifkan navigasi evakuasi menuju TES terdekat.`,
      source: "zone",
      timestamp: nowIso,
      offline: isOffline,
    };
  }

  const volcano = snapshot?.volcano_summary;
  if (volcano) {
    const vonaColor = volcano.vona_color?.toUpperCase() ?? null;
    const isHighAlert =
      volcano.status_level >= 3 || vonaColor === "RED" || vonaColor === "ORANGE";

    if (isHighAlert) {
      const severity: DisasterAlertSeverity =
        volcano.status_level >= 4 || vonaColor === "RED" ? "critical" : "warning";
      return {
        id: `pvmbg-${snapshot.snapshot_id}-${volcano.status_level}-${vonaColor ?? "none"}`,
        severity,
        title: `Status Darurat ${regionName}: ${volcano.status_label}`,
        body:
          vonaColor
            ? `Peringatan resmi MAGMA PVMBG aktif (VONA ${vonaColor}). Siapkan paket offline dan ikuti jalur evakuasi aman.`
            : "Peringatan resmi MAGMA PVMBG aktif. Pantau arah jalur evakuasi dan titik TES terdekat.",
        source: "pvmbg",
        timestamp: snapshot.generated_at || nowIso,
        offline: isOffline,
      };
    }
  }

  return null;
}

export function createPoskoClosureAlert(
  regionName: string,
  closedCount: number,
  isOffline: boolean,
): DisasterAlertEvent {
  return {
    id: `posko-closed-${regionName}-${closedCount}-${Date.now()}`,
    severity: "critical",
    title: `Penutupan Ruas Jalan Posko (${regionName})`,
    body: `${closedCount} ruas jalur evakuasi ditutup oleh Posko BPBD. Mesin rute otomatis mengalihkan jalur ke rute aman.`,
    source: "posko",
    timestamp: new Date().toISOString(),
    offline: isOffline,
  };
}

export function getNotificationPermission(): NotificationPermission | "unsupported" {
  if (typeof window === "undefined" || typeof Notification === "undefined") {
    return "unsupported";
  }
  return Notification.permission;
}

export async function requestDisasterNotificationPermission(): Promise<
  NotificationPermission | "unsupported"
> {
  if (typeof window === "undefined" || typeof Notification === "undefined") {
    return "unsupported";
  }
  if (Notification.permission === "granted" || Notification.permission === "denied") {
    return Notification.permission;
  }
  try {
    return await Notification.requestPermission();
  } catch {
    return Notification.permission;
  }
}

export function playOfflineAlertTone(severity: DisasterAlertSeverity): void {
  if (typeof window === "undefined") {
    return;
  }
  const AudioCtx =
    window.AudioContext ||
    (window as Window & { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
  if (!AudioCtx) {
    return;
  }

  try {
    const ctx = new AudioCtx();
    const now = ctx.currentTime;
    const freqs = severity === "critical" ? [880, 660, 880] : [660, 520];
    freqs.forEach((freq, idx) => {
      const osc = ctx.createOscillator();
      const gain = ctx.createGain();
      osc.type = "triangle";
      osc.frequency.setValueAtTime(freq, now + idx * 0.18);
      gain.gain.setValueAtTime(0.08, now + idx * 0.18);
      gain.gain.exponentialRampToValueAtTime(0.001, now + idx * 0.18 + 0.15);
      osc.connect(gain);
      gain.connect(ctx.destination);
      osc.start(now + idx * 0.18);
      osc.stop(now + idx * 0.18 + 0.16);
    });
    window.setTimeout(() => {
      void ctx.close().catch(() => undefined);
    }, freqs.length * 200 + 150);
  } catch {
    // Ignore autoplay restriction before user gesture.
  }
}

export function triggerOfflineVibration(severity: DisasterAlertSeverity): void {
  if (typeof navigator === "undefined" || typeof navigator.vibrate !== "function") {
    return;
  }
  try {
    navigator.vibrate(severity === "critical" ? [250, 120, 250, 120, 350] : [200, 100, 200]);
  } catch {
    // Ignore restricted vibration APIs.
  }
}

export async function dispatchLocalDisasterNotification(
  alert: DisasterAlertEvent,
  options?: { playAudio?: boolean },
): Promise<{ notified: boolean; channel: "sw" | "window" | "in-app" }> {
  triggerOfflineVibration(alert.severity);
  if (options?.playAudio !== false) {
    playOfflineAlertTone(alert.severity);
  }

  if (typeof window === "undefined" || typeof Notification === "undefined") {
    return { notified: false, channel: "in-app" };
  }

  if (Notification.permission !== "granted") {
    return { notified: false, channel: "in-app" };
  }

  const notifOptions: NotificationOptions = {
    body: alert.body,
    tag: alert.id,
    icon: "/icons/sigap-icon.svg",
    requireInteraction: alert.severity === "critical",
  };

  try {
    if ("serviceWorker" in navigator) {
      const registration = await navigator.serviceWorker.ready;
      if (registration && typeof registration.showNotification === "function") {
        await registration.showNotification(alert.title, notifOptions);
        return { notified: true, channel: "sw" };
      }
    }
  } catch {
    // Fall back to standard Window Notification below.
  }

  try {
    new Notification(alert.title, notifOptions);
    return { notified: true, channel: "window" };
  } catch {
    return { notified: false, channel: "in-app" };
  }
}
