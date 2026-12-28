import { useEffect, useRef, useState } from "react";
import { Flag, Pencil, Undo2, X } from "lucide-react";
import { cn } from "../lib/cn";
import {
  activeCue,
  clearCue,
  formatNdj,
  nextUntimed,
  outOfOrder,
  parseNdj,
  setCue,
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
  // The one last timed, which the nudge keys move.
  const [last, setLast] = useState<number | null>(null);
  const undo = useRef<{ doc: Ndj; picked: number | null; last: number | null }[]>([]);
  const [message, setMessage] = useState<string | null>(null);

  const { cues } = doc;
  const active = activeCue(cues, currentTime * 1000);
  const target = picked ?? nextUntimed(cues);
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
  const nudge = (by: number) => {
    const t = last === null ? null : docRef.current.cues[last]?.t;
    if (last === null || t == null) return;
    change((d) => setCue(d, last, t + by, duration * 1000), last, picked);
  };
  const undoLast = () => {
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
    else if (k === ",") nudge(-NUDGE_MS);
    else if (k === ".") nudge(NUDGE_MS);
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
          onClick={() => setMarking(!marking)}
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
            title="Give this track the time now playing  (M)"
            className="px-2.5 py-1 bg-accent/20 text-accent hover:bg-accent/30 disabled:opacity-40"
          >
            {target < 0 ? "All timed" : `Track ${target + 1} starts now (M)`}
          </button>
          <button onClick={() => nudge(-NUDGE_MS)} disabled={last === null} title="Last mark half a second earlier  (,)" className={btn}>
            −½ s
          </button>
          <button onClick={() => nudge(NUDGE_MS)} disabled={last === null} title="Last mark half a second later  (.)" className={btn}>
            +½ s
          </button>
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
              marking && i === target && "bg-accent/10",
            )}
          >
            <button
              onClick={() => marking && setPicked(i)}
              disabled={!marking}
              title={marking ? "Mark this track next" : undefined}
              className={cn(
                "w-14 shrink-0 text-right text-xs tabular-nums",
                i === active ? "text-accent" : "text-muted",
                marking && "hover:text-accent",
              )}
            >
              {c.t === null ? "–" : stamp(c.t).slice(0, -3)}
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
