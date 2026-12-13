import { formatTimestampId } from "../utils/format";

export function HazardCredit({ updatedAt, catalog = false }: {
  updatedAt: string | null;
  catalog?: boolean;
}) {
  const valid = updatedAt && Number.isFinite(Date.parse(updatedAt));
  return (
    <aside
      aria-label="Sumber informasi kebencanaan"
      className="shrink-0 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-1 text-center text-[11px] leading-4 text-[var(--ink-secondary)]"
    >
      <strong className="text-[var(--ink-primary)]">MAGMA PVMBG</strong>
      {" · "}
      {valid
        ? `${catalog ? "Katalog " : ""}${formatTimestampId(updatedAt)}`
        : "Update belum tersedia"}
      {" · "}
      <span>Bukan kanal resmi.</span>
    </aside>
  );
}
