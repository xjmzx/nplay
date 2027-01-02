// The playlists chosen to travel with my listening.
import { readTextFile, type ChosenPlaylist } from "./tauri";
import { parseXspf } from "./xspf";

const CHOSEN_KEY = "nplay.listening.playlists";

export function keepPaths(paths: string[]) {
  localStorage.setItem(CHOSEN_KEY, JSON.stringify(paths));
}

export function storedPaths(): string[] {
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
  if (!paths.includes(path)) keepPaths([...paths, path]);
}

/** The chosen playlists as they are now, and the ones that can't be read. */
export async function readChosen(paths: string[]): Promise<{ lists: ChosenPlaylist[]; lost: string[] }> {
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
