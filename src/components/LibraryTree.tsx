import { memo, useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  CircleDashed,
  Film,
  Music2,
  Play,
  Plus,
} from "lucide-react";
import { cn } from "../lib/cn";
import { matches, searchKey } from "../lib/search";
import { COLLECTION_DND } from "../lib/dnd";
import { formatTime } from "../lib/format";
import { listAlbumTracks, type Album, type Track } from "../lib/tauri";

export type SortKey = "artist" | "album" | "year";

// Ghost artist rows — the empty space below the tree keeps the list's rhythm
// going instead of falling away to flat panel, which is what a hard filter used
// to leave behind. Same idea as the Playlist's ghost rows.
//
// Two things it has to get right or it reads as a *different* element rather
// than a trace of the next one:
//
//  1. It traces the ARTIST row, not the release row. Collection is a tree of
//     three row types (artist = mauve, release = digital, track = bare), and a
//     ghost can only be one of them. At the bottom of the list the next thing
//     that would appear is an artist, so mauve it is.
//  2. It matches the artist row's GEOMETRY, not just its colour: a 20px chevron
//     gutter (14px icon + 6px gap), the flexible name fill, then the 36px count
//     chip. A plain full-width stripe would line up with nothing.
//
// Faint on purpose — the real fill is mauve/10, so a trace sits below that.
// Pitch: 2px lead-in (the row wrapper's py-0.5) + 24px fill + 2px = 28px.
const GHOST_FILL =
  "repeating-linear-gradient(to bottom," +
  "transparent 0 2px," +
  "rgb(var(--c-mauve) / 0.05) 2px 26px," +
  "transparent 26px 28px)";

function GhostRows() {
  return (
    <div
      aria-hidden="true"
      className="flex-1 min-h-0 flex items-stretch gap-1.5 pl-5"
    >
      <div className="flex-1" style={{ background: GHOST_FILL }} />
      <div className="w-9 shrink-0" style={{ background: GHOST_FILL }} />
    </div>
  );
}

/** A release with no music here: the album row's shape, with nothing to open,
 *  play or drag. */
function ElsewhereRow({ album }: { album: Album }) {
  return (
    <div className="flex items-center gap-1.5 py-0.5" title="Not on this device">
      <CircleDashed size={13} className="text-muted/60 shrink-0" />
      <span className="flex-1 truncate min-w-0 px-2 py-0.5 bg-surface/30 text-muted">
        {album.album}
      </span>
      {album.year != null && (
        <span className="shrink-0 px-1.5 py-0.5 bg-surface/30 text-muted text-[11px] tabular-nums">
          {album.year}
        </span>
      )}
    </div>
  );
}

/** mp4/m4v play with picture (h264/aac/ac3 via WebKit+libav); others audio-only. */
const isPlayableVideo = (p: string) => /\.(mp4|m4v)$/i.test(p);

interface LibraryTreeProps {
  albums: Album[];
  /** Id of the track currently loaded in the transport (for highlight). */
  currentTrackId: number | null;
  /** Play `tracks` starting at `startIndex` (replaces the playlist). */
  onPlay: (tracks: Track[], startIndex: number) => void;
  /** Append tracks to the playlist. */
  onAddToPlaylist: (tracks: Track[]) => void;
  /** Album ordering within each artist. */
  sort: SortKey;
  /** Substring filter over artist + album names (case-insensitive). */
  filter: string;
  /** Restrict to albums that contain video, and show only their video tracks. */
  videoOnly: boolean;
  /** Restrict to albums on this record label ("" = all). Label comes from
   *  ndisc's catalogue export, so albums ndisc doesn't know are excluded. */
  labelFilter: string;
  /** Restrict to albums released this calendar year or last. Year is the
   *  only date the library holds (from tags), so "the last 12 months" is
   *  year-precise; albums with no year are excluded. */
  recentOnly: boolean;
}

interface ArtistGroup {
  /** The artist however it is capitalised: one row per key, so it is also the
   *  React key. Two rows with one key leave dead copies behind. */
  key: string;
  /** The spelling most of the albums use. */
  artist: string;
  albums: Album[];
}

