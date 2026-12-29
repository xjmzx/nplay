import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Disc3, Flag, Minus, Pencil, Plus, Star, Undo2, X } from "lucide-react";
import { cn } from "../lib/cn";
import type { CueMark, Owned } from "../lib/tauri";
import { MarkLane } from "./MarkLane";
import {
  activeCue,
  clearCue,
  formatNdj,
  holdStep,
  nextUntimed,
  outOfOrder,
  parseNdj,
  setCue,
  splitCue,
  stamp,
  untimedAt,
  withinRoom,
  type Ndj,
} from "../lib/ndj";

interface TracklistProps {
  /** The `.ndj` text. Mount with a key per mix: edits are held here. */
  text: string;
  /** One per line, in order; empty until they are known. */
  marks: CueMark[];
  onStar: (index: number, on: boolean) => void;
  /** Where the sound changes, in seconds, the biggest change first. */
  hints: number[];
  /** The place above the progress bar for the marking lane. */
  laneSlot: HTMLElement | null;
  onMarking: (on: boolean) => void;
  /** Playback position and length in seconds. */
  currentTime: number;
  duration: number;
  /** The position this instant, in seconds: `currentTime` is only polled. */
  getPosition: () => Promise<number>;
  onSeek: (t: number) => void;
  onSave: (text: string) => Promise<void>;
  onEdit: () => void;
}

/** How long a manual scroll holds off the follow-along, in ms. */
const HANDS_OFF_MS = 4000;
/** A mark made or moved on the bar plays from this long before it, in seconds. */
const LEAD_IN_S = 3;
/** Hints shown for each track of the mix: some are always wrong. */
const HINTS_PER_TRACK = 1.6;
const NUDGE_MS = 500;
/** Holding a nudge starts to repeat after the first, then at the second. */
const HOLD_DELAY_MS = 400;
const HOLD_EVERY_MS = 100;

