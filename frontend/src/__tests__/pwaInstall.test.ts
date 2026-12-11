import { describe, expect, test } from "bun:test";
import {
  isIosUserAgent,
  isStandaloneDisplayMode,
  resolveInstallAction,
  type BeforeInstallPromptEvent,
} from "../hooks/usePwaInstall";

function createMockPromptEvent(outcome: "accepted" | "dismissed"): BeforeInstallPromptEvent {
  let promptCalls = 0;
  return {
    platforms: ["web"],
    userChoice: Promise.resolve({ outcome, platform: "web" }),
    prompt: async () => {
      promptCalls += 1;
      void promptCalls;
    },
  } as unknown as BeforeInstallPromptEvent;
}

describe("PWA install helper logic", () => {
  test("isIosUserAgent detects iPhone, iPad, and iPod user agents", () => {
    expect(isIosUserAgent("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X)")).toBe(true);
    expect(isIosUserAgent("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)")).toBe(true);
    expect(isIosUserAgent("Mozilla/5.0 (iPod touch; CPU iPhone OS 15_0 like Mac OS X)")).toBe(true);
    expect(isIosUserAgent("Mozilla/5.0 (Linux; Android 14; Pixel 8)")).toBe(false);
    expect(isIosUserAgent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)")).toBe(false);
  });

  test("isStandaloneDisplayMode checks navigator.standalone and matchMedia", () => {
    expect(isStandaloneDisplayMode(undefined, true)).toBe(true);
    expect(
      isStandaloneDisplayMode((query) => ({ matches: query === "(display-mode: standalone)" }), false),
    ).toBe(true);
    expect(isStandaloneDisplayMode(() => ({ matches: false }), false)).toBe(false);
    expect(isStandaloneDisplayMode(undefined, undefined)).toBe(false);
  });

  test("resolveInstallAction returns 'installed' when already installed", async () => {
    const promptEvent = createMockPromptEvent("accepted");
    const res = await resolveInstallAction({
      isInstalled: true,
      deferredPrompt: promptEvent,
    });
    expect(res).toEqual({
      result: "installed",
      outcome: "accepted",
      clearPrompt: true,
    });
  });

  test("resolveInstallAction calls prompt and clears deferredPrompt when accepted", async () => {
    let prompted = false;
    const promptEvent = {
      platforms: ["web"],
      userChoice: Promise.resolve({ outcome: "accepted" as const, platform: "web" }),
      prompt: async () => {
        prompted = true;
      },
    } as unknown as BeforeInstallPromptEvent;

    const res = await resolveInstallAction({
      isInstalled: false,
      deferredPrompt: promptEvent,
    });
    expect(prompted).toBe(true);
    expect(res).toEqual({
      result: "accepted",
      outcome: "accepted",
      clearPrompt: true,
    });
  });

  test("resolveInstallAction clears deferredPrompt when user dismisses", async () => {
    const promptEvent = createMockPromptEvent("dismissed");
    const res = await resolveInstallAction({
      isInstalled: false,
      deferredPrompt: promptEvent,
    });
    expect(res).toEqual({
      result: "dismissed",
      outcome: "dismissed",
      clearPrompt: true,
    });
  });

  test("resolveInstallAction falls back to 'manual' when prompt throws", async () => {
    const promptEvent = {
      platforms: ["web"],
      userChoice: Promise.resolve({ outcome: "accepted" as const, platform: "web" }),
      prompt: async () => {
        throw new Error("InvalidStateError");
      },
    } as unknown as BeforeInstallPromptEvent;

    const res = await resolveInstallAction({
      isInstalled: false,
      deferredPrompt: promptEvent,
    });
    expect(res).toEqual({
      result: "manual",
      outcome: "manual",
      clearPrompt: true,
    });
  });

  test("resolveInstallAction falls back to 'manual' when deferredPrompt is null", async () => {
    const res = await resolveInstallAction({
      isInstalled: false,
      deferredPrompt: null,
    });
    expect(res).toEqual({
      result: "manual",
      outcome: "manual",
      clearPrompt: false,
    });
  });
});
