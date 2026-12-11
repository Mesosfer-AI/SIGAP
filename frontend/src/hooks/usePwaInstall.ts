import { useCallback, useEffect, useMemo, useState } from "react";

export interface BeforeInstallPromptEvent extends Event {
  readonly platforms: string[];
  readonly userChoice: Promise<{
    outcome: "accepted" | "dismissed";
    platform: string;
  }>;
  prompt(): Promise<void>;
}

export type InstallOutcome = "idle" | "accepted" | "dismissed" | "manual";
export type PromptInstallResult = "accepted" | "dismissed" | "manual" | "installed";

export interface UsePwaInstallResult {
  isStandalone: boolean;
  isInstalled: boolean;
  canPrompt: boolean;
  installing: boolean;
  isIos: boolean;
  installOutcome: InstallOutcome;
  promptInstall: () => Promise<PromptInstallResult>;
}

let earlyDeferredPrompt: BeforeInstallPromptEvent | null = null;
let earlyAppInstalled = false;

if (typeof window !== "undefined") {
  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    earlyDeferredPrompt = event as BeforeInstallPromptEvent;
  });
  window.addEventListener("appinstalled", () => {
    earlyAppInstalled = true;
    earlyDeferredPrompt = null;
  });
}

export function isIosUserAgent(userAgent: string): boolean {
  return /iPhone|iPad|iPod/i.test(userAgent);
}

export function isStandaloneDisplayMode(
  matchMediaFn?: (query: string) => { matches: boolean },
  navigatorStandalone?: boolean,
): boolean {
  if (navigatorStandalone === true) {
    return true;
  }
  if (typeof matchMediaFn === "function") {
    return Boolean(matchMediaFn("(display-mode: standalone)").matches);
  }
  return false;
}

export async function resolveInstallAction(params: {
  isInstalled: boolean;
  deferredPrompt: BeforeInstallPromptEvent | null;
}): Promise<{
  result: PromptInstallResult;
  outcome: InstallOutcome;
  clearPrompt: boolean;
}> {
  if (params.isInstalled) {
    return {
      result: "installed",
      outcome: "accepted",
      clearPrompt: true,
    };
  }

  if (params.deferredPrompt) {
    try {
      await params.deferredPrompt.prompt();
      const choice = await params.deferredPrompt.userChoice;
      return {
        result: choice.outcome,
        outcome: choice.outcome,
        clearPrompt: true,
      };
    } catch {
      return {
        result: "manual",
        outcome: "manual",
        clearPrompt: true,
      };
    }
  }

  return {
    result: "manual",
    outcome: "manual",
    clearPrompt: false,
  };
}

export function readCurrentStandalone(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  const nav = window.navigator as Navigator & { standalone?: boolean };
  const matchMediaFn =
    typeof window.matchMedia === "function" ? window.matchMedia.bind(window) : undefined;
  return isStandaloneDisplayMode(matchMediaFn, nav.standalone);
}

export function usePwaInstall(): UsePwaInstallResult {
  const [deferredPrompt, setDeferredPrompt] = useState<BeforeInstallPromptEvent | null>(
    () => earlyDeferredPrompt,
  );
  const [isStandalone, setIsStandalone] = useState<boolean>(() => readCurrentStandalone());
  const [appInstalled, setAppInstalled] = useState<boolean>(() => earlyAppInstalled);
  const [installOutcome, setInstallOutcome] = useState<InstallOutcome>("idle");
  const [installing, setInstalling] = useState<boolean>(false);

  const isIos = useMemo(() => {
    if (typeof navigator === "undefined") {
      return false;
    }
    return isIosUserAgent(navigator.userAgent);
  }, []);

  useEffect(() => {
    if (typeof window === "undefined") {
      return;
    }

    if (earlyDeferredPrompt && !deferredPrompt) {
      setDeferredPrompt(earlyDeferredPrompt);
    }
    if (earlyAppInstalled && !appInstalled) {
      setAppInstalled(true);
    }

    const handleBeforeInstallPrompt = (event: Event) => {
      event.preventDefault();
      const promptEvent = event as BeforeInstallPromptEvent;
      earlyDeferredPrompt = promptEvent;
      setDeferredPrompt(promptEvent);
    };

    const handleAppInstalled = () => {
      earlyAppInstalled = true;
      earlyDeferredPrompt = null;
      setAppInstalled(true);
      setDeferredPrompt(null);
      setInstallOutcome("accepted");
    };

    window.addEventListener("beforeinstallprompt", handleBeforeInstallPrompt);
    window.addEventListener("appinstalled", handleAppInstalled);

    let mediaQuery: MediaQueryList | null = null;
    const handleDisplayModeChange = (event: MediaQueryListEvent) => {
      setIsStandalone(event.matches || readCurrentStandalone());
    };

    if (typeof window.matchMedia === "function") {
      mediaQuery = window.matchMedia("(display-mode: standalone)");
      mediaQuery.addEventListener("change", handleDisplayModeChange);
    }

    return () => {
      window.removeEventListener("beforeinstallprompt", handleBeforeInstallPrompt);
      window.removeEventListener("appinstalled", handleAppInstalled);
      if (mediaQuery) {
        mediaQuery.removeEventListener("change", handleDisplayModeChange);
      }
    };
  }, []);

  const isInstalled = isStandalone || appInstalled;
  const canPrompt = (deferredPrompt ?? earlyDeferredPrompt) !== null && !isInstalled;

  const promptInstall = useCallback(async (): Promise<PromptInstallResult> => {
    if (isInstalled) {
      setInstallOutcome("accepted");
      return "installed";
    }

    let promptToUse = deferredPrompt ?? earlyDeferredPrompt;
    if (!promptToUse && typeof window !== "undefined") {
      setInstalling(true);
      promptToUse = await new Promise<BeforeInstallPromptEvent | null>((resolve) => {
        let settled = false;
        const finish = (ev: BeforeInstallPromptEvent | null) => {
          if (settled) return;
          settled = true;
          window.removeEventListener("beforeinstallprompt", onPrompt);
          window.clearTimeout(timer);
          resolve(ev);
        };
        const onPrompt = (event: Event) => {
          event.preventDefault();
          const promptEvent = event as BeforeInstallPromptEvent;
          earlyDeferredPrompt = promptEvent;
          setDeferredPrompt(promptEvent);
          finish(promptEvent);
        };
        const timer = window.setTimeout(() => finish(earlyDeferredPrompt), 2000);
        window.addEventListener("beforeinstallprompt", onPrompt);
      });
      setInstalling(false);
    }

    const action = await resolveInstallAction({
      isInstalled,
      deferredPrompt: promptToUse,
    });
    setInstallOutcome(action.outcome);
    if (action.clearPrompt) {
      earlyDeferredPrompt = null;
      setDeferredPrompt(null);
    }
    return action.result;
  }, [deferredPrompt, isInstalled]);

  return {
    isStandalone,
    isInstalled,
    canPrompt,
    installing,
    isIos,
    installOutcome,
    promptInstall,
  };
}
