import { useEffect, useMemo, useRef, useState } from "react";
import { Flag, Minus, Pencil, Plus, Undo2, X } from "lucide-react";
import { cn } from "../lib/cn";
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
  type Ndj,
} from "../lib/ndj";

interface TracklistProps {
  /** The `.ndj` text. Mount with a key per mix: edits are held here. */
  text: string;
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
const NUDGE_MS = 500;
/** Holding a nudge starts to repeat after the first, then at the second. */
const HOLD_DELAY_MS = 400;
const HOLD_EVERY_MS = 100;

// The tracklist of a mix, from its `.ndj` file. The current track is lit and
// clicking a timed one jumps to it. In marking mode, M gives the next track the
// time now playing; every change is saved at once.
export function Tracklist({
  text,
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
          </div>
        ))}
      </div>
    </div>
  );
}

// What is playing now, for when the tracklist is collapsed: title over artist.
export function CurrentCue({ text, currentTime }: { text: string; currentTime: number }) {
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
      <p className="truncate text-accent font-medium" title={title}>
        {title}
      </p>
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