// The tracklist of a mix, from its `.ndj` file. The current track is lit and
// clicking a timed one jumps to it. In marking mode, M gives the next track the
// time now playing; every change is saved at once.
export function Tracklist({
  text,
  marks,
  onStar,
  hints,
  laneSlot,
  onMarking,
  currentTime,
  duration,
  getPosition,
  onSeek,
  onSave,
  onEdit,
}: TracklistProps) {
  const [doc, setDoc] = useState<Ndj>(() => parseNdj(text));
  const docRef = useRef(doc);
  const [marking, setMarking] = useState(false);
  const onMarkingRef = useRef(onMarking);
  onMarkingRef.current = onMarking;
  useEffect(() => {
    onMarkingRef.current(marking);
    return () => onMarkingRef.current(false);
  }, [marking]);
  // The track M will time: the next one without a time, or one picked by hand.
  const [picked, setPicked] = useState<number | null>(null);
  // The one last timed, which the nudge keys move when none is picked.
  const [last, setLast] = useState<number | null>(null);
  const undo = useRef<{ doc: Ndj; picked: number | null; last: number | null }[]>([]);
  const [message, setMessage] = useState<string | null>(null);

  const { cues } = doc;
  const active = activeCue(cues, currentTime * 1000);
  const target = picked ?? nextUntimed(cues);
  const moving = target >= 0 && cues[target].t !== null;
  const nudged = picked ?? last;
  const canNudge = nudged !== null && cues[nudged].t !== null;
  const timed = cues.filter((c) => c.t !== null).length;
  const wrong = outOfOrder(cues);

  // Saves go one after another, so a slow disk cannot land them out of order.
  const saving = useRef<Promise<void>>(Promise.resolve());
  const show = (next: Ndj) => {
    docRef.current = next;
    setDoc(next);
    saving.current = saving.current
      .then(() => onSave(formatNdj(next)))
      .catch((e) => setMessage(`Not saved: ${e}`));
  };
  const change = (make: (d: Ndj) => Ndj, nowLast: number | null, nowPicked: number | null) => {
    try {
      const next = make(docRef.current);
      undo.current.push({ doc: docRef.current, picked, last });
      setMessage(null);
      setLast(nowLast);
      setPicked(nowPicked);
      show(next);
    } catch (e) {
      setMessage(e instanceof Error ? e.message : String(e));
    }
  };

  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);
  const busy = useRef(false);
  const mark = async () => {
    endHold();
    if (busy.current || target < 0) return;
    busy.current = true;
    try {
      const pos = await getPosition();
      if (alive.current) change((d) => setCue(d, target, pos * 1000, duration * 1000), target, null);
    } catch (e) {
      setMessage(String(e));
    } finally {
      busy.current = false;
    }
  };
  // One press of − or +, however long: a tap is half a second, holding repeats
  // and speeds up. It is one undo step and one save, made on release.
  const hold = useRef<{ from: Ndj; timer: number; key: string | null } | null>(null);
  const endHold = () => {
    const h = hold.current;
    if (!h) return;
    hold.current = null;
    window.clearTimeout(h.timer);
    if (docRef.current === h.from) return;
    undo.current.push({ doc: h.from, picked, last });
    setLast(nudged);
    show(docRef.current);
  };
  const startHold = (dir: 1 | -1, key: string | null = null) => {
    endHold();
    const i = nudged;
    if (i === null || docRef.current.cues[i].t === null) return;
    setMessage(null);
    const move = (by: number) => {
      const next = setCue(docRef.current, i, docRef.current.cues[i].t! + dir * by, duration * 1000);
      docRef.current = next;
      setDoc(next);
    };
    const step = (by: number): boolean => {
      try {
        move(by);
        return true;
      } catch (e) {
        // A long step can overshoot a neighbour that a short one still fits.
        if (by > NUDGE_MS) return step(NUDGE_MS);
        setMessage(e instanceof Error ? e.message : String(e));
        return false;
      }
    };
    const h = { from: docRef.current, timer: 0, key };
    hold.current = h;
    if (!step(NUDGE_MS)) return;
    const began = performance.now();
    const again = () => {
      if (hold.current !== h || !step(holdStep(performance.now() - began))) return;
      h.timer = window.setTimeout(again, HOLD_EVERY_MS);
    };
    h.timer = window.setTimeout(again, HOLD_DELAY_MS);
  };
  // Released outside the button, the window losing focus and the panel closing
  // all end it. Held in a ref so the listeners always call the latest.
  const endHoldRef = useRef(endHold);
  endHoldRef.current = endHold;
  useEffect(() => {
    const end = () => endHoldRef.current();
    const keyUp = (e: KeyboardEvent) => {
      if (hold.current?.key === e.key.toLowerCase()) end();
    };
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    window.addEventListener("blur", end);
    window.addEventListener("keyup", keyUp);
    return () => {
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      window.removeEventListener("blur", end);
      window.removeEventListener("keyup", keyUp);
      end();
    };
  }, []);
  // The lane above the progress bar. Whatever is placed or moved there is played
  // from just before, so the ear settles it.
  const hear = (ms: number) => onSeek(Math.max(0, ms / 1000 - LEAD_IN_S));
  const trackAt = (ms: number) => picked ?? untimedAt(docRef.current.cues, ms);
  const place = (ms: number) => {
    endHold();
    const i = trackAt(ms);
    if (i < 0) {
      setMessage("Every track here has its time. Drag its mark to move it.");
      return;
    }
    const was = docRef.current;
    change((d) => setCue(d, i, ms, duration * 1000), i, null);
    if (docRef.current !== was) hear(ms);
  };
  // Most mixes open with their first track, and that moment is hard to catch by
  // ear, so 0:00 is offered for it until it has a time. Playback carries on.
  const offerStart = cues.length > 0 && cues[0].t === null;
  const startAtZero = () => {
    endHold();
    if (docRef.current.cues[0]?.t !== null) return;
    change((d) => setCue(d, 0, 0, duration * 1000), last, picked === 0 ? null : picked);
  };
  const drag = useRef<{ from: Ndj; i: number } | null>(null);
  const grab = (i: number) => {
    endHold();
    setMessage(null);
    drag.current = { from: docRef.current, i };
  };
  const dragTo = (ms: number) => {
    const g = drag.current;
    if (!g) return;
    try {
      const t = withinRoom(docRef.current.cues, g.i, ms, duration * 1000);
      docRef.current = setCue(docRef.current, g.i, t, duration * 1000);
      setDoc(docRef.current);
    } catch {
      // No room between its neighbours: it stays where it is.
    }
  };
  const drop = () => {
    const g = drag.current;
    if (!g) return;
    drag.current = null;
    setPicked(null);
    setLast(g.i);
    if (docRef.current !== g.from) {
      undo.current.push({ doc: g.from, picked, last });
      show(docRef.current);
    }
    hear(docRef.current.cues[g.i].t!);
  };
  const shownHints = useMemo(
    () => hints.slice(0, Math.round(cues.length * HINTS_PER_TRACK)),
    [hints, cues.length],
  );

  const undoLast = () => {
    endHold();
    const was = undo.current.pop();
    if (!was) return;
    setMessage(null);
    setPicked(was.picked);
    setLast(was.last);
    show(was.doc);
  };

  // Marking keys, held in a ref so the listener always calls the latest.
  const keys = useRef<(k: string) => boolean>(() => false);
  keys.current = (k) => {
    if (k === "m") void mark();
    else if (k === "0" && offerStart) startAtZero();
    else if (k === "u") undoLast();
    else if (k === ",") startHold(-1, k);
    else if (k === ".") startHold(1, k);
    else return false;
    return true;
  };
  useEffect(() => {
    if (!marking) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      if (el?.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el?.tagName ?? "")) return;
      if (keys.current(e.key.toLowerCase())) e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [marking]);

  // Keep the line that matters in view: the one to mark next, or the one
  // playing. Not while the reader has just scrolled away.
  const boxRef = useRef<HTMLDivElement>(null);
  const touchedAt = useRef(0);
  const follow = marking && target >= 0 ? target : active;
  useEffect(() => {
    const box = boxRef.current;
    if (!box || follow < 0 || Date.now() - touchedAt.current < HANDS_OFF_MS) return;
    const el = box.querySelector<HTMLElement>(`[data-line="${follow}"]`);
    if (!el) return;
    const top = el.offsetTop - box.clientHeight / 2 + el.offsetHeight / 2;
    box.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
  }, [follow]);
  const touched = () => {
    touchedAt.current = Date.now();
  };

  const btn =
    "inline-flex items-center gap-1 px-2 py-1 bg-surface text-muted hover:text-fg disabled:opacity-40";

  return (
    <div className="flex-1 min-h-0 flex flex-col gap-2">
      {marking &&
        laneSlot &&
        duration > 0 &&
        createPortal(
          <MarkLane
            cues={cues}
            duration={duration}
            hints={shownHints}
            active={active}
            nudged={nudged}
            trackAt={trackAt}
            onStartAtZero={offerStart ? startAtZero : undefined}
            onPlace={place}
            onGrab={grab}
            onDrag={dragTo}
            onDrop={drop}
          />,
          laneSlot,
        )}
      <div className="flex items-center gap-1 text-xs">
        <button
          onClick={() => {
            endHold();
            setMarking(!marking);
            setPicked(null);
            setLast(null);
          }}
          aria-pressed={marking}
          title={marking ? "Stop marking" : "Mark where each track comes in, while listening"}
          className={cn(btn, marking && "bg-accent/20 text-accent hover:text-accent")}
        >
          <Flag size={12} /> {marking ? "Marking" : "Mark"}
        </button>
        <button onClick={onEdit} title="Edit this tracklist as text" className={btn}>
          <Pencil size={12} />
        </button>
        <span className="ml-auto text-muted tabular-nums">
          {timed}/{cues.length} timed
        </span>
      </div>

      {marking && (
        <div className="flex flex-wrap items-center gap-1 text-xs">
          <button
            onClick={() => void mark()}
            disabled={target < 0}
            title={target < 0 ? undefined : "Start this track at the time now playing  (M)"}
            className="px-2.5 py-1 bg-accent/20 text-accent hover:bg-accent/30 disabled:opacity-40"
          >
            {target < 0
              ? "Click a time to move it"
              : moving
                ? `Move track ${target + 1}`
                : `Mark track ${target + 1}`}
          </button>
          {offerStart && (
            <button
              onClick={startAtZero}
              title="The mix opens with track 1  (0)"
              className="px-2.5 py-1 text-accent ring-1 ring-inset ring-accent/40 hover:bg-accent/20"
            >
              Track 1 at 0:00
            </button>
          )}
          <div className="inline-flex divide-x divide-panel">
            {([-1, 1] as const).map((dir) => (
              <button
                key={dir}
                disabled={!canNudge}
                onPointerDown={(e) => e.button === 0 && startHold(dir)}
                // Enter or Space on the focused button: a click with no pointer.
                onClick={(e) => {
                  if (e.detail !== 0) return;
                  startHold(dir);
                  endHold();
                }}
                aria-label={dir < 0 ? "Earlier" : "Later"}
                title={`Half a second ${dir < 0 ? "earlier" : "later"}; hold to go faster  (${dir < 0 ? "," : "."})`}
                className={cn(btn, "touch-none")}
              >
                {dir < 0 ? <Minus size={14} /> : <Plus size={14} />}
              </button>
            ))}
          </div>
          <button onClick={undoLast} disabled={undo.current.length === 0} title="Undo  (U)" className={btn}>
            <Undo2 size={12} />
          </button>
        </div>
      )}
      {(message || wrong >= 0) && (
        <div className="text-xs text-alert" role="alert">
          {message ?? `Track ${wrong + 1} starts before the track above it.`}
        </div>
      )}

      <div
        ref={boxRef}
        onWheel={touched}
        onTouchMove={touched}
        className="relative flex-1 min-h-0 overflow-y-auto pr-1"
      >
        {cues.map((c, i) => (
          <div
            key={i}
            data-line={i}
            className={cn(
              "group/cue flex items-baseline gap-2 px-1 py-1",
              // Filled: the one − and + move. Outlined: the one M times next.
              marking && i === nudged && "bg-accent/10",
              marking && i === target && i !== nudged && "ring-1 ring-inset ring-accent/30",
            )}
          >
            <button
              onClick={() => marking && setPicked(picked === i ? null : i)}
              disabled={!marking}
              title={!marking ? undefined : c.t === null ? "Mark this track next" : "Move this track's start"}
              className={cn(
                "w-14 shrink-0 text-right text-xs tabular-nums",
                i === active ? "text-accent" : "text-muted",
                marking && "hover:text-accent",
              )}
            >
              {/* Tenths on the one being moved, or a half-second step would not show. */}
              {c.t === null ? "–" : stamp(c.t).slice(0, marking && i === nudged ? -1 : -3)}
            </button>
            <button
              onClick={() => {
                if (c.t === null) return;
                touchedAt.current = 0;
                onSeek(c.t / 1000);
              }}
              disabled={c.t === null}
              title={c.t === null ? "Not timed yet" : "Jump to this track"}
              className={cn(
                "flex-1 min-w-0 text-left break-words transition-colors",
                i === active
                  ? "text-accent font-medium"
                  : c.t === null
                    ? "text-muted"
                    : "text-fg/80 hover:text-fg",
              )}
            >
              {i + 1}. {c.text}
            </button>
            {marking && c.t !== null && (
              <button
                onClick={() => change((d) => clearCue(d, i), last === i ? null : last, i)}
                title="Clear this time"
                className="shrink-0 self-center text-muted hover:text-alert"
              >
                <X size={12} />
              </button>
            )}
            <TrackMark mark={marks[i]} onStar={(on) => onStar(i, on)} />
          </div>
        ))}
      </div>
    </div>
  );
}

