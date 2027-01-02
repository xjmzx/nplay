import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { ArrowLeftRight, Plus, X } from "lucide-react";
import { cn } from "../lib/cn";
import {
  PHONE,
  deviceName,
  loadListening,
  readTextFile,
  readable,
  saveListening,
  writeTo,
  type ChosenPlaylist,
  type ListeningItem,
  type ListeningOutcome,
} from "../lib/tauri";
import { parseXspf } from "../lib/xspf";

const CHOSEN_KEY = "nplay.listening.playlists";
const SAVED_KEY = "nplay.listening.saved";
const LOADED_KEY = "nplay.listening.loaded";

const BTN = "px-3 py-1.5 text-xs bg-surface/60 text-fg/90 hover:text-fg disabled:opacity-50 disabled:pointer-events-none";
const MAIN = "px-3 py-1.5 text-xs bg-accent/20 text-accent hover:bg-accent/30 disabled:opacity-50 disabled:pointer-events-none";

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;
const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

function storedPaths(): string[] {
  try {
    const v: unknown = JSON.parse(localStorage.getItem(CHOSEN_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((p): p is string => typeof p === "string") : [];
  } catch {
    return [];
  }
}

/** Choose a playlist to travel, as saving one on a phone does. */
export function takeAlong(path: string) {
  const paths = storedPaths();
  if (!paths.includes(path)) localStorage.setItem(CHOSEN_KEY, JSON.stringify([...paths, path]));
}

/** The chosen playlists as they are now, and the ones that can't be read. */
async function readChosen(paths: string[]): Promise<{ lists: ChosenPlaylist[]; lost: string[] }> {
  const lists: ChosenPlaylist[] = [];
  const lost: string[] = [];
  for (const path of paths) {
    try {
      const text = await readTextFile(path);
      const entries = parseXspf(text);
      if (entries.length) lists.push({ path, text, entries });
      else lost.push(path);
    } catch {
      lost.push(path);
    }
  }
  return { lists, lost };
}

const WHY = {
  noBase: "the two lists differ, and nplay can't tell which is newer",
  sameTrack: "a track has another time on each",
  lines: "the tracks in the two lists differ",
  order: "joined, the times would be out of order",
};

const timed = (n: [number, number] | null) => (n ? `${n[0]} of ${n[1]} timed` : "none");

function says(i: ListeningItem, playlist: boolean): string {
  switch (i.what) {
    case "new":
      return playlist ? `new here, ${count(i.theirs?.[1] ?? 0, "track")}` : `new here, ${timed(i.theirs)}`;
    case "updated":
      return playlist
        ? `changed there: ${i.mine?.[1] ?? 0} tracks becomes ${i.theirs?.[1] ?? 0}`
        : `changed there: ${timed(i.mine)} becomes ${timed(i.theirs)}`;
    case "merged":
      return "marked on both devices: the times are joined";
    case "waiting":
      return "this mix isn't here: its list is kept until it is";
    case "otherEdit":
      return "this mix has another length here, so the times don't fit: kept, not used";
    case "beside":
      return "changed on both devices: the other one is saved beside yours";
    case "failed":
      return i.error ?? "failed";
    case "ask":
      return i.why ? WHY[i.why] : "";
    default:
      return "";
  }
}

const quiet = (i: ListeningItem) => i.what === "same" || i.what === "older";

function Items({
  title,
  items,
  playlist = false,
  choices,
  onChoose,
}: {
  title: string;
  items: ListeningItem[];
  playlist?: boolean;
  choices?: Record<string, string>;
  onChoose?: (key: string, pick: string) => void;
}) {
  // A phone holds few of the mixes, so the others are only counted.
  const away = PHONE ? items.filter((i) => i.what === "waiting").length : 0;
  const shown = items.filter((i) => !quiet(i) && !(away && i.what === "waiting"));
  if (!items.length) return null;
  const rest = items.length - shown.length - away;
  return (
    <section className="mt-3">
      <h3 className="text-xs font-semibold text-fg/70">{title}</h3>
      <ul className="divide-y divide-surface/60">
        {shown.map((i) => (
          <li key={i.key} className="py-1.5">
            <p className="text-fg/90 break-words">{i.name}</p>
            <p className={cn("text-xs break-words", i.what === "failed" ? "text-alert" : i.what === "ask" ? "text-warn" : "text-fg/60")}>
              {says(i, playlist)}
            </p>
            {i.what === "ask" && onChoose && (
              <div className="mt-1 flex flex-wrap gap-1" role="group" aria-label={`Which list for ${i.name}`}>
                {[
                  ["mine", `Keep this device's (${timed(i.mine)})`],
                  ["theirs", `Use the file's (${timed(i.theirs)})`],
                  ["", "Decide later"],
                ].map(([pick, label]) => {
                  const on = (choices?.[i.key] ?? "") === pick;
                  return (
                    <button
                      key={pick}
                      onClick={() => onChoose(i.key, pick)}
                      aria-pressed={on}
                      className={cn("px-2 py-1 text-xs", on ? "bg-accent/20 text-accent" : "bg-surface/60 text-fg/70 hover:text-fg")}
                    >
                      {label}
                    </button>
                  );
                })}
              </div>
            )}
          </li>
        ))}
        {away > 0 && (
          <li className="py-1.5 text-xs text-fg/60">{count(away, "list")} for mixes that aren't on this phone, kept until they are</li>
        )}
        {rest > 0 && <li className="py-1.5 text-xs text-fg/60">{rest} with nothing new</li>}
      </ul>
    </section>
  );
}

// Carry stars, tracklists and chosen playlists between one's own devices, as a
// file (docs/my-listening.md). Loading is always shown first.
export function Listening({
  busy,
  playlistDir,
  onClose,
  onLoaded,
}: {
  /** Why nothing may be loaded now: a list is being edited. */
  busy: string | null;
  playlistDir: string | null;
  onClose: () => void;
  /** With the playlist files that were written over. */
  onLoaded: (replaced: string[]) => void;
}) {
  const [paths, setPaths] = useState(storedPaths);
  const [lost, setLost] = useState<string[]>([]);
  const [working, setWorking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [done, setDone] = useState<string | null>(null);
  const [preview, setPreview] = useState<{ path: string; outcome: ListeningOutcome } | null>(null);
  const [choices, setChoices] = useState<Record<string, string>>({});

  useEffect(() => {
    localStorage.setItem(CHOSEN_KEY, JSON.stringify(paths));
  }, [paths]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && !working && onClose();
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [onClose, working]);

  const run = async (work: () => Promise<void>) => {
    setWorking(true);
    setError(null);
    setDone(null);
    try {
      await work();
    } catch (e) {
      setError(String(e));
    } finally {
      setWorking(false);
    }
  };

  const read = async () => {
    const r = await readChosen(paths);
    setLost(r.lost);
    return r.lists;
  };

  const choose = () =>
    run(async () => {
      const picked = await open({
        multiple: true,
        defaultPath: playlistDir ?? undefined,
        filters: [{ name: "XSPF playlist", extensions: ["xspf"] }],
      });
      if (!picked) return;
      // Two of one name would be taken for one playlist on another device.
      const names = new Set(paths.map((p) => fileName(p).toLowerCase()));
      const fresh = picked.filter((p) => !paths.includes(p));
      const clash = fresh.filter((p) => names.has(fileName(p).toLowerCase()));
      setPaths([...paths, ...fresh.filter((p) => !clash.includes(p))]);
      if (clash.length) setError(`Another chosen playlist already has this name: ${clash.map(fileName).join(", ")}`);
    });

  const doSave = () =>
    run(async () => {
      const lists = await read();
      const dest = await save({
        defaultPath: PHONE
          ? "nplay-listening-phone.json"
          : (localStorage.getItem(SAVED_KEY) ?? `nplay-listening-${await deviceName()}.json`),
        filters: [{ name: "My listening", extensions: ["json"] }],
      });
      if (!dest) return;
      let s = { stars: 0, starsLeft: 0, tracklists: 0, playlists: 0 };
      const name = await writeTo(dest, async (path) => {
        s = await saveListening(path, lists);
      });
      if (!PHONE) localStorage.setItem(SAVED_KEY, dest);
      const left = s.starsLeft
        ? ` ${count(s.starsLeft, "star")} on unknown tracks stayed here: there is no name to send.`
        : "";
      setDone(
        `Saved ${count(s.stars, "star")}, ${count(s.tracklists, "tracklist")} and ${count(s.playlists, "playlist")} to ${name}.${left}`,
      );
    });

  const pick = () =>
    run(async () => {
      const picked = await open({
        multiple: false,
        defaultPath: (!PHONE && (localStorage.getItem(LOADED_KEY) ?? localStorage.getItem(SAVED_KEY))) || undefined,
        // Android goes by a file's type, and may not know this one's.
        filters: PHONE ? undefined : [{ name: "My listening", extensions: ["json"] }],
      });
      if (!picked) return;
      const path = await readable(picked);
      const outcome = await loadListening(path, await read(), {}, true);
      if (!PHONE) localStorage.setItem(LOADED_KEY, path);
      setChoices({});
      setPreview({ path, outcome });
    });

  const apply = () =>
    run(async () => {
      if (!preview) return;
      const lists = await read();
      const answers = Object.fromEntries(Object.entries(choices).filter(([, v]) => v));
      const o = await loadListening(preview.path, lists, answers, false);
      // What arrived goes on travelling from here.
      setPaths((was) => [...was, ...o.playlistPaths.filter((p) => !was.includes(p))]);
      const over = new Set(o.playlists.filter((p) => p.what === "updated").map((p) => p.key));
      onLoaded(lists.map((l) => l.path).filter((p) => over.has(fileName(p).toLowerCase().replace(/\.xspf$/, ""))));
      const failed = [...o.tracklists, ...o.playlists].filter((i) => i.what === "failed");
      setPreview(null);
      setDone(`Loaded ${fileName(preview.path)}.`);
      if (failed.length) setError(failed.map((i) => `${i.name}: ${i.error}`).join("\n"));
    });

  const o = preview?.outcome;
  const changes =
    o !== undefined &&
    (o.stars.added.length + o.stars.removed.length > 0 || [...o.tracklists, ...o.playlists].some((i) => !quiet(i)));

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-6" onClick={() => !working && onClose()}>
      <div
        role="dialog"
        aria-label="My listening"
        className="w-full max-w-2xl max-h-full flex flex-col bg-panel border border-surface shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 px-4 py-3 border-b border-surface">
          <ArrowLeftRight size={16} className="text-accent shrink-0" />
          <h2 className="text-sm font-semibold text-fg flex-1">My listening</h2>
          <button onClick={onClose} disabled={working} className="p-1.5 text-muted hover:text-fg" title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>

        <div className="overflow-y-auto px-4 py-3 text-sm">
          {error && (
            <p className="mb-2 text-xs text-alert whitespace-pre-line break-words" role="alert">
              {error}
            </p>
          )}
          {done && (
            <p className="mb-2 text-xs text-accent break-words" role="status">
              {done}
            </p>
          )}
          {o ? (
            <>
              <p className="text-fg/80">
                {fileName(preview!.path)}, saved {new Date(o.savedAt * 1000).toLocaleString()}.{" "}
                {changes ? "Loading it would do this:" : "There is nothing new in it."}
              </p>
              {o.stars.added.length + o.stars.removed.length > 0 && (
                <section className="mt-3">
                  <h3 className="text-xs font-semibold text-fg/70">Stars</h3>
                  {o.stars.added.length > 0 && <p className="py-1 text-fg/90 break-words">Added: {o.stars.added.join(", ")}</p>}
                  {o.stars.removed.length > 0 && (
                    <p className="py-1 text-fg/90 break-words">Taken away there since: {o.stars.removed.join(", ")}</p>
                  )}
                </section>
              )}
              <Items
                title="Tracklists"
                items={o.tracklists}
                choices={choices}
                onChoose={(key, v) => setChoices((was) => ({ ...was, [key]: v }))}
              />
              <Items title="Playlists" items={o.playlists} playlist />
            </>
          ) : (
            <>
              <p className="text-fg/80">
                Your stars and the tracklists of your mixes, in one file for your own other devices. Loading brings in what
                changed there. Nothing is deleted here because the file lacks it.
              </p>
              <h3 className="mt-4 text-xs font-semibold text-fg/70">Playlists to include</h3>
              {paths.length === 0 && (
                <p className="py-1.5 text-xs text-fg/60">{PHONE ? "None yet. One you save on this phone is added here." : "None chosen."}</p>
              )}
              <ul className="divide-y divide-surface/60">
                {paths.map((p) => (
                  <li key={p} className="flex items-center gap-2 py-1.5">
                    <span className="flex-1 min-w-0 text-fg/90 break-words" title={p}>
                      {fileName(p).replace(/\.xspf$/i, "")}
                      {lost.includes(p) && <span className="text-xs text-warn"> · can't be read, or is empty</span>}
                    </span>
                    <button
                      onClick={() => setPaths(paths.filter((x) => x !== p))}
                      disabled={working}
                      className="p-1 text-muted hover:text-fg"
                      title="Leave it out. The playlist itself stays."
                      aria-label={`Leave out ${fileName(p)}`}
                    >
                      <X size={12} />
                    </button>
                  </li>
                ))}
              </ul>
              {!PHONE && (
                <button onClick={() => void choose()} disabled={working} className={cn(BTN, "mt-2 inline-flex items-center gap-1")}>
                  <Plus size={12} /> Choose playlists
                </button>
              )}
            </>
          )}
          {busy && <p className="mt-3 text-xs text-warn">{busy}</p>}
        </div>

        <footer className="flex items-center justify-end gap-2 px-4 py-3 border-t border-surface">
          {o ? (
            <>
              <button onClick={() => setPreview(null)} disabled={working} className={BTN}>
                Back
              </button>
              <button onClick={() => void apply()} disabled={working || busy !== null} className={MAIN}>
                {changes ? "Load" : "OK"}
              </button>
            </>
          ) : (
            <>
              <button onClick={() => void pick()} disabled={working} className={BTN}>
                Load from a file…
              </button>
              <button onClick={() => void doSave()} disabled={working} className={MAIN}>
                Save to a file…
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
