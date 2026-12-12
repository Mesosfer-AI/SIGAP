import { useState, type FormEvent } from "react";
import { isInIndonesiaBbox } from "../routing/geometry";
import type {
  OutboxReport,
  ReportCategory,
  VolunteerReport,
} from "../types/models";
import {
  CATEGORY_LABELS,
  REPORT_CATEGORIES,
  formatCoords,
  formatTimestampId,
} from "../utils/format";
import {
  GpsTargetIcon,
  HazardTriangleIcon,
  VolunteerBarrierIcon,
} from "./Icons";

export interface VolunteerReportPanelProps {
  regionId: string;
  isOffline: boolean;
  userLocation: { lat: number; lng: number; label: string } | null;
  reportPin: { lat: number; lng: number } | null;
  outboxReports: OutboxReport[];
  serverReports: VolunteerReport[];
  submitting: boolean;
  syncing: boolean;
  feedback: { kind: "success" | "error"; message: string } | null;
  onUseCurrentLocationForPin: () => void;
  onSubmitReport: (category: ReportCategory, note: string) => Promise<boolean>;
  onSyncNow: () => void;
  onDeleteLocalReport: (localId: string) => void;
}

export function VolunteerReportPanel({
  regionId,
  isOffline,
  userLocation,
  reportPin,
  outboxReports,
  serverReports,
  submitting,
  syncing,
  feedback,
  onUseCurrentLocationForPin,
  onSubmitReport,
  onSyncNow,
  onDeleteLocalReport,
}: VolunteerReportPanelProps) {
  const [category, setCategory] = useState<ReportCategory>("longsor");
  const [note, setNote] = useState("");
  const [validationError, setValidationError] = useState<string | null>(null);

  const inIndonesia = reportPin !== null && isInIndonesiaBbox(reportPin.lat, reportPin.lng);
  const pendingCount = outboxReports.filter((r) => r.sync_status !== "synced").length;

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setValidationError(null);

    if (!reportPin) {
      setValidationError("Pilih titik hambatan di peta sebelum mengirim laporan.");
      return;
    }

    if (!inIndonesia) {
      setValidationError(
        "Koordinat pin berada di luar batas wilayah Indonesia (lat -11.5..6.5, lng 94.5..141.5).",
      );
      return;
    }

    const ok = await onSubmitReport(category, note.trim());
    if (ok) {
      setNote("");
    }
  };

  const regionServerOnly = serverReports.filter(
    (srv) =>
      srv.region_id === regionId &&
      !outboxReports.some((local) => local.local_id === srv.local_id),
  );

  return (
    <section aria-label="Formulir Laporan Jalan Terputus Relawan" className="space-y-4 p-4">
      <div>
        <h2 className="text-sm font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
          Lapor Hambatan Jalan (Relawan)
        </h2>
        <p className="mt-1 text-xs text-[var(--ink-secondary)]">
          Blokir lokal radius 100 m langsung aktif pada mesin routing perangkat ini.
        </p>
      </div>

      <div
        role="status"
        className={`rounded-[6px] border p-3 text-xs font-bold ${
          isOffline
            ? "border-[var(--caution)] bg-[var(--caution-bg)] text-[var(--caution)]"
            : "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
        }`}
      >
        {isOffline
          ? "OFFLINE: blokir rute lokal instan & simpan ke antrean IndexedDB untuk sinkronisasi otomatis saat sinyal pulih."
          : "ONLINE: langsung kirim ke BFF & aktifkan blokir rute lokal 100 m."}
      </div>

      <form onSubmit={handleSubmit} className="space-y-4">
        <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3">
          <div className="flex items-center justify-between gap-2">
            <div>
              <p className="text-[11px] font-bold uppercase tracking-wide text-[var(--ink-secondary)]">
                Koordinat Pin Hambatan
              </p>
              <p role="status" className="font-telemetry text-xs font-extrabold text-[var(--ink-primary)]">
                {reportPin ? formatCoords(reportPin.lat, reportPin.lng) : "Belum dipilih"}
              </p>
            </div>
            <button
              type="button"
              onClick={onUseCurrentLocationForPin}
              disabled={!userLocation}
              className="inline-flex min-h-[44px] items-center gap-2 rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] disabled:opacity-60"
            >
              <GpsTargetIcon size={14} />
              <span>Gunakan Posisi Saya</span>
            </button>
          </div>

          <p className="text-[11px] text-[var(--ink-secondary)]">
            Pilih titik hambatan di peta.
          </p>

          {reportPin && !inIndonesia && (
            <p role="alert" className="text-xs font-bold text-[var(--danger)]">
              Koordinat di luar batas wilayah Indonesia. Pindahkan pin ke wilayah Merapi atau
              Semeru.
            </p>
          )}
        </div>

        <fieldset className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4">
          <legend className="px-1 text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
            Kategori Hambatan Jalan
          </legend>
          <div className="mt-2 grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {REPORT_CATEGORIES.map((cat) => {
              const checked = category === cat;
              return (
                <label
                  key={cat}
                  className={`flex min-h-[44px] items-center gap-2 rounded-[4px] border px-2.5 py-2 text-xs font-bold ${
                    checked
                      ? "border-2 border-[var(--border-strong)] bg-[var(--caution-bg)] text-[var(--caution)]"
                      : "border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--ink-primary)]"
                  }`}
                >
                  <input
                    type="radio"
                    name="report-category"
                    value={cat}
                    checked={checked}
                    onChange={() => setCategory(cat)}
                    className="h-4 w-4 accent-[var(--caution)]"
                  />
                  <span>{CATEGORY_LABELS[cat]}</span>
                </label>
              );
            })}
          </div>
        </fieldset>

        <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-2">
          <div className="flex items-center justify-between">
            <label
              htmlFor="report-note"
              className="text-xs font-extrabold text-[var(--ink-primary)]"
            >
              Catatan Lapangan (Opsional)
            </label>
            <span className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
              {note.length}/500
            </span>
          </div>
          <textarea
            id="report-note"
            rows={3}
            maxLength={500}
            value={note}
            onChange={(e) => setNote(e.target.value)}
            placeholder="Contoh: Material batu dan lumpur menutup penuh kedua lajur dekat jembatan."
            className="w-full rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-2.5 text-xs text-[var(--ink-primary)] placeholder:text-[var(--ink-secondary)]"
          />
        </div>

        <div className="hazard-tier-soft rounded-[6px] p-3 text-xs">
          <div className="flex items-start gap-2">
            <HazardTriangleIcon size={16} className="mt-0.5 shrink-0" />
            <p className="font-extrabold">
              Laporan Relawan (Belum Terverifikasi PVMBG): ditampilkan terpisah dari zona KRB
              resmi untuk kewaspadaan lapangan.
            </p>
          </div>
        </div>

        {validationError && (
          <p role="alert" className="text-xs font-bold text-[var(--danger)]">
            {validationError}
          </p>
        )}

        {feedback && (
          <div
            role={feedback.kind === "error" ? "alert" : "status"}
            className={`rounded-[6px] border p-3 text-xs font-bold ${
              feedback.kind === "error"
                ? "border-[var(--danger)] bg-[var(--danger-bg)] text-[var(--danger)]"
                : "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
            }`}
          >
            {feedback.message}
          </div>
        )}

        <button
          type="submit"
          disabled={submitting || !inIndonesia}
          className="mt-1 flex min-h-[48px] w-full items-center justify-center gap-2.5 rounded-[6px] border-2 border-[var(--border-strong)] bg-[var(--cta-caution)] px-4 text-sm font-extrabold text-[var(--cta-ink)] disabled:opacity-55"
        >
          <VolunteerBarrierIcon size={18} />
          <span>{submitting ? "Menyimpan Blokir..." : "Blokir Jalur & Simpan Laporan"}</span>
        </button>
      </form>

      <div className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-surface)] p-4 space-y-3">
        <div className="flex items-center justify-between gap-2">
          <div>
            <h3 className="text-xs font-extrabold uppercase tracking-wide text-[var(--ink-primary)]">
              Antrean Outbox & Laporan Aktif ({outboxReports.length + regionServerOnly.length})
            </h3>
            {pendingCount > 0 && (
              <p className="font-telemetry text-[11px] font-bold text-[var(--caution)]">
                {pendingCount} laporan menunggu sinkronisasi
              </p>
            )}
          </div>
          <button
            type="button"
            disabled={isOffline || syncing || pendingCount === 0}
            onClick={onSyncNow}
            className="inline-flex min-h-[44px] shrink-0 items-center rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3.5 text-xs font-bold text-[var(--ink-primary)] disabled:opacity-50"
          >
            {syncing ? "Menyinkronkan..." : "Sinkronkan Sekarang"}
          </button>
        </div>

        {outboxReports.length === 0 && regionServerOnly.length === 0 ? (
          <p className="rounded-[4px] bg-[var(--bg-elevated)] p-2.5 text-xs text-[var(--ink-secondary)]">
            Belum ada laporan jalan terputus pada kawasan ini.
          </p>
        ) : (
          <ul className="space-y-2">
            {outboxReports.map((item) => (
              <li
                key={item.local_id}
                className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-2.5 text-xs space-y-1.5"
              >
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="font-extrabold text-[var(--ink-primary)]">
                      {CATEGORY_LABELS[item.category]}
                    </p>
                    <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                      {formatCoords(item.lat, item.lng)} · {formatTimestampId(item.reported_at)}
                    </p>
                  </div>
                  <span
                    className={`shrink-0 rounded-[4px] border px-2 py-0.5 text-[10px] font-extrabold uppercase ${
                      item.sync_status === "synced"
                        ? "border-[var(--safe)] bg-[var(--safe-bg)] text-[var(--safe)]"
                        : item.sync_status === "failed"
                          ? "border-[var(--danger)] bg-[var(--danger-bg)] text-[var(--danger)]"
                          : "border-[var(--caution)] bg-[var(--caution-bg)] text-[var(--caution)]"
                    }`}
                  >
                    {item.sync_status}
                  </span>
                </div>

                {item.note && (
                  <p className="text-[var(--ink-primary)]">{item.note}</p>
                )}

                <div className="flex items-center justify-between gap-3 pt-2">
                  <span className="text-[10px] font-bold text-[var(--caution)]">
                    Belum Terverifikasi PVMBG · Blokir 100 m
                  </span>
                  <button
                    type="button"
                    onClick={() => onDeleteLocalReport(item.local_id)}
                    className="inline-flex min-h-[44px] items-center rounded-[4px] border border-[var(--danger)] bg-[var(--danger-bg)] px-3.5 text-[11px] font-bold text-[var(--danger)]"
                  >
                    Hapus Blokir Lokal
                  </button>
                </div>
              </li>
            ))}

            {regionServerOnly.map((item) => (
              <li
                key={item.report_id}
                className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] p-2.5 text-xs space-y-1"
              >
                <div className="flex items-start justify-between gap-2">
                  <p className="font-extrabold text-[var(--ink-primary)]">
                    {CATEGORY_LABELS[item.category]}
                  </p>
                  <span className="rounded-[4px] border border-[var(--safe)] bg-[var(--safe-bg)] px-2 py-0.5 text-[10px] font-extrabold uppercase text-[var(--safe)]">
                    {item.status}
                  </span>
                </div>
                <p className="font-telemetry text-[11px] text-[var(--ink-secondary)]">
                  {formatCoords(item.lat, item.lng)} · {formatTimestampId(item.reported_at)}
                </p>
                {item.note && <p className="text-[var(--ink-primary)]">{item.note}</p>}
                <p className="text-[10px] font-bold text-[var(--caution)]">
                  {item.source_badge}
                </p>
              </li>
            ))}
          </ul>
        )}
      </div>
    </section>
  );
}
