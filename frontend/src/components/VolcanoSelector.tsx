import type { RegionDefinition, VolcanoCatalogItem } from "../types/models";

export interface VolcanoSelectorProps {
  autoGps?: boolean;
  onAutoGps?: () => void;
  regions: RegionDefinition[];
  selectedRegionId: string;
  onSelectRegion: (regionId: string) => void;
  catalog: readonly VolcanoCatalogItem[];
  selectedVolcanoCode: string | null;
  onSelectVolcano: (code: string) => void;
  fullWidth?: boolean;
  className?: string;
}

export function VolcanoSelector({
  autoGps,
  onAutoGps,
  regions,
  selectedRegionId,
  onSelectRegion,
  catalog,
  selectedVolcanoCode,
  onSelectVolcano,
  fullWidth = false,
  className,
}: VolcanoSelectorProps) {
  const options = catalog.map((item) => {
    const region = regions.find((candidate) =>
      candidate.region_id === item.region_id || candidate.volcano_code === item.code);
    return { label: item.name, value: region?.region_id ?? `volcano:${item.code}` };
  });
  for (const region of regions) {
    if (!options.some((option) => option.value === region.region_id)) {
      const label = region.name.replace(/^Kawasan G\. /, "").split(" (")[0];
      options.push({ label, value: region.region_id });
    }
  }
  options.sort((a, b) => a.label.localeCompare(b.label, "id"));

  return (
    <>
      <label className="sr-only" htmlFor="region-selector">
        Pilih Kawasan Gunung Api
      </label>
      <div className={`relative flex ${fullWidth ? "w-full" : "w-full sm:w-fit"} items-center ${className ?? ""}`}>
        <select
          id="region-selector"
          value={autoGps ? "gps:auto" : selectedVolcanoCode ? `volcano:${selectedVolcanoCode}` : selectedRegionId}
          onChange={(event) => {
            const value = event.target.value;
            if (value === "gps:auto") onAutoGps?.();
            else if (value.startsWith("volcano:")) onSelectVolcano(value.slice(8));
            else onSelectRegion(value);
          }}
          aria-label="Pilih kawasan gunung api"
          className={`h-11 ${fullWidth ? "w-full" : "w-full sm:w-auto sm:min-w-[180px] sm:max-w-[240px]"} appearance-none self-center truncate rounded-[4px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] py-0 pl-3.5 pr-9 text-xs sm:text-sm font-bold leading-normal text-[var(--ink-primary)]`}
        >
          {onAutoGps && <option value="gps:auto">Lokasi GPS</option>}
          {options.map(({ value, label }) => (
            <option key={value} value={value}>{label}</option>
          ))}
        </select>
        <svg
          width="14"
          height="14"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          strokeWidth="2.5"
          strokeLinecap="square"
          strokeLinejoin="miter"
          aria-hidden="true"
          className="pointer-events-none absolute right-3 text-[var(--ink-primary)]"
        >
          <path d="M6 9L12 15L18 9" />
        </svg>
      </div>
    </>
  );
}