/** Where a track is in the library, for a tooltip. */
export function ownedTitle(owned: Owned[]): string {
  const lines = owned.map((r) => {
    const from = [r.label, r.catalog].filter(Boolean).join(", ");
    return `${r.artist} - ${r.album}${from ? ` (${from})` : ""}`;
  });
  return ["In your collection", ...lines].join("\n");
}

// Two separate things about a track: a disc when it is in the library, and a
// star, hollow until it is clicked, when it is of interest.
function TrackMark({ mark, onStar }: { mark?: CueMark; onStar: (on: boolean) => void }) {
  const box = "w-4 flex justify-center";
  const title = mark && mark.owned.length > 0 ? ownedTitle(mark.owned) : null;
  return (
    <span className="shrink-0 self-center flex gap-1">
      {title && (
        <span role="img" aria-label={title} title={title} className={cn(box, "text-accent")}>
          <Disc3 size={13} />
        </span>
      )}
      {mark ? (
        <button
          onClick={() => onStar(!mark.starred)}
          aria-pressed={mark.starred}
          aria-label="Star this track"
          title={mark.starred ? "Starred: click to remove" : "Star this track, as of interest"}
          className={cn(box, mark.starred ? "text-accent" : "text-muted/50 hover:text-accent")}
        >
          <Star size={13} fill={mark.starred ? "currentColor" : "none"} />
        </button>
      ) : (
        <span className={box} />
      )}
    </span>
  );
}

