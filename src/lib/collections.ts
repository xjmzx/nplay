// The header's collection buttons: the library folders nplay scans, then the
// collections ndisc has filed releases into. Choosing one filters the library.

import type { Album, LibraryCollection, LibrarySource } from "./tauri";

export interface CollectionButton {
  /** What the choice is remembered by: a folder's name, or `collection:<id>`,
   *  which survives a rename in ndisc. */
  key: string;
  name: string;
  /** The tooltip's first line. */
  title: string;
  exists: boolean;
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
 * Folders first, then ndisc's collections in ndisc's order. A collection none
 * of whose albums are here is left out. One holding exactly a folder's albums
 * (Mixes and `music_mixes`) shares the folder's button and names it.
 */
export function collectionButtons(
  albums: Album[],
  sources: LibrarySource[],
  collections: LibraryCollection[],
): CollectionButton[] {
  const inFolder = new Map<string, number>();
  const held = new Map<number, { total: number; folders: Set<string> }>();
  for (const a of albums) {
    inFolder.set(a.source, (inFolder.get(a.source) ?? 0) + 1);
    for (const id of a.collections) {
      const h = held.get(id) ?? { total: 0, folders: new Set<string>() };
      h.total += 1;
      h.folders.add(a.source);
      held.set(id, h);
    }
  }
  const sameAs = (c: LibraryCollection, folder: string) => {
    const h = held.get(c.id);
    return !!h && h.folders.size === 1 && h.folders.has(folder) && h.total === inFolder.get(folder);
  };
  const shared = new Set<number>();
  const folders = sources.map((s) => {
    const twins = collections.filter((c) => sameAs(c, s.name));
    twins.forEach((c) => shared.add(c.id));
    const name = twins[0]?.name ?? s.name;
    return {
      key: s.name,
      name,
      title: `${name} — ${count(inFolder.get(s.name) ?? 0)}\n${s.path}`,
      exists: s.exists,
    };
  });
  const filed = collections
    .filter((c) => held.has(c.id) && !shared.has(c.id))
    .map((c) => ({
      key: collectionKey(c.id),
      name: c.name,
      title: `${c.name} — ${count(held.get(c.id)!.total)}`,
      exists: true,
    }));
  return [...folders, ...filed];
}