/** The artist name most of these albums carry; the first of equals. */
function usualSpelling(albums: Album[]): string {
  const uses = new Map<string, number>();
  for (const a of albums) uses.set(a.artist, (uses.get(a.artist) ?? 0) + 1);
  let best = albums[0].artist;
  for (const [name, n] of uses) if (n > uses.get(best)!) best = name;
  return best;
}

/** First release year the "Last year" filter keeps: last calendar year. */
export const recentSince = () => new Date().getFullYear() - 1;

// Memoized: the Collection is the heaviest panel; keeping it out of the app's
// 250ms position-tick re-render (its props are referentially stable between
// ticks) is the main reason the transport poll no longer reconciles the tree.
export const LibraryTree = memo(LibraryTreeImpl);

function LibraryTreeImpl({
  albums,
  currentTrackId,
  onPlay,
  onAddToPlaylist,
  sort,
  filter,
  videoOnly,
  labelFilter,
  recentOnly,
}: LibraryTreeProps) {
  // Group by artist (backend already sorts by artist, year, album), then
  // re-order each group's albums by the chosen sort and apply the filter.
  const groups = useMemo<ArtistGroup[]>(() => {
    const byLabel = labelFilter
      ? albums.filter((a) => a.label === labelFilter)
      : albums;
    const byVideo = videoOnly ? byLabel.filter((a) => a.hasVideo) : byLabel;
    const since = recentSince();
    const source = recentOnly
      ? byVideo.filter((a) => a.year !== null && a.year >= since)
      : byVideo;
    const out: ArtistGroup[] = [];
    const byKey = new Map<string, ArtistGroup>();
    for (const a of source) {
      const key = searchKey(a.artist);
      let g = byKey.get(key);
      if (!g) {
        g = { key, artist: a.artist, albums: [] };
        byKey.set(key, g);
        out.push(g);
      }
      g.albums.push(a);
    }
    for (const g of out) g.artist = usualSpelling(g.albums);

    const byAlbum = (x: Album, y: Album) =>
      x.album.toLowerCase().localeCompare(y.album.toLowerCase());
    for (const g of out) {
      if (sort === "album") {
        g.albums = [...g.albums].sort(byAlbum);
      } else if (sort === "year") {
        g.albums = [...g.albums].sort(
          (x, y) => (x.year ?? Infinity) - (y.year ?? Infinity) || byAlbum(x, y),
        );
      }
      // "artist" keeps the backend (year, album) order.
    }

    const f = searchKey(filter.trim());
    if (!f) return out;
    return out
      .map((g) => {
        if (matches(g.artist, f)) return g;
        const albums = g.albums.filter((al) => matches(al.album, f));
        return albums.length ? { ...g, albums } : null;
      })
      .filter((g): g is ArtistGroup => g !== null);
  }, [albums, sort, filter, videoOnly, labelFilter, recentOnly]);

  // Auto-expand artists when narrowing (text filter, video-only, label or recent) so the
  // (usually few) matches are visible without manual drilling.
  const filtering =
    filter.trim().length > 0 || videoOnly || labelFilter !== "" || recentOnly;

  const [openArtists, setOpenArtists] = useState<Set<string>>(new Set());
  const [openAlbums, setOpenAlbums] = useState<Set<number>>(new Set());
  const [trackCache, setTrackCache] = useState<Record<number, Track[]>>({});
  const [loading, setLoading] = useState<Set<number>>(new Set());

  function toggleArtist(key: string) {
    setOpenArtists((prev) => {
      const next = new Set(prev);
      next.has(key) ? next.delete(key) : next.add(key);
      return next;
    });
  }

  async function ensureTracks(albumId: number): Promise<Track[]> {
    if (trackCache[albumId]) return trackCache[albumId];
    setLoading((p) => new Set(p).add(albumId));
    try {
      const rows = await listAlbumTracks(albumId);
      setTrackCache((p) => ({ ...p, [albumId]: rows }));
      return rows;
    } finally {
      setLoading((p) => {
        const n = new Set(p);
        n.delete(albumId);
        return n;
      });
    }
  }

  async function toggleAlbum(albumId: number) {
    const isOpen = openAlbums.has(albumId);
    if (!isOpen) await ensureTracks(albumId);
    setOpenAlbums((prev) => {
      const next = new Set(prev);
      next.has(albumId) ? next.delete(albumId) : next.add(albumId);
      return next;
    });
  }

  // An album's tracks as listed: with Video on, only its videos.
  async function listedTracks(albumId: number) {
    const rows = await ensureTracks(albumId);
    return videoOnly ? rows.filter((t) => t.isVideo) : rows;
  }

  async function playAlbum(albumId: number, startIndex = 0) {
    const rows = await listedTracks(albumId);
    if (rows.length) onPlay(rows, startIndex);
  }

  async function addAlbum(albumId: number) {
    const rows = await listedTracks(albumId);
    if (rows.length) onAddToPlaylist(rows);
  }

  if (!albums.length) {
    return (
      <div className="text-sm flex flex-col min-h-full">
        <div className="text-muted px-2 py-4">
          No albums indexed yet. Scan your library to get started.
        </div>
        <GhostRows />
      </div>
    );
  }

  // "No matches" is precisely the case this exists for: a hard filter used to
  // leave a flat, empty panel.
  if (!groups.length) {
    return (
      <div className="text-sm flex flex-col min-h-full">
        <div className="text-muted px-2 py-4">No matches.</div>
        <GhostRows />
      </div>
    );
  }

  return (
    <div className="text-sm flex flex-col min-h-full">
      {groups.map((g) => {
        // While filtering, show matching groups expanded so hits are visible.
        const artistOpen = filtering || openArtists.has(g.key);
        return (
          <div key={g.key}>
            <button
              onClick={() => toggleArtist(g.key)}
              className="group/row w-full flex items-center gap-1.5 py-0.5 text-left"
            >
              {artistOpen ? (
                <ChevronDown size={14} className="text-muted shrink-0" />
              ) : (
                <ChevronRight size={14} className="text-muted shrink-0" />
              )}
              <span className="flex-1 truncate min-w-0 px-2 py-0.5 bg-mauve/10 group-hover/row:bg-mauve/25 text-mauve font-medium transition-colors">
                {g.artist}
              </span>
              {/* Album count — neutral quantity badge (--c-medium: leaf-green in
                  colour themes, grey in mono). Soft fill (medium/15 over the row)
                  so it stays quiet; the name pill carries the tier hue, the
                  quantity stays neutral. Top-right corner rounded. Ref: ndisc. */}
              <span className="shrink-0 min-w-[2.25rem] px-2 py-0.5 bg-medium/15 text-medium text-[11px] tabular-nums text-center rounded-tr-xl">
                {g.albums.length}
              </span>
            </button>

            {artistOpen && (
              <div className="ml-3 border-l border-surface/40 pl-1">
                {g.albums.map((al) => {
                  if (!al.here) return <ElsewhereRow key={al.id} album={al} />;
                  const albumOpen = openAlbums.has(al.id);
                  const tracks = trackCache[al.id] ?? [];
                  const isLoading = loading.has(al.id);
                  return (
                    <div key={al.id}>
                      <div
                        className="group flex items-center gap-1.5 py-0.5"
                        draggable
                        onDragStart={(e) => {
                          e.dataTransfer.setData(
                            COLLECTION_DND,
                            JSON.stringify({ kind: "album", albumId: al.id }),
                          );
                          e.dataTransfer.setData("text/plain", al.album);
                          e.dataTransfer.effectAllowed = "copy";
                        }}
                      >
                        <button
                          onClick={() => toggleAlbum(al.id)}
                          className="flex items-center gap-1.5 min-w-0 flex-1 text-left"
                        >
                          {albumOpen ? (
                            <ChevronDown
                              size={13}
                              className="text-muted shrink-0"
                            />
                          ) : (
                            <ChevronRight
                              size={13}
                              className="text-muted shrink-0"
                            />
                          )}
                          <span className="flex-1 truncate min-w-0 px-2 py-0.5 bg-digital/10 group-hover:bg-digital/25 text-digital transition-colors">
                            {al.album}
                          </span>
                          {al.year != null && (
                            <span className="shrink-0 px-1.5 py-0.5 bg-digital/10 group-hover:bg-digital/25 text-digital text-[11px] tabular-nums transition-colors">
                              {al.year}
                            </span>
                          )}
                          {al.hasVideo && (
                            <Film size={12} className="text-mauve/60 shrink-0" />
                          )}
                        </button>
                        {/* Album Play / Add sit on the row's digital tint (like
                            the name + year pills) so they read as part of one
                            album bar rather than floating bare. */}
                        <button
                          onClick={() => playAlbum(al.id, 0)}
                          title={videoOnly ? "Play its videos" : "Play album"}
                          className="shrink-0 px-1.5 py-1 bg-digital/10 group-hover:bg-digital/25 text-muted/60 hover:text-accent transition-colors"
                        >
                          <Play size={13} />
                        </button>
                        <button
                          onClick={() => addAlbum(al.id)}
                          title={videoOnly ? "Add its videos to playlist" : "Add album to playlist"}
                          className="shrink-0 px-1.5 py-1 bg-digital/10 group-hover:bg-digital/25 text-muted/60 hover:text-accent transition-colors"
                        >
                          <Plus size={13} />
                        </button>
                        {/* Track count — same soft neutral quantity badge as the
                            artist album-count; the digital name pill keeps the
                            release-tier hue. */}
                        <span className="shrink-0 min-w-[2.25rem] px-2 py-0.5 bg-medium/15 text-medium text-[11px] tabular-nums text-center rounded-tr-xl">
                          {al.trackCount}
                        </span>
                      </div>

                      {albumOpen && (
                        <div className="ml-5 border-l border-surface/30 pl-1">
                          {isLoading && (
                            <div className="px-2 py-1 text-[11px] text-muted">
                              loading…
                            </div>
                          )}
                          {(videoOnly
                            ? tracks.filter((t) => t.isVideo)
                            : tracks
                          ).map((t, i, shown) => {
                            const active = t.id === currentTrackId;
                            const playableVideo = t.isVideo && isPlayableVideo(t.path);
                            const unplayable = t.playable === false;
                            return (
                              <div
                                key={t.id}
                                draggable
                                onDragStart={(e) => {
                                  e.dataTransfer.setData(
                                    COLLECTION_DND,
                                    JSON.stringify({ kind: "track", track: t }),
                                  );
                                  e.dataTransfer.setData("text/plain", t.title);
                                  e.dataTransfer.effectAllowed = "copy";
                                }}
                                className={cn(
                                  "group flex items-center gap-2 px-2 py-1 hover:bg-surface/50",
                                  active && "bg-surface/70",
                                )}
                                title={
                                  unplayable
                                    ? `${t.codec ?? "This format"} can't be decoded — will be skipped`
                                    : undefined
                                }
                              >
                                <button
                                  onDoubleClick={() => onPlay(shown, i)}
                                  title="Double-click to play"
                                  className="flex items-center gap-2 min-w-0 flex-1 text-left select-none"
                                >
                                  {active ? (
                                    <Music2
                                      size={12}
                                      className="text-accent shrink-0"
                                    />
                                  ) : (
                                    <span className="w-4 text-right text-[11px] text-muted tabular-nums shrink-0">
                                      {t.trackNo ?? "·"}
                                    </span>
                                  )}
                                  <span
                                    className={cn(
                                      "truncate flex-1",
                                      unplayable
                                        ? "text-muted/50 line-through decoration-muted/30"
                                        : active
                                          ? "text-accent"
                                          : playableVideo
                                            ? "text-digital"
                                            : "text-fg/75",
                                    )}
                                  >
                                    {t.title}
                                  </span>
                                </button>
                                {unplayable && (
                                  <span className="shrink-0 text-[9px] font-medium tracking-wide text-auburn border border-auburn/40 px-1 leading-tight">
                                    {t.codec ?? "?"}
                                  </span>
                                )}
                                {t.isVideo && (
                                  <Film
                                    size={11}
                                    className={cn(
                                      "shrink-0",
                                      playableVideo
                                        ? "text-digital"
                                        : "text-mauve/60",
                                    )}
                                  />
                                )}
                                {t.duration != null && (
                                  <span className="text-[11px] text-muted tabular-nums shrink-0">
                                    {formatTime(t.duration)}
                                  </span>
                                )}
                                <button
                                  onClick={() => onAddToPlaylist([t])}
                                  title="Add to playlist"
                                  className="text-muted/50 hover:text-accent shrink-0 transition-colors"
                                >
                                  <Plus size={13} />
                                </button>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        );
      })}
      <GhostRows />
    </div>
  );
}
