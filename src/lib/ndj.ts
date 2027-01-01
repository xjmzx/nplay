// `.ndj` tracklists: which track of a DJ mix comes in when. The format, and the
// reasons for it, are in schema/ndj-v1.md. Times are whole milliseconds here.

import type { CueLine, Mix } from "./tauri";

export interface Cue {
  /** Milliseconds into the mix; null while the track is not timed yet. */
  t: number | null;
  text: string;
}

export interface Ndj {
  /** `[ar:…]`-style lines, kept exactly as they were. */
  headers: string[];
  cues: Cue[];
}

// Three numbers are hours, minutes and seconds; two are minutes and seconds.
const STAMP = /^\[(?:(\d{1,2}):)?(\d{1,3}):(\d{1,2})(?:\.(\d{1,3}))?\]\s*/;
const HEADER = /^\[[a-zA-Z#][\w#]*:.*\]$/;
const NUMBER = /^\d{1,3}[.)]\s+/;

export function parseNdj(source: string): Ndj {
  const headers: string[] = [];
  const cues: Cue[] = [];
  for (const raw of source.replace(/^\uFEFF/, "").split(/\r\n|\r|\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const m = line.match(STAMP);
    if (m) {
      const secs = Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3]);
      const ms = m[4] ? Math.round(Number(`0.${m[4]}`) * 1000) : 0;
      cues.push({ t: secs * 1000 + ms, text: line.slice(m[0].length) });
    } else if (cues.length === 0 && HEADER.test(line)) {
      headers.push(line);
    } else {
      cues.push({ t: null, text: line });
    }
  }
  return { headers, cues };
}

/** A pasted tracklist: as `parseNdj`, less any "1." numbering down the side.
 *  Only when nearly every line has it, so "2. bad mice" alone is left be. */
export function importNdj(source: string): Ndj {
  const doc = parseNdj(source);
  const numbered = doc.cues.filter((c) => NUMBER.test(c.text)).length;
  if (numbered < 2 || numbered < doc.cues.length * 0.8) return doc;
  return { ...doc, cues: doc.cues.map((c) => ({ ...c, text: c.text.replace(NUMBER, "") })) };
}

const two = (n: number) => String(n).padStart(2, "0");

/** `mm:ss.xx`, minutes running past 59. */
export function stamp(ms: number): string {
  const cs = Math.round(ms / 10);
  return `${two(Math.floor(cs / 6000))}:${two(Math.floor(cs / 100) % 60)}.${two(cs % 100)}`;
}

export function formatNdj(doc: Ndj): string {
  const cues = doc.cues.map((c) => (c.t === null ? c.text : `[${stamp(c.t)}]${c.text}`));
  return [...doc.headers, ...(doc.headers.length ? [""] : []), ...cues].join("\n") + "\n";
}

// What may stand between artist and title. A hyphen (or "--", or a minus) needs
// a space either side, as names have them: "µ-Ziq". A long dash needs only one,
// as Discogs' "Gemini 6– Skysoaring". A tab is a space here, but not a divider
// by itself: "Untitled	23:37" is a title and its length. Commas, colons and
// slashes are left out, being part of too many names.
const DIVIDER = /\s+(?:-{1,3}|[\u2010\u2011\u2212])\s+|\s*[\u2013-\u2015]\s+|\s+[\u2013-\u2015]/;

/** A line written `artist - title`, in its two parts at the first divider, or
 *  the whole line as the title when it has none. */
export function splitCue(text: string): { artist: string | null; title: string } {
  const m = DIVIDER.exec(text);
  const artist = m ? text.slice(0, m.index).trim() : "";
  const title = m ? text.slice(m.index + m[0].length).trim() : "";
  return artist && title ? { artist, title } : { artist: null, title: text };
}

/** The lines of a mix as the library and the stars are asked about them. */
export function mixLines(text: string): CueLine[] {
  return parseNdj(text).cues.map((c) => {
    const { artist, title } = splitCue(c.text);
    return { artist: artist ?? "", title };
  });
}

/** A mix by its file, and by the names in its `[ar:]` and `[ti:]`. */
export function mixOf(path: string, text: string): Mix {
  const { headers } = parseNdj(text);
  const value = (name: string) =>
    headers.find((h) => h.toLowerCase().startsWith(`[${name}:`))?.slice(name.length + 2, -1).trim() || null;
  return { path, artist: value("ar"), title: value("ti") };
}

/** The timed track playing at `ms`, or -1 before the first. */
export function activeCue(cues: Cue[], ms: number): number {
  let found = -1;
  let best = -1;
  cues.forEach((c, i) => {
    if (c.t !== null && c.t <= ms && c.t >= best) {
      best = c.t;
      found = i;
    }
  });
  return found;
}

/** The first track without a time at or after `from`, or -1. */
export function nextUntimed(cues: Cue[], from = 0): number {
  return cues.findIndex((c, i) => i >= from && c.t === null);
}

/** The first line whose time is not after the one before it, or -1. */
export function outOfOrder(cues: Cue[]): number {
  let last = -1;
  for (let i = 0; i < cues.length; i++) {
    const t = cues[i].t;
    if (t === null) continue;
    if (t <= last) return i;
    last = t;
  }
  return -1;
}

/** Give track `i` the time `ms`. Throws, in words for the user, if that would
 *  put the list out of order or past the end. `durationMs` 0 = not known. */
export function setCue(doc: Ndj, i: number, ms: number, durationMs = 0): Ndj {
  const t = Math.max(0, Math.round(ms / 10) * 10);
  if (durationMs > 0 && t >= durationMs) throw new Error("That is past the end of the mix.");
  for (let j = i - 1; j >= 0; j--) {
    const p = doc.cues[j].t;
    if (p === null) continue;
    if (t <= p) throw new Error(`Track ${j + 1} already starts at ${stamp(p)}, so track ${i + 1} must be later.`);
    break;
  }
  for (let j = i + 1; j < doc.cues.length; j++) {
    const n = doc.cues[j].t;
    if (n === null) continue;
    if (t >= n) throw new Error(`Track ${j + 1} already starts at ${stamp(n)}, so track ${i + 1} must be earlier.`);
    break;
  }
  return withTime(doc, i, t);
}

/** The track to mark at `ms` when none is picked: the first without a time
 *  between the timed ones either side of it, or -1 if they all have one. */
export function untimedAt(cues: Cue[], ms: number): number {
  let i = 0;
  cues.forEach((c, j) => {
    if (c.t !== null && c.t <= ms) i = j + 1;
  });
  return i < cues.length && cues[i].t === null ? i : -1;
}

/** `ms`, kept between the timed tracks either side of track `i`. */
export function withinRoom(cues: Cue[], i: number, ms: number, durationMs: number): number {
  const before = cues.slice(0, i).reverse().find((c) => c.t !== null)?.t;
  const after = cues.slice(i + 1).find((c) => c.t !== null)?.t;
  const low = before == null ? 0 : before + 1000;
  const high = (after ?? durationMs) - 1000;
  return Math.max(low, Math.min(high, ms));
}

/** How far one step moves a cue, in ms, once − or + has been held this long:
 *  slow enough at first to stop on a beat, then minutes in a few seconds. */
export function holdStep(heldMs: number): number {
  return heldMs < 1500 ? 500 : heldMs < 3000 ? 2000 : 5000;
}

export function clearCue(doc: Ndj, i: number): Ndj {
  return withTime(doc, i, null);
}

function withTime(doc: Ndj, i: number, t: number | null): Ndj {
  return { ...doc, cues: doc.cues.map((c, j) => (j === i ? { ...c, t } : c)) };
}
