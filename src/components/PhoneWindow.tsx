import { useCallback, useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { Plus, Smartphone, Undo2, X } from "lucide-react";
import { cn } from "../lib/cn";
import { matches, searchKey } from "../lib/search";
import {
  loadListening,
  phoneLook,
  phoneStop,
  phoneSync,
  shareAskForScan,
  shareLook,
  shareSend,
  shareSendDiscography,
  type Album,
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
const named = (a: Album) => `${a.artist} – ${a.album}`;

const SMALL = "p-1 text-muted hover:text-fg shrink-0 disabled:opacity-40";

/** What is on the phone at the other end of the cable, and what Sync will add
 *  and remove. The rules are in src-tauri/src/phone.rs. */
export function PhoneWindow({
  albums,
  add,
  setAdd,
  busy: editing,
  onLoaded,
  onClose,
}: {
  albums: Album[];
  /** The folders of the albums to put on the phone. Kept between sessions. */
  add: string[];
  setAdd: (change: (dirs: string[]) => string[]) => void;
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

  const refresh = useCallback(
    () =>
      phoneLook(add).then(
        (l) => setLook(l),
        (e) => setError(String(e)),
      ),
    [add],
  );
  useEffect(() => void refresh(), [refresh]);
  // Until there is a phone, keep looking for one.
  const open = look?.cable === "open";
  useEffect(() => {
    if (open || at) return;
    const t = setInterval(() => void refresh(), 3000);
    return () => clearInterval(t);
  }, [open, at, refresh]);
  useEffect(() => {
    const un = listen<{ album: string; done: number; total: number }>("phone-progress", (e) => setAt(e.payload));
    return () => void un.then((f) => f());
  }, []);

  const refreshShare = useCallback(async () => {
    try {
      setShare(await shareLook((await readChosen(storedPaths())).lists));
    } catch (e) {
      setShare(null);
      setError(String(e));
    }
  }, []);
  // When it is plugged in, and on coming back from the phone.
  useEffect(() => {
    if (!open) return setShare(null);
    void refreshShare();
  }, [open, refreshShare]);
  useEffect(() => {
    if (!open || at) return;
    const back = () => void refreshShare();
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, [open, at, refreshShare]);

  const byDir = useMemo(() => new Map(albums.map((a) => [a.dir, a])), [albums]);
  const found = useMemo(() => {
    const words = find.trim().split(/\s+/).filter(Boolean).map(searchKey);
    if (!words.length) return [];
    return albums.filter((a) => a.here && !add.includes(a.dir) && words.every((w) => matches(named(a), w)));
  }, [albums, find, add]);

  const plan = new Map(look?.wanted.map((w) => [w.dir, w]));
  const going = add.filter((d) => plan.get(d)?.what === "add" && !remove.includes(plan.get(d)?.rel ?? ""));
  const bytes = going.reduce((n, d) => n + (plan.get(d)?.bytes ?? 0), 0);
  const freed = (look?.albums ?? []).filter((a) => remove.includes(a.rel)).reduce((n, a) => n + a.bytes, 0);
  const left = look?.free == null ? null : look.free - bytes + freed;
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
    setAt({ album: "", done: 0, total: bytes });
    try {
      // What was done on the phone first, before anything there changes.
      let sent = false;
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
      const d = going.length || remove.length ? await phoneSync(going, remove) : { added: 0, removed: 0, kept: 0, stopped: false };
      if (share?.ready && (d.added || d.removed)) await shareAskForScan();
      const parts = [
        d.added && `${count(d.added, "album")} added`,
        d.removed && `${count(d.removed, "album")} removed`,
        d.kept && `${count(d.kept, "changed file")} left there`,
      ].filter(Boolean);
      const after = share?.ready
        ? "nplay on the phone takes it in when it is open."
        : "Press scan in nplay on the phone to see it.";
      setSaid(
        d.stopped
          ? "Stopped. Sync again to finish."
          : `${parts.length ? `${parts.join(", ")}. ` : "Done. "}${parts.length || sent ? after : ""}`,
      );
      setRemove([]);
      if (!d.stopped) setAdd((a) => a.filter((x) => !going.includes(x)));
    } catch (e) {
      setError(String(e));
    } finally {
      setAt(null);
      void refresh();
      void refreshShare();
    }
  }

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
          <h2 className="text-sm font-semibold text-fg flex-1">Phone</h2>
          {look?.free != null && <span className="text-xs text-fg/60">{amount(look.free)} free</span>}
          <button onClick={onClose} disabled={busy} className={SMALL} title="Close" aria-label="Close">
            <X size={14} />
          </button>
        </header>

        <div className="overflow-y-auto px-4 py-3 text-sm">
          {error && <p className="mb-2 text-xs text-alert break-words" role="alert">{error}</p>}
          {said && <p className="mb-2 text-xs text-fg/80" role="status">{said}</p>}
          {look && !open && (
            <p className="mb-2 text-xs text-fg/80">
              {look.cable === "closed"
                ? "The phone shares no files yet. Unlock it, and choose File transfer in its USB notification."
                : "No phone found. Connect it with a cable, unlock it, and choose File transfer."}
            </p>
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
            placeholder="Find a release to add…"
            aria-label="Find a release to add"
            className="w-full h-8 px-2 bg-surface text-fg text-sm placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
          />
          {find.trim() && (
            <ul className="max-h-48 overflow-y-auto border border-t-0 border-surface" aria-label="Found">
              {found.slice(0, SHOWN).map((a) => (
                <li key={a.id}>
                  <button
                    onClick={() => setAdd((d) => [...d, a.dir])}
                    disabled={busy}
                    className="w-full flex items-center gap-2 px-2 py-1 text-left hover:bg-surface/60"
                  >
                    <Plus size={13} className="text-accent shrink-0" />
                    <span className="truncate">{named(a)}</span>
                  </button>
                </li>
              ))}
              {found.length === 0 && <li className="px-2 py-1 text-xs text-fg/60">Nothing found.</li>}
              {found.length > SHOWN && <li className="px-2 py-1 text-xs text-fg/60">and {found.length - SHOWN} more</li>}
            </ul>
          )}

          {add.length > 0 && (
            <>
              <h3 className="mt-4 text-xs font-semibold text-fg/70">To add</h3>
              <ul className="divide-y divide-surface/60" aria-label="To add">
                {add.map((d) => {
                  const a = byDir.get(d);
                  const w = plan.get(d);
                  return (
                    <li key={d} className="flex items-center gap-2 py-1.5">
                      <span className="flex-1 min-w-0 truncate" title={d}>{a ? named(a) : d.split("/").slice(-2).join(" – ")}</span>
                      <span className="text-xs text-fg/60 shrink-0">
                        {w?.what === "add"
                          ? amount(w.bytes)
                          : w?.what === "there"
                            ? "already there"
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
                        aria-label={`Don't add ${a?.album ?? d}`}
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
                        <span className={cn("flex-1 min-w-0 truncate", off && "line-through text-fg/50")} title={a.rel}>
                          {a.rel.split("/").join(" – ") || "Music folder"}
                        </span>
                        <span className="text-xs text-fg/60 shrink-0">
                          {off ? "to remove" : a.missing ? `unfinished, ${count(a.missing, "file")} missing` : count(a.tracks, "track")}
                          {" · "}
                          {amount(a.bytes)}
                        </span>
                        {ours && (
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
                {going.length || remove.length || carry
                  ? [
                      going.length && `Add ${going.length} (${amount(bytes)})`,
                      !going.length && !remove.length && "No music to add or remove",
                      remove.length && `${going.length ? "remove" : "Remove"} ${remove.length} (${amount(freed)})`,
                      left != null && (going.length || remove.length) && `${left > 0 ? amount(left) : "nothing"} free after`,
                    ]
                      .filter(Boolean)
                      .join(", ")
                  : "Nothing to do."}
              </span>
              <button
                onClick={() => void run()}
                disabled={!open || (carry && editing !== null) || (!going.length && !remove.length && !carry)}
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
