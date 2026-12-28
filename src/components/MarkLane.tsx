import { useRef, useState } from "react";
import { cn } from "../lib/cn";
import { stamp, type Cue } from "../lib/ndj";

interface MarkLaneProps {
  cues: Cue[];
  /** Length of the mix in seconds. */
  duration: number;
  /** Where the sound changes, in seconds: suggestions, never marks. */
  hints: number[];
  /** The track playing, and the one − and + move. */
  active: number;
  nudged: number | null;
  /** The track a click at this time (ms) would mark, or -1. */
  trackAt: (ms: number) => number;
  onPlace: (ms: number) => void;
  /** Confirms that track 1 starts at 0:00; absent once it has a time. */
  onStartAtZero?: () => void;
  /** A mark was pressed; it follows `onDrag` until `onDrop`. */
  onGrab: (i: number) => void;
  onDrag: (ms: number) => void;
  onDrop: () => void;
}

/** How near a click has to be to a hint, in pixels, to land on it. */
const SNAP_PX = 6;
/** Movement before a press on a mark counts as dragging it. */
const DRAG_PX = 3;
/** No hint this near a mark, in seconds: that change is dealt with. */
const DONE_S = 15;

// The strip above the progress bar while marking. Clicking it marks the next
// track there; the marks already made can be dragged. It lines up with the bar
// below, where a click still only seeks.
export function MarkLane({
  cues,
  duration,
  hints,
  active,
  nudged,
  trackAt,
  onPlace,
  onStartAtZero,
  onGrab,
  onDrag,
  onDrop,
}: MarkLaneProps) {
  const ref = useRef<HTMLDivElement>(null);
  const [ghost, setGhost] = useState<number | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  const press = useRef<{ x: number; moved: boolean } | null>(null);

  const open = hints.filter((h) => !cues.some((c) => c.t !== null && Math.abs(c.t / 1000 - h) < DONE_S));
  const secondsAt = (clientX: number) => {
    const r = ref.current!.getBoundingClientRect();
    return Math.max(0, Math.min(1, (clientX - r.left) / r.width)) * duration;
  };
  const snapped = (clientX: number) => {
    const t = secondsAt(clientX);
    const near = (SNAP_PX / ref.current!.clientWidth) * duration;
    const hint = open.reduce<number | null>(
      (best, h) => (Math.abs(h - t) <= near && (best === null || Math.abs(h - t) < Math.abs(best - t)) ? h : best),
      null,
    );
    return hint ?? t;
  };
  const left = (s: number) => `${Math.min(100, (s / duration) * 100)}%`;

  // One line over the picture below, with the track and time it stands for.
  const shownAt = dragging !== null ? (cues[dragging].t ?? 0) / 1000 : ghost;
  const shownTrack = dragging ?? (ghost !== null ? trackAt(ghost * 1000) : -1);

  return (
    <div
      ref={ref}
      data-lane
      className="relative w-full h-6 bg-surface/60 cursor-copy touch-none select-none"
      onPointerMove={(e) => dragging === null && setGhost(snapped(e.clientX))}
      onPointerLeave={() => setGhost(null)}
      onClick={(e) => e.target === e.currentTarget && onPlace(snapped(e.clientX) * 1000)}
    >
      {open.map((h) => (
        <span
          key={h}
          data-hint
          className="absolute bottom-0.5 h-1.5 w-1.5 -translate-x-1/2 rotate-45 bg-fg/40 pointer-events-none"
          style={{ left: left(h) }}
        />
      ))}
      {/* Hollow, being only offered: a click makes it a mark like the rest. */}
      {onStartAtZero && (
        <button
          data-offer
          tabIndex={-1}
          onClick={onStartAtZero}
          onPointerEnter={() => setGhost(null)}
          onPointerMove={(e) => e.stopPropagation()}
          title="Track 1 starts at 0:00: click to confirm  (0)"
          className="absolute top-0 left-0 h-4 min-w-4 px-0.5 -translate-x-1/2 text-[10px] leading-4 text-center z-10 cursor-pointer bg-panel text-accent ring-1 ring-inset ring-accent hover:bg-accent hover:text-bg"
        >
          1
        </button>
      )}
      {cues.map((c, i) =>
        c.t === null ? null : (
          <button
            key={i}
            data-flag={i}
            tabIndex={-1}
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.currentTarget.setPointerCapture(e.pointerId);
              press.current = { x: e.clientX, moved: false };
              setGhost(null);
              setDragging(i);
              onGrab(i);
            }}
            onPointerMove={(e) => {
              const p = press.current;
              if (!p) return;
              if (!p.moved && Math.abs(e.clientX - p.x) < DRAG_PX) return;
              p.moved = true;
              onDrag(secondsAt(e.clientX) * 1000);
            }}
            onPointerUp={() => {
              if (!press.current) return;
              press.current = null;
              setDragging(null);
              onDrop();
            }}
            onPointerCancel={() => {
              if (!press.current) return;
              press.current = null;
              setDragging(null);
              onDrop();
            }}
            onPointerEnter={() => setGhost(null)}
            title={`${i + 1}. ${c.text}\nDrag to move, click to hear it come in`}
            className={cn(
              "absolute top-0 h-4 min-w-4 px-0.5 -translate-x-1/2 text-[10px] leading-4 text-center tabular-nums cursor-ew-resize",
              i === nudged || i === dragging
                ? "z-10 bg-accent text-bg"
                : i === active
                  ? "bg-surfaceHover text-accent"
                  : "bg-surfaceHover text-fg/70 hover:text-fg",
            )}
            style={{ left: left(c.t / 1000) }}
          >
            {i + 1}
          </button>
        ),
      )}
      {shownAt !== null && (
        <>
          <span
            className="absolute top-0 h-[4.5rem] w-px bg-accent pointer-events-none z-10"
            style={{ left: left(shownAt) }}
          />
          <span
            data-ghost
            className="absolute bottom-full mb-1 max-w-[24rem] truncate px-2 py-0.5 text-xs whitespace-nowrap bg-surfaceHover text-fg pointer-events-none z-20"
            // Slides along with the line, so it never runs off either end.
            style={{ left: left(shownAt), transform: `translateX(-${(shownAt / duration) * 100}%)` }}
          >
            <span className="tabular-nums text-accent">{stamp(shownAt * 1000).slice(0, -3)}</span>{" "}
            {shownTrack >= 0 ? `${shownTrack + 1}. ${cues[shownTrack].text}` : "every track here has its time"}
          </span>
        </>
      )}
    </div>
  );
}
