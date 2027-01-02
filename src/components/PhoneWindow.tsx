import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { LibraryBig, ListMusic, Plus, Smartphone, Undo2, X } from "lucide-react";
import { cn } from "../lib/cn";
import { matches, searchKey } from "../lib/search";
import {
  CABLE,
  listAllTracks,
  loadListening,
  ownPlaylists,
  phoneFollows,
  phoneLook,
  phoneStop,
  phoneSync,
  shareAskForScan,
  shareLook,
  shareSend,
  shareSendDiscography,
  wifiForget,
  wifiPair,
  type Album,
  type FlatTrack,
  type LibraryCollection,
  type PhoneAsk,
  type PhoneFollow,
  type PhoneLook,
  type ShareLook,
} from "../lib/tauri";
import { readChosen, storedPaths, takeAlong } from "../lib/travel";
import { Items, quiet } from "./Listening";

const SHOWN = 30;

function amount(bytes: number): string {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.ceil(bytes / 1e6)} MB`;
}
const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;
const trackName = (t: FlatTrack) => `${t.artist} – ${t.title}`;
const playlistName = (path: string) => (path.split("/").pop() ?? path).replace(/\.xspf$/i, "");
const keyOf = (f: PhoneFollow) => `${f.kind} ${f.id}`;
const ICON = { playlist: ListMusic, collection: LibraryBig };
const named = (a: Album) => `${a.artist} – ${a.album}`;

const SMALL = "p-1 text-muted hover:text-fg shrink-0 disabled:opacity-40";

/** What is on the phone at the other end of the cable or the Wi-Fi, and what Sync will add
 *  and remove. The rules are in src-tauri/src/phone.rs. */
export function PhoneWindow({
  albums,
  add,
  setAdd,
  follow,
  setFollow,
  collections,
  playlistFile,
  busy: editing,
  onLoaded,
  onClose,
}: {
  albums: Album[];
  /** Folders of albums and files of tracks to put on the phone. Kept between
   *  sessions, as `follow` is. */
  add: string[];
  setAdd: (change: (dirs: string[]) => string[]) => void;
  /** Playlists and collections to keep on the phone that aren't yet. */
  follow: PhoneFollow[];
  setFollow: (change: (f: PhoneFollow[]) => PhoneFollow[]) => void;
  collections: LibraryCollection[];
  /** The file of the playlist on screen. */
  playlistFile: string | null;
  /** Why my listening can't be loaded now. */
  busy: string | null;
  /** With the playlist files that were written over. */
  onLoaded: (replaced: string[]) => void;
  onClose: () => void;
}) {
  const [look, setLook] = useState<PhoneLook | null>(null);
  const [remove, setRemove] = useState<string[]>([]);
  const [share, setShare] = useState<ShareLook | null>(null);
  const [choices, setChoices] = useState<Record<string, string>>({});
  const [find, setFind] = useState("");
  const [at, setAt] = useState<{ album: string; done: number; total: number } | null>(null);
  const [said, setSaid] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  // Those followed on the phone already, and the ones to stop following.
  const [known, setKnown] = useState<PhoneFollow[] | null>(null);
  const [dropped, setDropped] = useState<string[]>([]);

  // Looking for it at home can take longer than the time between two looks.
  const reading = useRef<Promise<void> | null>(null);
  const reread = useCallback(
    () =>
      (reading.current ??= phoneFollows()
        .then(setKnown, (e) => {
          setKnown([]);
          setError(String(e));
        })
        .finally(() => (reading.current = null))),
    [],
  );
  useEffect(() => void reread(), [reread]);

  const ask = useCallback(async (): Promise<PhoneAsk> => {
    const on = (known ?? []).filter((f) => !dropped.includes(keyOf(f)));
    const follows = [...on, ...follow.filter((f) => !on.some((o) => keyOf(o) === keyOf(f)))];
    const { lists } = await readChosen(follows.filter((f) => f.kind === "playlist").map((f) => f.id));
    return {
      add,
      remove,
      follows: follows.map((f) => ({ ...f, entries: lists.find((l) => l.path === f.id)?.entries ?? null })),
    };
  }, [add, remove, known, dropped, follow]);

  // Only the latest answer counts.
  const turn = useRef(0);
  const [looking, setLooking] = useState(false);
  useEffect(() => {
    if (known === null) return;
    const mine = ++turn.current;
    setLooking(true);
    ask()
      .then(phoneLook)
      .then(
        (l) => mine === turn.current && setLook(l),
        (e) => mine === turn.current && setError(String(e)),
      )
      .finally(() => mine === turn.current && setLooking(false));
  }, [ask, known]);
  // Until there is a phone, keep looking for one.
  const open = look?.cable === "open";
  useEffect(() => {
    if (open || at) return;
    const t = setInterval(() => void reread(), 3000);
    return () => clearInterval(t);
  }, [open, at, reread]);
  // Adding an album again takes back that it was to go. Only on a new answer: the
  // last one is from before the removal was asked for.
  useEffect(() => {
    const again = new Set(look?.wanted.map((w) => w.rel.toLowerCase()));
    if (remove.some((r) => again.has(r.toLowerCase()))) setRemove((rs) => rs.filter((r) => !again.has(r.toLowerCase())));
  }, [look]);
  useEffect(() => {
    const un = listen<{ album: string; done: number; total: number }>("phone-progress", (e) => setAt(e.payload));
    return () => void un.then((f) => f());
  }, []);

  // A playlist kept on the phone goes there itself too, not only its music.
  const kept = [...(known ?? []), ...follow].filter((f) => f.kind === "playlist" && !dropped.includes(keyOf(f))).map((f) => f.id).join("\n");
  const travelling = useCallback(() => [...new Set([...storedPaths(), ...kept.split("\n").filter(Boolean)])], [kept]);
  const refreshShare = useCallback(async () => {
    try {
      setShare(await shareLook((await readChosen(travelling())).lists));
    } catch (e) {
      setShare(null);
      // Sync was closed on the phone: no error, only look for it again.
      if (String(e).includes("isn't connected any more")) return void reread();
      // What went wrong before says more.
      setError((was) => was ?? String(e));
    }
  }, [travelling, reread]);
  // When it is plugged in, and on coming back from the phone.
  useEffect(() => {
    if (!open) return setShare(null);
    setError(null);
    void refreshShare();
  }, [open, refreshShare]);
  useEffect(() => {
    if (!open || at) return;
    const back = () => void refreshShare();
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, [open, at, refreshShare]);

  // Over Wi-Fi nplay is open there, and takes in or leaves things meanwhile.
  const over = look?.over ?? null;
  useEffect(() => {
    if (!over || at) return;
    const t = setInterval(() => void refreshShare(), 10000);
    return () => clearInterval(t);
  }, [over, at, refreshShare]);

  const [code, setCode] = useState("");
  const [address, setAddress] = useState("");
  const [pairing, setPairing] = useState<"no" | "now" | "failed">("no");
  const [another, setAnother] = useState(false);
  async function pair() {
    setPairing("now");
    setError(null);
    try {
      await wifiPair(code, address);
      setCode("");
      setPairing("no");
      setAnother(false);
      await reading.current;
      await reread();
    } catch (e) {
      setError(String(e));
      setPairing("failed");
    }
  }

  const byDir = useMemo(() => new Map(albums.map((a) => [a.dir, a])), [albums]);
  // Tracks are many, so only once they are looked for.
  const [tracks, setTracks] = useState<FlatTrack[] | null>(null);
  const wantTracks = find.trim().length > 1 || add.some((d) => !byDir.has(d));
  useEffect(() => {
    if (wantTracks && !tracks) listAllTracks().then(setTracks, (e) => setError(String(e)));
  }, [wantTracks, tracks]);
  const byPath = useMemo(() => new Map(tracks?.map((t) => [t.path, t])), [tracks]);
  const [playlists, setPlaylists] = useState<string[]>([]);
  useEffect(() => {
    ownPlaylists().then(
      (own) => setPlaylists([...new Set([...own, ...storedPaths(), ...(playlistFile ? [playlistFile] : [])])]),
      () => {},
    );
  }, [playlistFile]);

  const found = useMemo(() => {
    const words = find.trim().split(/\s+/).filter(Boolean).map(searchKey);
    if (!words.length) return null;
    const fits = (s: string) => words.every((w) => matches(s, w));
    const on = [...(known ?? []), ...follow].map(keyOf);
    const lists: PhoneFollow[] = [
      ...collections.map((c) => ({ kind: "collection" as const, id: String(c.id), name: c.name })),
      ...playlists.map((p) => ({ kind: "playlist" as const, id: p, name: playlistName(p) })),
    ];
    return {
      lists: lists.filter((f) => fits(f.name) && !on.includes(keyOf(f))),
      albums: albums.filter((a) => a.here && !add.includes(a.dir) && fits(named(a))),
      tracks: (tracks ?? []).filter((t) => !t.isVideo && !add.includes(t.path) && fits(trackName(t))),
    };
  }, [albums, tracks, collections, playlists, known, follow, find, add]);

  const lists = [...(known ?? []), ...follow.filter((f) => !known?.some((k) => keyOf(k) === keyOf(f)))];
  const plan = new Map(look?.wanted.map((w) => [w.dir, w]));
  const changes = !!look?.changes;
  const left = look?.free == null ? null : look.free - look.add.bytes + look.remove.bytes;
  const busy = at !== null;
  const heard = share?.listening;
  // A mix that isn't here, or is another edit, is no news: it stays so.
  const news = (heard ? [...heard.tracklists, ...heard.playlists] : []).filter(
    (i) => !quiet(i) && i.what !== "waiting" && i.what !== "otherEdit",
  );
  const starred = (heard?.stars.added.length ?? 0) + (heard?.stars.removed.length ?? 0);
  const carry = starred > 0 || news.length > 0 || !!share?.send || share?.discography === "send";

  function toggleRemove(rel: string) {
    setRemove((r) => (r.includes(rel) ? r.filter((x) => x !== rel) : [...r, rel]));
    // An unfinished one is waiting to be added as well: now it isn't.
    const same = look?.wanted.filter((w) => w.rel.toLowerCase() === rel.toLowerCase()).map((w) => w.dir) ?? [];
    if (same.length) setAdd((a) => a.filter((d) => !same.includes(d)));
  }

  async function run() {
    setSaid(null);
    setError(null);
    setAt({ album: "", done: 0, total: look?.add.bytes ?? 0 });
    try {
      // What was done on the phone first, before anything there changes.
      let sent = false;
      travelling().forEach(takeAlong);
      if (carry && share?.path) {
        const { lists } = await readChosen(storedPaths());
        const answers = Object.fromEntries(Object.entries(choices).filter(([, v]) => v));
        const o = await loadListening(share.path, lists, answers, false);
        o.playlistPaths.forEach(takeAlong);
        const over = new Set(o.playlists.filter((p) => p.what === "updated").map((p) => p.key));
        onLoaded(lists.map((l) => l.path).filter((p) => over.has((p.split("/").pop() ?? p).toLowerCase().replace(/\.xspf$/, ""))));
        setChoices({});
        sent = await shareSend((await readChosen(storedPaths())).lists);
        const failed = [...o.tracklists, ...o.playlists].filter((i) => i.what === "failed");
        if (failed.length) setError(failed.map((i) => `${i.name}: ${i.error}`).join("\n"));
        if (share.discography === "send") {
          if (!(await shareSendDiscography())) {
            setSaid("Stopped. Sync again to finish.");
            return;
          }
          sent = true;
        }
      }
      // Read again: a playlist may just have come from the phone.
      const d = await phoneSync(await ask());
      if (share?.ready && (d.added || d.removed)) await shareAskForScan();
      const parts = [
        d.added && `${count(d.added, "track")} added`,
        d.removed && `${count(d.removed, "track")} removed`,
        d.kept && `${count(d.kept, "changed file")} left there`,
      ].filter(Boolean);
      const after = over
        ? ""
        : share?.ready
        ? "nplay on the phone takes it in when it is open."
        : "Press scan in nplay on the phone to see it.";
      setSaid(
        d.stopped
          ? "Stopped. Sync again to finish."
          : `${parts.length ? `${parts.join(", ")}. ` : "Done. "}${parts.length || sent ? after : ""}`,
      );
      if (!d.stopped) {
        const went = new Set(look?.wanted.filter((w) => w.what === "add" || w.what === "stays").map((w) => w.dir));
        setAdd((a) => a.filter((x) => !went.has(x)));
        setFollow(() => []);
        setRemove([]);
        setDropped([]);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setAt(null);
      void reread();
      void refreshShare();
    }
  }

  // For a code: there is no paired phone to wait for, or this is another one.
  const asking = another || !look?.phones.length;

  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/60 p-6" onClick={busy ? undefined : onClose}>
      <div
        role="dialog"
        aria-label="Phone"
        className="w-full max-w-xl max-h-full flex flex-col bg-panel border border-surface shadow-xl"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="flex items-center gap-2 px-4 py-3 border-b border-surface">
          <Smartphone size={16} className="text-accent shrink-0" />
          <h2 className="text-sm font-semibold text-fg flex-1 min-w-0 truncate">Phone{over && <span className="font-normal text-fg/60"> · {over}, over Wi-Fi</span>}</h2>
          {look?.free != null && <span className="text-xs text-fg/60">{amount(look.free)} free</span>}
          <button onClick={onClose} disabled={busy} className={SMALL} title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>

        <div className="overflow-y-auto px-4 py-3 text-sm">
          {error && <p className="mb-2 text-xs text-alert break-words" role="alert">{error}</p>}
          {said && <p className="mb-2 text-xs text-fg/80" role="status">{said}</p>}
          {look && !open && (
            <section className="mb-4 text-xs text-fg/80" aria-label="Connect the phone">
              {CABLE && (
                <p className="mb-2">
                  {look.cable === "closed"
                    ? "The phone shares no files yet. Unlock it, and choose File transfer in its USB notification."
                    : look.phones.length
                      ? "Not connected. Open Sync in nplay on the phone, or connect it with a cable."
                      : "No phone found. Connect it with a cable, unlock it, and choose File transfer."}
                </p>
              )}
              {!CABLE && look.phones.length > 0 && <p>Not connected. Open Sync in nplay on the phone.</p>}
              {!asking && (
                <button onClick={() => setAnother(true)} className="underline text-fg/60 hover:text-fg">
                  Pair another phone
                </button>
              )}
              {asking && (
                <p>
                  {CABLE && !look.phones.length ? "Or over Wi-Fi: open" : "Open"} Sync in nplay on the phone, and type the code it shows:
                </p>
              )}
              <form
                className={cn("mt-2 flex flex-wrap gap-2", !asking && "hidden")}
                onSubmit={(e) => {
                  e.preventDefault();
                  void pair();
                }}
              >
                <input
                  value={code}
                  onChange={(e) => setCode(e.target.value)}
                  placeholder="Code"
                  aria-label="Code"
                  spellCheck={false}
                  className="w-32 h-8 px-2 bg-surface text-fg text-sm font-mono uppercase placeholder:normal-case placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
                />
                {(pairing === "failed" || address) && (
                  <input
                    value={address}
                    onChange={(e) => setAddress(e.target.value)}
                    placeholder="Its address, if not found"
                    aria-label="Address"
                    spellCheck={false}
                    className="w-48 h-8 px-2 bg-surface text-fg text-sm placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
                  />
                )}
                <button disabled={!code.trim() || pairing === "now"} className="px-3 h-8 bg-accent/20 text-accent disabled:opacity-50">
                  {pairing === "now" ? "Looking…" : "Pair"}
                </button>
              </form>
              {look.phones.length > 0 && (
                <ul className="mt-2" aria-label="Paired phones">
                  {look.phones.map((p) => (
                    <li key={p.key} className="flex items-center gap-2">
                      <span className="flex-1 min-w-0 truncate">Paired: {p.name}</span>
                      <button
                        onClick={() => void wifiForget(p.key).then(reread, (e) => setError(String(e)))}
                        className={SMALL}
                        title="Forget this phone"
                        aria-label={`Forget ${p.name}`}
                      >
                        <X size={13} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          )}

          {share && (
            <section className="mb-4" aria-label="Besides the music">
              {share.error && <p className="mb-1 text-xs text-alert whitespace-pre-line break-words">From the phone: {share.error}</p>}
              {!share.ready ? (
                <p className="text-xs text-fg/60">
                  Open nplay on the phone once, and Sync also carries stars, tracklists, playlists and the discography.
                </p>
              ) : (
                <ul className="divide-y divide-surface/60">
                  <li className="flex gap-2 py-1.5">
                    <span className="flex-1">Stars, tracklists and playlists</span>
                    <span className="text-xs text-fg/60 shrink-0 self-center">
                      {[
                        (starred > 0 || news.length > 0) && `${count(starred + news.length, "change")} from the phone`,
                        (share.send || starred > 0 || news.length > 0) && "the phone gets yours",
                      ]
                        .filter(Boolean)
                        .join(", ") || "nothing new"}
                    </span>
                  </li>
                  <li className="flex gap-2 py-1.5">
                    <span className="flex-1">Discography</span>
                    <span className="text-xs text-fg/60 shrink-0 self-center">
                      {
                        {
                          none: "ndisc hasn't written one here",
                          same: "nothing new",
                          waiting: "sent: open nplay on the phone",
                          send: "the phone gets the newer one",
                          newer: "the phone's is newer",
                          other: "the phone has another person's",
                        }[share.discography]
                      }
                    </span>
                  </li>
                </ul>
              )}
              {heard && starred > 0 && (
                <div className="mt-2 text-xs text-fg/80 break-words">
                  {heard.stars.added.length > 0 && <p>Starred on the phone: {heard.stars.added.join(", ")}</p>}
                  {heard.stars.removed.length > 0 && <p>Stars taken away there: {heard.stars.removed.join(", ")}</p>}
                </div>
              )}
              {heard && news.length > 0 && (
                <>
                  <Items
                    title="Tracklists from the phone"
                    from="the phone"
                    items={heard.tracklists.filter((i) => news.includes(i))}
                    choices={choices}
                    onChoose={(key, v) => setChoices((was) => ({ ...was, [key]: v }))}
                  />
                  <Items title="Playlists from the phone" items={heard.playlists.filter((i) => news.includes(i))} playlist />
                </>
              )}
              {editing && carry && <p className="mt-2 text-xs text-warn">{editing}</p>}
            </section>
          )}

          <input
            value={find}
            onChange={(e) => setFind(e.target.value)}
            disabled={busy}
            placeholder="Find a release, track, playlist or collection to add…"
            aria-label="Find music to add"
            className="w-full h-8 px-2 bg-surface text-fg text-sm placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
          />
          {found && (
            <ul className="max-h-60 overflow-y-auto border border-t-0 border-surface" aria-label="Found">
              {[
                ...found.lists.map((f) => ({ key: keyOf(f), name: f.name, kind: f.kind as string, add: () => setFollow((l) => [...l, f]) })),
                ...found.albums.slice(0, SHOWN).map((a) => ({ key: a.dir, name: named(a), kind: "", add: () => setAdd((d) => [...d, a.dir]) })),
                ...found.tracks.slice(0, SHOWN).map((t) => ({ key: t.path, name: trackName(t), kind: "track", add: () => setAdd((d) => [...d, t.path]) })),
              ].map((r) => (
                <li key={r.key}>
                  <button
                    onClick={r.add}
                    disabled={busy}
                    title={r.key}
                    className="w-full flex items-center gap-2 px-2 py-1 text-left hover:bg-surface/60"
                  >
                    <Plus size={13} className="text-accent shrink-0" />
                    <span className="flex-1 min-w-0 truncate">{r.name}</span>
                    {r.kind && <span className="text-xs text-fg/60 shrink-0">{r.kind}</span>}
                  </button>
                </li>
              ))}
              {!found.lists.length && !found.albums.length && !found.tracks.length && (
                <li className="px-2 py-1 text-xs text-fg/60">{wantTracks && !tracks ? "Looking…" : "Nothing found."}</li>
              )}
              {(found.albums.length > SHOWN || found.tracks.length > SHOWN) && (
                <li className="px-2 py-1 text-xs text-fg/60">
                  and {Math.max(0, found.albums.length - SHOWN) + Math.max(0, found.tracks.length - SHOWN)} more
                </li>
              )}
            </ul>
          )}

          {lists.length > 0 && (
            <>
              <h3 className="mt-4 text-xs font-semibold text-fg/70">Playlists and collections</h3>
              <ul className="divide-y divide-surface/60" aria-label="Playlists and collections">
                {lists.map((f) => {
                  const Icon = ICON[f.kind];
                  const off = dropped.includes(keyOf(f));
                  const waiting = !known?.some((k) => keyOf(k) === keyOf(f));
                  const w = look?.follows.find((x) => keyOf(x) === keyOf(f));
                  return (
                    <li key={keyOf(f)} className="flex items-center gap-2 py-1.5">
                      <Icon size={13} className="text-muted shrink-0" />
                      <span className={cn("flex-1 min-w-0 truncate", off && "line-through text-fg/50")} title={f.id}>{f.name}</span>
                      <span className="text-xs text-fg/60 shrink-0">
                        {off
                          ? "to remove"
                          : !w && open && looking
                            ? "Looking…"
                          : w?.lost
                            ? waiting
                              ? "nothing of it found here"
                              : "not found here, its music stays"
                            : w &&
                              [
                                w.add.tracks > 0 && `${w.add.tracks} to add (${amount(w.add.bytes)})`,
                                w.remove.tracks > 0 && `${w.remove.tracks} to remove`,
                                !w.add.tracks && !w.remove.tracks && count(w.tracks, "track"),
                                w.missing > 0 && `${w.missing} not in the library`,
                              ]
                                .filter(Boolean)
                                .join(", ")}
                      </span>
                      <button
                        onClick={() =>
                          waiting
                            ? setFollow((l) => l.filter((x) => keyOf(x) !== keyOf(f)))
                            : setDropped((d) => (off ? d.filter((x) => x !== keyOf(f)) : [...d, keyOf(f)]))
                        }
                        disabled={busy}
                        className={SMALL}
                        title={waiting ? "Don't add" : off ? "Keep it on the phone" : "Remove from the phone"}
                        aria-label={`${waiting ? "Don't add" : off ? "Keep" : "Remove"} ${f.name}`}
                      >
                        {off ? <Undo2 size={13} /> : <X size={13} />}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}

          {add.length > 0 && (
            <>
              <h3 className="mt-4 text-xs font-semibold text-fg/70">To add</h3>
              <ul className="divide-y divide-surface/60" aria-label="To add">
                {add.map((d) => {
                  const a = byDir.get(d);
                  const t = byPath.get(d);
                  const w = plan.get(d);
                  return (
                    <li key={d} className="flex items-center gap-2 py-1.5">
                      <span className="flex-1 min-w-0 truncate" title={d}>{a ? named(a) : t ? trackName(t) : d.split("/").slice(-2).join(" – ")}</span>
                      <span className="text-xs text-fg/60 shrink-0">
                        {w?.what === "add"
                          ? amount(w.bytes)
                          : w?.what === "there"
                            ? "already there"
                            : w?.what === "stays"
                              ? "already there, will stay"
                            : w?.what === "yours"
                              ? "there already, copied by hand"
                              : w?.what === "gone"
                                ? "not in the library now"
                                : ""}
                      </span>
                      <button
                        onClick={() => setAdd((x) => x.filter((y) => y !== d))}
                        disabled={busy}
                        className={SMALL}
                        title="Don't add"
                        aria-label={`Don't add ${a?.album ?? t?.title ?? d}`}
                      >
                        <X size={13} />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}

          {open && look.albums.length === 0 && <p className="mt-4 text-xs text-fg/60">No music on the phone yet.</p>}
          {[true, false].map((ours) => {
            const list = (look?.albums ?? []).filter((a) => a.ours === ours);
            if (!list.length) return null;
            const title = ours ? "On the phone" : "On the phone, copied by hand";
            return (
              <section key={title}>
                <h3 className="mt-4 text-xs font-semibold text-fg/70">{title}</h3>
                {!ours && <p className="text-xs text-fg/60">nplay leaves these alone.</p>}
                <ul className="divide-y divide-surface/60" aria-label={title}>
                  {list.map((a) => {
                    const off = remove.includes(a.rel);
                    return (
                      <li key={a.rel} className="flex items-center gap-2 py-1.5">
                        <span className={cn("flex-1 min-w-0 truncate", a.going > 0 && a.going === a.tracks && "line-through text-fg/50")} title={a.rel}>
                          {a.rel.split("/").join(" – ") || "Music folder"}
                        </span>
                        <span className="text-xs text-fg/60 shrink-0">
                          {a.going > 0
                            ? a.going === a.tracks ? "to remove" : `${a.going} of ${count(a.tracks, "track")} to remove`
                            : off ? `stays for ${a.wantedBy.join(", ")}` : a.missing ? `unfinished, ${count(a.missing, "file")} missing` : count(a.tracks, "track")}
                          {" · "}
                          {amount(a.bytes)}
                        </span>
                        {!a.picked && a.wantedBy.length > 0 && (
                          <span className="text-xs text-fg/60 max-w-32 truncate" title={`For ${a.wantedBy.join(", ")}`}>for {a.wantedBy.join(", ")}</span>
                        )}
                        {a.picked && (
                          <button
                            onClick={() => toggleRemove(a.rel)}
                            disabled={busy}
                            className={SMALL}
                            title={off ? "Keep it on the phone" : "Remove from the phone"}
                            aria-label={`${off ? "Keep" : "Remove"} ${a.rel}`}
                          >
                            {off ? <Undo2 size={13} /> : <X size={13} />}
                          </button>
                        )}
                      </li>
                    );
                  })}
                </ul>
              </section>
            );
          })}
        </div>

        <footer className="flex items-center gap-3 px-4 py-3 border-t border-surface text-xs text-fg/70">
          {at ? (
            <>
              <div className="flex-1 min-w-0">
                <p className="truncate">{at.album ? at.album.split("/").join(" – ") : "Starting…"}</p>
                <div className="mt-1 h-1 bg-surface">
                  <div className="h-full bg-accent" style={{ width: `${at.total ? Math.min(100, (100 * at.done) / at.total) : 0}%` }} />
                </div>
              </div>
              <button onClick={() => void phoneStop()} className="px-3 h-8 bg-surface text-fg">Stop</button>
            </>
          ) : (
            <>
              <span className="flex-1 min-w-0">
                {!open ? "" : look && (changes || carry)
                  ? [
                      look.add.bytes > 0 && `Add ${count(look.add.tracks, "track")} (${amount(look.add.bytes)})`,
                      !look.add.bytes && !look.remove.bytes && "No music to add or remove",
                      look.remove.bytes > 0 && `${look.add.bytes ? "remove" : "Remove"} ${count(look.remove.tracks, "track")} (${amount(look.remove.bytes)})`,
                      left != null && (look.add.bytes > 0 || look.remove.bytes > 0) && `${left > 0 ? amount(left) : "nothing"} free after`,
                    ]
                      .filter(Boolean)
                      .join(", ")
                  : "Nothing to do."}
              </span>
              <button
                onClick={() => void run()}
                disabled={!open || looking || (carry && editing !== null) || (!changes && !carry)}
                className="px-3 h-8 bg-accent/20 text-accent disabled:opacity-50"
              >
                Sync
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
