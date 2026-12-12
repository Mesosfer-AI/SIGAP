// Warn after the BFF's snapshot cache lifetime, roughly two scheduled syncs.
// This measures when the snapshot was built. The age of upstream reports can differ.
export const SNAPSHOT_MAX_AGE_MS = 10 * 60 * 1000;

export function getSnapshotFreshness(
  generatedAt: string | null,
  now = Date.now(),
): "recent" | "stale" | "unavailable" {
  const generatedAtMs = generatedAt === null ? NaN : Date.parse(generatedAt);
  if (!Number.isFinite(generatedAtMs) || generatedAtMs - now > SNAPSHOT_MAX_AGE_MS) {
    return "unavailable";
  }
  return now - generatedAtMs >= SNAPSHOT_MAX_AGE_MS ? "stale" : "recent";
}
