import { formatTimestampId } from "../utils/format";

export function HazardCredit({ updatedAt, catalog = false }: {
  updatedAt: string | null;
  catalog?: boolean;
}) {
  const valid = updatedAt && Number.isFinite(Date.parse(updatedAt));
  return (
    <aside aria-label="Sumber informasi kebencanaan"
      className="shrink-0 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 py-1 text-center text-xs leading-4 text-[var(--ink-primary)]">
      <strong>MAGMA Indonesia, PVMBG</strong>
      {" · "}{catalog ? "Katalog" : "Data aplikasi"} diperbarui{" "}
      {valid ? formatTimestampId(updatedAt) : "(waktu belum tersedia)"}
      {" · "}<span>SIGAP-Rute bukan kanal peringatan resmi PVMBG.</span>
    </aside>
  );
}
