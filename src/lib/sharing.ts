import { useEffect, useRef } from "react";
import { readChosen, storedPaths, takeAlong } from "./travel";
import { PHONE, shareLeave, shareTake, sharedFolder } from "./tauri";

const EVERY_MS = 5000;
const SETTLE_MS = 1500;

/** On a phone: take in what the computer left over the cable, and leave this
 *  phone's stars, tracklists and playlists for it (src-tauri/src/share.rs).
 *  `changed` is anything that differs after a change worth leaving. */
export function useSharing({
  busy,
  changed,
  onTaken,
}: {
  /** A tracklist is being edited, or the library scanned: wait. */
  busy: boolean;
  changed: string;
  onTaken: (t: { listening: boolean; discography: boolean; scan: boolean; replaced: string[]; error: string | null }) => void;
}) {
  const now = useRef({ busy, onTaken });
  now.current = { busy, onTaken };
  // One at a time, and a change meanwhile is left afterwards.
  const line = useRef<Promise<void>>(Promise.resolve());
  const queue = (work: () => Promise<void>) => {
    line.current = line.current.then(work).catch((e) => console.error("sharing", e));
  };

  const leave = useRef(async () => {
    const { lists } = await readChosen(storedPaths());
    await shareLeave(await sharedFolder(), lists);
  });

  useEffect(() => {
    if (!PHONE) return;
    const t = setTimeout(() => queue(leave.current), SETTLE_MS);
    return () => clearTimeout(t);
  }, [changed]);

  useEffect(() => {
    if (!PHONE) return;
    let waiting = false;
    const look = () => {
      if (waiting || document.hidden || now.current.busy) return;
      waiting = true;
      queue(async () => {
        try {
          const { lists } = await readChosen(storedPaths());
          const t = await shareTake(await sharedFolder(), lists);
          if (!t) return;
          t.listening?.playlistPaths.forEach(takeAlong);
          const over = new Set(t.listening?.playlists.filter((p) => p.what === "updated").map((p) => p.key));
          now.current.onTaken({
            listening: t.listening !== null,
            discography: t.discography,
            scan: t.scan,
            replaced: lists.map((l) => l.path).filter((p) => over.has((p.split("/").pop() ?? p).toLowerCase().replace(/\.xspf$/, ""))),
            error: t.error,
          });
          // So that the computer knows it arrived.
          await leave.current();
        } finally {
          waiting = false;
        }
      });
    };
    look();
    const t = setInterval(look, EVERY_MS);
    const seen = () => (document.hidden ? queue(leave.current) : look());
    document.addEventListener("visibilitychange", seen);
    return () => {
      clearInterval(t);
      document.removeEventListener("visibilitychange", seen);
    };
  }, []);
}
