// The header's collection buttons: the collections ndisc has filed releases
// into, or the library folders nplay scans where there are none. Choosing one filters the library.

import type { Album, LibraryCollection, LibrarySource } from "./tauri";

export interface CollectionButton {
  /** What the choice is remembered by: a folder's name, or `collection:<id>`,
   *  which survives a rename in ndisc. */
  key: string;
  name: string;
  /** The hover label. */
  title: string;
  exists: boolean;
  /** The colour given to it in ndisc, or null. */
  color: string | null;
}

export const collectionKey = (id: number) => `collection:${id}`;

const count = (n: number) => `${n.toLocaleString()} album${n === 1 ? "" : "s"}`;

/** Whether an album belongs to the chosen button; "" is everything. */
export function inCollection(album: Album, key: string): boolean {
  return (
    !key || album.source === key || album.collections.some((id) => collectionKey(id) === key)
  );
}

/**
 * ndisc's collections, in ndisc's order; one with no albums here is left out.
 * A library folder gets a button (before them) only when none of its albums are
 * in a collection, so the same albums aren't offered twice. Without ndisc's
 * collections that is every folder.
 */
export function collectionButtons(
  albums: Album[],
  sources: LibrarySource[],
  collections: LibraryCollection[],
): CollectionButton[] {
  const known = new Set(collections.map((c) => c.id));
  const gone = new Set(sources.filter((s) => !s.exists).map((s) => s.name));
  const inFolder = new Map<string, number>();
  const filedFolders = new Set<string>();
  const held = new Map<number, { total: number; gone: number }>();
  for (const a of albums) {
    inFolder.set(a.source, (inFolder.get(a.source) ?? 0) + 1);
    for (const id of a.collections) {
      if (!known.has(id)) continue;
      filedFolders.add(a.source);
      const h = held.get(id) ?? { total: 0, gone: 0 };
      h.total += 1;
      if (gone.has(a.source)) h.gone += 1;
      held.set(id, h);
    }
  }
  const folders = sources
    .filter((s) => !filedFolders.has(s.name))
    .map((s) => ({
      key: s.name,
      name: s.name,
      title: `${s.name} — ${count(inFolder.get(s.name) ?? 0)}\n${s.path}`,
      exists: s.exists,
      color: null,
    }));
  const filed = collections.flatMap((c) => {
    const h = held.get(c.id);
    if (!h) return [];
    const missing = h.gone ? `\n${h.gone.toLocaleString()} in a folder that isn't there` : "";
    return [
      {
        key: collectionKey(c.id),
        name: c.name,
        title: `${c.name} — ${count(h.total)}${missing}`,
        // One album on an ejected drive doesn't make the collection unusable.
        exists: h.gone * 2 <= h.total,
        color: c.color,
      },
    ];
  });
  return [...folders, ...filed];
}
