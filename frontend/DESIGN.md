# SIGAP-Rute Design System & Visual Direction

## Design Read

Reading this as: Offline-first emergency evacuation navigation PWA for Indonesian volcano-zone citizens, SAR field volunteers, and BPBD command operators, in a **High-Contrast Emergency / Humanitarian Utility + Brutalist / Wireframe-style Card Borders** design language, dial ENERGY 2 / RHYTHM 2 / MOTION 1.

Dial: ENERGY 2 / RHYTHM 2 / MOTION 1

## Differentiation Anchor & Visual Identity

SIGAP-Rute is engineered as a **civil-defense cartographic instrument**, not a consumer ride-hailing app or a SaaS dashboard. If the product name and logo are removed, it remains recognizable through four repeated design motifs:

1. **Field-Paper and Ashfall Dual-Mode Surfaces:** Warm unbleached topographic paper (`#F5F3EE`) in Light mode cuts Indonesian midday sun glare outdoors; true OLED obsidian (`#0F0F0E`) in Dark mode ("Ashfall Battery-Saver") minimizes screen power draw during prolonged power outages.
2. **Indonesian Civic Typography:** Self-hosted `Plus Jakarta Sans` (originally crafted for Jakarta civic wayfinding) paired with `IBM Plex Mono` strictly for tabular numeric telemetry (coordinates, distances, ETAs, byte counts, and compute milliseconds).
3. **3-Tier Cartographic Hazard Border Grammar:** Every hazard zone, status banner, and legend swatch encodes routing severity through border stroke pattern and thickness, never color alone (color-blind and ash-glare resilient):
   - **Tier 1 (`HARD_BLOCK`: Exclusion Radius, Lahar Sector, Active Landslide, Verified Roadblock):** Solid `3px` crimson border (`--danger`) with high-contrast danger surface (`--danger-bg`). Impassable unless Mode 3 Escape-from-Hazard activates.
   - **Tier 2 (`SOFT_PENALTY`: VONA Ash Plume & Elevated Caution):** Dashed `2px` burnt ochre border (`--caution`) with warm caution surface (`--caution-bg`). Routable only with explicit `5x` cost penalty and mask/visibility warning.
   - **Tier 3 (`INFO_ONLY`: Provisional Modeling Advisory CF-04 & Relocation Info CF-06):** Dotted `1.5px` neutral graphite border (`--border-strong`) with recessed surface (`--bg-elevated`) and mandatory non-official disclaimer. Never blocks routing.
4. **Zero-Decoration Functional Restraint:** No decorative gradients, no ambient glows, no multi-layer glassmorphism, and no ornamental icon libraries. Every pixel on the viewport serves orientation, hazard comprehension, or evacuation execution.

## Palette & Contrast Verification (R-25, R-29, R-34)

Active semantic palette is strictly limited to **3 PVMBG/VONA core semantic hues** (Crimson Danger, Forest Safe, Ochre Caution with yellow-ochre tonal warning variant) plus volcanic stone neutrals and one reserved keyboard focus ring. All primary CTAs, turn-by-turn cards, and status badges achieve WCAG AAA (`>= 7:1`) contrast in both themes.

### Light Theme ("Warm Cream Utility", `[data-theme="light"]`)

| Token | Hex | Role & Contrast Basis |
| :--- | :--- | :--- |
| `--bg-canvas` | `#FBF4EB` | Warm light-orange cream canvas |
| `--bg-surface` | `#FFFBF6` | Warm cream-white cards and panels |
| `--bg-elevated` | `#F4E7D8` | Soft peach-cream recessed telemetry wells and secondary controls |
| `--ink-primary` | `#1C1512` | Primary copy and headings |
| `--ink-secondary` | `#54453E` | Metadata labels and timestamps |
| `--ink-inverse` | `#FFFFFF` | Text on solid semantic CTA buttons |
| `--border-strong` | `#2C221E` | Brutalist wireframe card borders & active framing |
| `--border-subtle` | `#DECAB4` | Structural hairline rules inside tables and lists |
| `--primary` | `#D9381E` | Primary red-orange brand & accent hue |
| `--primary-bg` | `#FFECE6` | Soft red-orange tint surface |
| `--cta-primary` | `#D9381E` | Primary red-orange CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--danger` | `#C81E1E` | Tier 1 `HARD_BLOCK`, Level IV Awas, VONA RED |
| `--danger-bg` | `#FEE2E2` | Soft crimson alert wash for critical banners and blocked-road callouts |
| `--safe` | `#15803D` | Validated TES shelters, safe evacuation polyline, online sync |
| `--safe-bg` | `#DCFCE7` | Safe status banner surface and selected shelter highlight |
| `--caution` | `#B45309` | Tier 2 `SOFT_PENALTY`, VONA ORANGE, offline outbox queue |
| `--caution-bg` | `#FEF3C7` | Ashfall advisory banner and offline warning surface |
| `--warn` | `#92400E` | Level II Waspada and VONA YELLOW tonal variant |
| `--warn-bg` | `#FEF08A` | Moderate advisory callout fill |
| `--focus-ring` | `#1D4ED8` | Reserved strictly for `:focus-visible` keyboard outlines |
| `--cta-danger` | `#C81E1E` | Emergency SOS / Evacuate solid action tile |
| `--cta-info` | `#1E3A8A` | Deep navy solid action tile for Route Finder & Map |
| `--cta-safe` | `#15803D` | Solid safe-route / download action fill |
| `--cta-caution` | `#D97706` | Amber-orange solid action tile for Report Situation |
| `--cta-neutral` | `#3F3F46` | Slate charcoal solid action tile for Official PVMBG Info |
| `--cta-ink` | `#FFFFFF` | High-contrast white label on solid `--cta-*` tiles |

