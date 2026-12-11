import { db, getMeta, setMeta } from "../db/database";
import { mergePoskoUpdates, type PoskoUpdate } from "./updates";

export async function readPoskoUpdates(scopeKey: string): Promise<PoskoUpdate[]> {
  return await getMeta<PoskoUpdate[]>(scopeKey) ?? [];
}

export function savePoskoUpdates(scopeKey: string, updates: readonly PoskoUpdate[]): Promise<number> {
  return db.transaction("rw", db.appMeta, async () => {
    const saved = mergePoskoUpdates(await readPoskoUpdates(scopeKey), updates);
    if (saved.changed > 0) await setMeta(scopeKey, saved.records);
    return saved.changed;
  });
}
