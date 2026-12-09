import { useId } from "react";
import { cn } from "../lib/cn";
import type { CoverMark as Mark } from "../lib/tauri";
import type { HomeSize } from "./HomeSizeToggle";

// ndisc's cover marks, drawn the way ndisc's own cover grids draw them
// (ndisc src/components/CoverGrid.tsx: MediumGlyph, IndicatorChip, GenreDots;
// src/components/SourceDot.tsx: Dot). The data comes from ndisc's
// cover-marks.json, already decided there: this file only draws it. Keep the
// drawing in step with ndisc's; the mark is meant to read the same everywhere.
//
// Home's sizes map onto ndisc's three cover grids:
//   lg → ndisc's large grid: ring, the word, source dot; genre dots
//   md → ndisc's small grid: ring and source dot; genre dots
//   sm → ndisc's cover wall: ring and source dot, a step smaller; no genres

/** The medium glyph: a ring, filled when the release is physical. */
function MediumGlyph({ physical, size }: { physical: boolean; size: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 6 6" aria-hidden="true" className="shrink-0">
      <circle
        cx="3"
        cy="3"
        r="2.2"
        fill={physical ? "currentColor" : "none"}
        stroke="currentColor"
        strokeWidth="1"
      />
    </svg>
  );
}

// The partial fade, as ndisc draws it: near-solid on the left, a steep drop
// through the middle, a faint tail that keeps the dot's round edge.
const FADE: [number, number][] = [
  [0, 1],
  [0.25, 0.97],
  [0.4, 0.8],
  [0.5, 0.5],
  [0.6, 0.28],
  [0.75, 0.15],
  [1, 0.1],
];

/** The source dot: solid, or fading left to right when the source gave only
 *  part of the digital copy. */
function Dot({ size, partial }: { size: number; partial: boolean }) {
  const fadeId = `mark-fade-${useId().replace(/\W/g, "")}`;
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" className="block">
      {partial && (
        <defs>
          <linearGradient id={fadeId}>
            {FADE.map(([offset, opacity]) => (
              <stop key={offset} offset={offset} stopColor="currentColor" stopOpacity={opacity} />
            ))}
          </linearGradient>
        </defs>
      )}
      <circle cx={12} cy={12} r={12} style={{ fill: partial ? `url(#${fadeId})` : "currentColor" }} />
    </svg>
  );
}

/** Medium ring, the word where there is room, and the source dot, on one
 *  background in the cover's top-left corner. */
export function MarkChip({ mark, size }: { mark: Mark; size: HomeSize }) {
  const sm = size === "sm";
  const px = sm ? 5 : 6;
  const kind = mark.physical ? "Physical release" : "Digital release";
  return (
    <span
      role="img"
      title={[kind, mark.have, mark.source].join("\n")}
      aria-label={[kind, mark.have, mark.source].join(", ").toLowerCase()}
      className={cn(
        "absolute z-10 inline-flex items-center rounded border pointer-events-auto",
        "bg-panel/80 backdrop-blur-sm font-mono uppercase tracking-widest text-[9px]",
        mark.physical ? "border-medium/40 text-medium" : "border-surface text-muted",
        sm ? "top-1 left-1 gap-0.5 px-1 py-0.5" : "top-1.5 left-1.5 gap-1 px-1.5 py-0.5",
      )}
    >
      <MediumGlyph physical={mark.physical} size={px} />
      {size === "lg" && (mark.physical ? "physical" : "digital")}
      <SourceDots mark={mark} size={px} max={sm ? 2 : 5} />
    </span>
  );
}

/** One dot per source, in order (a release can have up to five); past `max`, a
 *  small "+n". A version-1 mark has just the one. */
function SourceDots({ mark, size, max }: { mark: Mark; size: number; max: number }) {
  const dots = mark.sources?.length
    ? mark.sources
    : [{ name: null, color: mark.color, partial: mark.partial }];
  const shown = dots.slice(0, max);
  const more = dots.length - shown.length;
  return (
    <span className="inline-flex items-center shrink-0" style={{ gap: Math.max(1, size / 4) }}>
      {shown.map((d, i) => (
        <span
          key={i}
          className={cn("inline-flex shrink-0", !d.color && "text-muted")}
          style={d.color ? { color: d.color } : undefined}
        >
          <Dot size={size} partial={d.partial} />
        </span>
      ))}
      {more > 0 && (
        <span className="text-muted leading-none" style={{ fontSize: Math.max(7, size + 1) }}>
          +{more}
        </span>
      )}
    </span>
  );
}

/** Up to five genre dots on one pill, coloured by `--c-g-<slug>`. ndisc puts
 *  them under the cover; Home has no caption, so they sit on its bottom-left. */
export function GenreDots({ genres, size }: { genres: string[]; size: HomeSize }) {
  if (genres.length === 0 || size === "sm") return null;
  const lg = size === "lg";
  return (
    <span
      className={cn(
        "absolute z-10 bottom-1.5 left-1.5 inline-flex items-center gap-px rounded-full",
        "border border-fg/10 bg-black/40 backdrop-blur-sm pointer-events-auto",
        lg ? "px-1.5 py-0.5" : "px-1 py-0.5",
      )}
      title={genres.map((g) => g.replace(/-/g, " ")).join(" · ")}
    >
      {genres.map((g) => (
        <span
          key={g}
          aria-hidden="true"
          className={cn("rounded-full ring-1 ring-fg/10", lg ? "w-2 h-2" : "w-1.5 h-1.5")}
          style={{ backgroundColor: `rgb(var(--c-g-${g}))` }}
        />
      ))}
    </span>
  );
}
