// Minimal XSPF (https://xspf.org) read/write — enough to interoperate with
// Strawberry's exported .xspf playlists. We only care about each track's
// file location and the names and length that find it on another device.

import type { TrackEntry } from "./tauri";

function fileUriToPath(loc: string): string {
  let p = loc.trim();
  if (p.startsWith("file://")) p = p.slice("file://".length);
  try {
    return decodeURIComponent(p);
  } catch {
    return p;
  }
}

export function parseXspf(xml: string): TrackEntry[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const items: TrackEntry[] = [];
  for (const tr of Array.from(doc.getElementsByTagName("track"))) {
    const loc = tr.getElementsByTagName("location")[0]?.textContent?.trim();
    if (!loc) continue;
    const durMs = parseInt(
      tr.getElementsByTagName("duration")[0]?.textContent?.trim() || "",
      10,
    );
    const text = (tag: string) =>
      tr.getElementsByTagName(tag)[0]?.textContent?.trim() || "";
    const no = parseInt(text("trackNum"), 10);
    items.push({
      path: fileUriToPath(loc),
      title: text("title"),
      artist: text("creator") || null,
      album: text("album") || null,
      trackNo: no > 0 ? no : null,
      duration: isFinite(durMs) && durMs > 0 ? durMs / 1000 : null,
    });
  }
  return items;
}

function esc(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

export function buildXspf(items: TrackEntry[], name: string): string {
  const tracks = items
    .map((it) => {
      // Bare percent-encoded absolute path, matching Strawberry's style
      // (it omits the file:// scheme). encodeURI keeps the slashes.
      const lines = [
        `      <location>${esc(encodeURI(it.path))}</location>`,
      ];
      if (it.title) lines.push(`      <title>${esc(it.title)}</title>`);
      if (it.artist) lines.push(`      <creator>${esc(it.artist)}</creator>`);
      if (it.album) lines.push(`      <album>${esc(it.album)}</album>`);
      if (it.trackNo) lines.push(`      <trackNum>${it.trackNo}</trackNum>`);
      if (it.duration != null)
        lines.push(`      <duration>${Math.round(it.duration * 1000)}</duration>`);
      return `    <track>\n${lines.join("\n")}\n    </track>`;
    })
    .join("\n");
  return (
    `<?xml version="1.0" encoding="UTF-8"?>\n` +
    `<playlist version="1" xmlns="http://xspf.org/ns/0/">\n` +
    `  <title>${esc(name)}</title>\n` +
    `  <trackList>\n${tracks}\n  </trackList>\n</playlist>\n`
  );
}
