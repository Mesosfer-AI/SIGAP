import { useCallback, useEffect, useRef, useState } from "react";
import {
  dispatchLocalDisasterNotification,
  getNotificationPermission,
  requestDisasterNotificationPermission,
  type DisasterAlertEvent,
} from "../utils/disasterAlert";

export interface UseDisasterAlertsResult {
  permission: NotificationPermission | "unsupported";
  activeAlert: DisasterAlertEvent | null;
  notifyDisaster: (alert: DisasterAlertEvent, force?: boolean) => void;
  dismissAlert: () => void;
}

export function useDisasterAlerts(): UseDisasterAlertsResult {
  const [permission, setPermission] = useState<NotificationPermission | "unsupported">(
    () => getNotificationPermission(),
  );
  const [activeAlert, setActiveAlert] = useState<DisasterAlertEvent | null>(null);
  const seenAlertIdsRef = useRef<Set<string>>(new Set());

  useEffect(() => {
    if (typeof window === "undefined" || permission !== "default") {
      return;
    }

    let handled = false;
    const requestOnce = () => {
      if (handled) {
        return;
      }
      handled = true;
      window.removeEventListener("pointerdown", requestOnce);
      window.removeEventListener("keydown", requestOnce);
      void requestDisasterNotificationPermission().then((nextPermission) => {
        setPermission(nextPermission);
      });
    };

    window.addEventListener("pointerdown", requestOnce, { once: true });
    window.addEventListener("keydown", requestOnce, { once: true });

    return () => {
      window.removeEventListener("pointerdown", requestOnce);
      window.removeEventListener("keydown", requestOnce);
    };
  }, [permission]);

  const notifyDisaster = useCallback((alert: DisasterAlertEvent, force = false) => {
    if (!force && seenAlertIdsRef.current.has(alert.id)) {
      return;
    }
    seenAlertIdsRef.current.add(alert.id);
    setActiveAlert(alert);
    void dispatchLocalDisasterNotification(alert, { playAudio: true });
  }, []);

  const dismissAlert = useCallback(() => {
    setActiveAlert(null);
  }, []);

  return {
    permission,
    activeAlert,
    notifyDisaster,
    dismissAlert,
  };
}