// What is playing now, for when the tracklist is collapsed: title over artist.
export function CurrentCue({
  text,
  currentTime,
  marks,
  onStar,
}: {
  text: string;
  currentTime: number;
  marks: CueMark[];
  onStar: (index: number, on: boolean) => void;
}) {
  const cues = useMemo(() => parseNdj(text).cues, [text]);
  const active = activeCue(cues, currentTime * 1000);
  if (active < 0) {
    const timed = cues.filter((c) => c.t !== null).length;
    return (
      <p className="text-muted">
        {timed}/{cues.length} timed
      </p>
    );
  }
  const { artist, title } = splitCue(cues[active].text);
  // With no time on the next track, it may already have come in.
  const unsure = cues[active + 1]?.t === null;
  return (
    <div className="min-w-0 leading-snug">
      <div className="flex items-center gap-2 text-accent font-medium">
        <p className="truncate min-w-0" title={title}>
          {title}
        </p>
        <TrackMark mark={marks[active]} onStar={(on) => onStar(active, on)} />
      </div>
      {(artist || unsure) && (
        <p className="flex gap-2 text-fg/70">
          {artist && (
            <span className="truncate min-w-0" title={artist}>
              {artist}
            </span>
          )}
          {unsure && <span className="shrink-0 text-muted">or a later track</span>}
        </p>
      )}
    </div>
  );
}
