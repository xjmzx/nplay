import { useEffect, useState } from "react";
import { ArrowLeftRight, Disc3, Star, X } from "lucide-react";
import { cn } from "../lib/cn";
import { mixLines, mixOf } from "../lib/ndj";
import { listStars, setStar, trackNdj, unplacedStars, type StarredTrack } from "../lib/tauri";
import { ownedTitle } from "./Tracklist";

/** The stars on unknown tracks whose line can't be told any more. Those of a
 *  mix that can't be read here are left out: nothing is known about them. */
async function findUnplaced(stars: StarredTrack[]): Promise<Set<number>> {
  const mixes = new Set(stars.filter((s) => !s.named).map((s) => s.mix.path));
  const found = await Promise.all(
    [...mixes].map(async (path) => {
      const text = await trackNdj(path).catch(() => null);
      return text === null ? [] : unplacedStars(mixOf(path, text), mixLines(text));
    }),
  );
  return new Set(found.flat());
}

function mixName({ path, artist, title }: StarredTrack["mix"]): string {
  if (title) return artist ? `${artist} - ${title}` : title;
  return (path.split(/[\\/]/).pop() ?? path).replace(/\.[^.]+$/, "");
}

// The mix without its album and number, as ripped files are often named in full.
const shortMix = (name: string) => name.replace(/^.* - \d{1,3} - (?=.)/, "");

// Every starred track, wherever it was starred. The ones not in this library
// are the wants: nothing marks them as such, and each leaves once it is here.
export function Stars({
  onClose,
  onChanged,
  onCarry,
}: {
  onClose: () => void;
  onChanged: () => void;
  /** Take them to another device. */
  onCarry: () => void;
}) {
  const [stars, setStars] = useState<StarredTrack[] | null>(null);
  const [unplaced, setUnplaced] = useState<Set<number>>(new Set());
  // Taken away while the list is open: they stay in it, to be put back.
  const [off, setOff] = useState<Set<number>>(new Set());
  const [wantsOnly, setWantsOnly] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    (async () => {
      const all = await listStars();
      if (!alive) return;
      setStars(all);
      const lost = await findUnplaced(all);
      if (alive) setUnplaced(lost);
    })().catch((e) => alive && setError(String(e)));
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose]);

  const toggle = async (id: number) => {
    const on = off.has(id);
    try {
      await setStar(id, on);
      setError(null);
      setOff((was) => {
        const next = new Set(was);
        if (on) next.delete(id);
        else next.add(id);
        return next;
      });
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  };

  const wants = (stars ?? []).filter((s) => s.owned.length === 0);
  const shown = wantsOnly ? wants : (stars ?? []);
  const tab = (on: boolean) =>
    cn("px-2 py-1 text-xs whitespace-nowrap shrink-0", on ? "bg-accent/20 text-accent" : "bg-surface/60 text-fg/70 hover:text-fg");

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-6" onClick={onClose}>
      <div
        role="dialog"
        aria-label="Starred tracks"
        className="w-full max-w-2xl max-h-full flex flex-col bg-panel border border-surface shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 px-4 py-3 border-b border-surface">
          <Star size={16} className="text-accent shrink-0" />
          <h2 className="text-sm font-semibold text-fg flex-1 truncate">Of interest</h2>
          <button onClick={() => setWantsOnly(false)} aria-pressed={!wantsOnly} className={tab(!wantsOnly)}>
            All {stars?.length ?? ""}
          </button>
          <button onClick={() => setWantsOnly(true)} aria-pressed={wantsOnly} className={tab(wantsOnly)}>
            Not here {stars ? wants.length : ""}
          </button>
          <button
            onClick={onCarry}
            className="p-1.5 text-muted hover:text-fg"
            title="My listening: save or load stars, tracklists and playlists"
            aria-label="My listening"
          >
            <ArrowLeftRight size={14} />
          </button>
          <button onClick={onClose} className="p-1.5 text-muted hover:text-fg" title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>

        <div className="overflow-y-auto px-4 py-3 text-sm">
          {error && (
            <p className="mb-2 text-xs text-alert" role="alert">
              {error}
            </p>
          )}
          {stars && shown.length === 0 && (
            <p className="text-fg/70">
              {stars.length === 0
                ? "Nothing starred yet. Click the star beside a track in a mix's tracklist."
                : "Every starred track is in this library."}
            </p>
          )}
          <ul className="divide-y divide-surface/60">
            {shown.map((s) => (
              <li key={s.id} className="flex items-center gap-3 py-2">
                <div className={cn("min-w-0 flex-1", off.has(s.id) && "opacity-50")}>
                  <p className="text-fg/90 break-words">{s.artist ? `${s.artist} - ${s.title}` : s.title}</p>
                  <p className="text-xs text-fg/60 truncate" title={mixName(s.mix)}>
                    in {shortMix(mixName(s.mix))}
                  </p>
                  {unplaced.has(s.id) && <p className="text-xs text-warn">its line there has changed</p>}
                </div>
                {s.owned.length > 0 && (
                  <span role="img" aria-label={ownedTitle(s.owned)} title={ownedTitle(s.owned)} className="shrink-0 text-accent">
                    <Disc3 size={14} />
                  </span>
                )}
                <button
                  onClick={() => void toggle(s.id)}
                  aria-pressed={!off.has(s.id)}
                  aria-label="Star this track"
                  title={off.has(s.id) ? "Star it again" : "Starred: click to remove"}
                  className={cn("shrink-0 p-1", off.has(s.id) ? "text-muted hover:text-accent" : "text-accent")}
                >
                  <Star size={14} fill={off.has(s.id) ? "none" : "currentColor"} />
                </button>
              </li>
            ))}
          </ul>
        </div>
      </div>
    </div>
  );
}