### Dark Theme ("Dark Gray Ashfall", `[data-theme="dark"]`)

| Token | Hex | Role & Contrast Basis |
| :--- | :--- | :--- |
| `--bg-canvas` | `#18181B` | Dark gray canvas for low-glare night readability |
| `--bg-surface` | `#222226` | Elevated dark gray instrument panels |
| `--bg-elevated` | `#2D2D33` | Recessed dark gray metric wells and inactive tab backgrounds |
| `--ink-primary` | `#F4F4F5` | Primary copy |
| `--ink-secondary` | `#B4B4BC` | Secondary metadata |
| `--ink-inverse` | `#18181B` | Text on bright semantic accent surfaces |
| `--border-strong` | `#52525B` | Crisp wireframe borders in low-light field conditions |
| `--border-subtle` | `#323238` | Subtle internal card dividers |
| `--primary` | `#FF6B4A` | Luminous red-orange brand & accent hue on dark surfaces |
| `--primary-bg` | `#331812` | Deep red-orange tint surface |
| `--cta-primary` | `#E04826` | Solid red-orange CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--danger` | `#F87171` | Tier 1 `HARD_BLOCK` foreground and border accent |
| `--danger-bg` | `#2E1318` | Deep crimson alert wash for critical panels |
| `--safe` | `#34D399` | Validated TES shelters and primary route accent |
| `--safe-bg` | `#0F2922` | Dark civil-defense green safe banner fill |
| `--caution` | `#F59E0B` | Tier 2 `SOFT_PENALTY` and offline queue highlight |
| `--caution-bg` | `#2B200E` | Deep ochre wash for ashfall and offline warnings |
| `--warn` | `#EAB308` | Level II Waspada and VONA YELLOW highlight |
| `--warn-bg` | `#29220D` | Dark yellow-ochre tonal advisory wash |
| `--focus-ring` | `#60A5FA` | High-visibility keyboard `:focus-visible` outline |
| `--cta-danger` | `#B91C1C` | Solid emergency CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--cta-info` | `#1D4ED8` | Solid navy/blue route-finder CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--cta-safe` | `#15803D` | Solid safe-route / download CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--cta-caution` | `#B45309` | Solid caution report CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--cta-neutral` | `#3F3F46` | Solid slate info CTA fill paired with `--cta-ink` (`#FFFFFF`) |
| `--cta-ink` | `#FFFFFF` | High-contrast white label on solid `--cta-*` buttons |

## Typography Rationale (R-06, R-31)

- **Primary Sans (`Plus Jakarta Sans`, weights 500/600/700/800, self-hosted):** Chosen for its Indonesian civic transit heritage, wide apertures, and unambiguous diacritic/numeral clarity when read by stressed evacuees outdoors; self-hosted via `@fontsource` so rendering works with zero external requests in Airplane Mode.
- **Numeric Telemetry (`IBM Plex Mono`, weights 500/600, self-hosted):** Used exclusively with `font-variant-numeric: tabular-nums` for GPS coordinates, distances, ETAs, bearing angles, file byte sizes, and A* compute times so live telemetry columns stay vertically aligned without horizontal jitter; never used for headings or body prose.

## Written Purpose for Visual Techniques (R-31, R-37)

- **Color (`R-01`, `R-29`):** Restricted to three PVMBG/VONA hazard meanings plus neutrals so evacuees map color directly to life-safety urgency with zero ornamental noise.
- **Border Radius (`R-11`):** Crisp `6px` for structural cards and panels, `4px` for compact status tags and buttons, and `12px` solely for the mobile bottom sheet top corners to separate draggable map overlay surfaces from static controls; pills are avoided on general buttons and cards.
- **Elevation & Shadow (`R-12`):** Flat `1px solid` borders define hierarchy inside panels; a single tight drop shadow is reserved solely for floating map overlays (top navigation banner, bottom drawer, floating map controls) so they detach cleanly from vector road tiles underneath.
- **Backdrop Blur (`R-10`):** Omitted by default in favor of opaque high-contrast instrument panels so text over busy topographic contour lines never loses WCAG AAA legibility.
- **Badges (`R-09`):** Used strictly to communicate real operational state (PVMBG alert level, VONA aviation color, Offline/Online mode, `SIMULASI` drill stamp, or `Belum Terverifikasi PVMBG` volunteer provenance), never marketing labels.
- **Layout & Rhythm (`R-05`, `R-14`):** Full-bleed interactive map canvas acts as the single focal point, framed by an asymmetrical command header and context-switching drawer so every screen adapts to its task (Evacuation Routing, Shelter Selection, Offline Pack Manager, Location Risk Check, Field Reports, Jury Drill Simulator).
- **Motion (`R-19`, MOTION 1):** Strictly functional state transitions (`150ms` ease-out on drawer snaps, focus feedback, and button press states); all non-essential transitions and map pulses disable automatically under `@media (prefers-reduced-motion: reduce)`.
- **Touch Targets & Affordances (`R-03`, `R-32`, `R-39`):** Minimum `44x44px` tap targets for gloved or panicked thumb operation, explicit `cursor: pointer` on all enabled controls, `cursor: not-allowed` on disabled controls, and `3px` offset `:focus-visible` outlines for full keyboard navigation.

## Inline Civil-Defense SVG Icon Registry (R-04, R-31)

SIGAP-Rute intentionally omits generic rounded icon libraries (such as Lucide) and uses compact, purpose-built inline civil-defense SVG glyphs (`2px` square-cap technical strokes, `aria-hidden="true"` inside labeled controls):

| Icon Name | Geometric Form | Written Purpose |
| :--- | :--- | :--- |
| `sigap-icon.svg` | Volcanic charcoal square with crimson horizon bar and bold `SR` monogram | App launcher and PWA home-screen mark identifying SIGAP-Rute instantly at small icon sizes |
| `IconRouteSafe` | Angled directional chevron path terminating at a vertical safe-zone marker | Marks primary "Cari Rute Evakuasi Aman" action and active TES navigation header |
| `IconHazardBlock` | Bold equilateral warning triangle with solid central exclamation bar | Marks Tier 1 `HARD_BLOCK` exclusion zones, blocked roads, and Mode 3 Escape-from-Hazard alerts |
| `IconAshPlume` | Layered downwind plume arcs over volcano ridge | Marks Tier 2 `SOFT_PENALTY` VONA ashfall zones and respiratory mask advisories |
| `IconShelterTes` | Pitched shelter roof enclosing a centered cross/assembly dot | Identifies validated BPBD Titik Evakuasi Sementara (TES) destinations on lists and map pins |
| `IconOfflinePack` | Stacked tile square with downward storage arrow or checkmark | Indicates IndexedDB offline map/graph pack download progress and Airplane Mode readiness |
| `IconCrosshairGps` | Precision cartographic reticle with open center | Triggers GPS re-center or manual pin placement for point-in-polygon location checks |
| `IconTurnArrow` | Directional maneuver vector (straight, slight left/right, sharp left/right, U-turn) | Communicates immediate next turn maneuver inside the high-contrast turn-by-turn banner |
| `IconVoiceGuidance` | Acoustic wave emitter beside speaker cone | Toggles Indonesian `speechSynthesis` (`id-ID`) hands-free voice navigation instructions |
| `IconVolunteerReport` | Road barrier bar with hazard stripes | Marks citizen/SAR field roadblock submission form and unverified/verified report badges |
| `IconDrillSimulator` | Split hazard-test diamond with pulse bar | Identifies Screen 6 Jury Disaster Drill Simulator controls, clearly distinguished from live MAGMA feeds |
| `IconThemeSwitch` | High-contrast split sun/crescent dial | Toggles between Light "Field Paper" daylight theme and Dark "Ashfall Battery-Saver" theme |
