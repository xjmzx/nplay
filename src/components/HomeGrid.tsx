import { memo, useEffect, useMemo, useRef, useState } from "react";
import { Film, Play, Plus, Smartphone } from "lucide-react";
import { COLLECTION_DND } from "../lib/dnd";
import { matches, searchKey } from "../lib/search";
import { fileSrc, listAlbumTracks, type Album, type Track } from "../lib/tauri";
import type { HomeSize } from "./HomeSizeToggle";
import { YearCell, YearGrid } from "./YearCell";
import { GenreDots, MarkChip } from "./CoverMark";

/** Per cover size: the grid's minimum tile width (auto-fill, so the column
 *  count follows Home's own width, which changes as other panels collapse)
 *  and its gap. */
const GRID: Record<HomeSize, string> = {
  lg: "[--gap:0.75rem] grid-cols-[repeat(auto-fill,minmax(8.5rem,1fr))]",
  md: "[--gap:0.5rem] grid-cols-[repeat(auto-fill,minmax(6rem,1fr))]",
  sm: "[--gap:0.375rem] grid-cols-[repeat(auto-fill,minmax(4.5rem,1fr))]",
};

/** Covers added at a time: the first lot, then another each time the end of
 *  the grid nears the bottom of the scroll box. Home spans the whole library,
 *  and decoding a few thousand covers at once would take gigabytes. */
const PAGE_SIZE = 120;

const yearOf = (a: Album): number | null => a.year || null;

const collator = new Intl.Collator(undefined, { sensitivity: "base" });

// Newest year first and no year last; within a year, by artist then album.
// ndisc's cover grids sort the same way.
function byYear(a: Album, b: Album): number {
  return (
    (yearOf(b) ?? 0) - (yearOf(a) ?? 0) ||
    collator.compare(a.artist, b.artist) ||
    collator.compare(a.album, b.album)
  );
}

interface HomeGridProps {
  albums: Album[];
  /** Header search text — narrows Home the same way it narrows the Collection. */
  filter: string;
  onPlay: (tracks: Track[], startIndex: number) => void;
  onAddToPlaylist: (tracks: Track[]) => void;
  /** Album of the track playing now, outlined in the grid. */
  currentAlbumId: number | null;
  size: HomeSize;
  /** Said when there is nothing at all. */
  none?: string;
  /** Folders of the albums waiting to go on the phone. */
  phoneAdds?: string[];
  /** Where there is a cable to put them there with. Must be stable. */
  onPhone?: (album: Album) => void;
}

// Memoized for the same reason as LibraryTree: keep the cover grid out of the
// app's 250ms position-tick re-render.
export const HomeGrid = memo(HomeGridImpl);

function HomeGridImpl({
  albums,
  filter,
  onPlay,
  onAddToPlaylist,
  currentAlbumId,
  size,
  none = "No albums yet.",
  phoneAdds,
  onPhone,
}: HomeGridProps) {
  const items = useMemo(() => {
    const f = searchKey(filter.trim());
    return albums
      .filter((a) => !f || matches(a.artist, f) || matches(a.album, f))
      .sort(byYear);
  }, [albums, filter]);
  // Over every album, not just the covers paged in so far.
  const yearCounts = useMemo(() => {
    const n = new Map<number | null, number>();
    for (const a of items) n.set(yearOf(a), (n.get(yearOf(a)) ?? 0) + 1);
    return n;
  }, [items]);

  // An object, so every reset and every load is a new value, even when the
  // count ends up the same. A reset and a load can land in one update (240 to
  // 120 and back to 240), and the observer below must still restart after it:
  // it only reports a change, so one left watching a sentinel that stays in
  // range would never load again.
  const [page, setPage] = useState({ shown: PAGE_SIZE });
  const boxRef = useRef<HTMLDivElement>(null);
  const sentinelRef = useRef<HTMLDivElement>(null);

  // A new search starts again at the top. A rescan keeps your place.
  useEffect(() => {
    setPage({ shown: PAGE_SIZE });
    boxRef.current?.scrollTo({ top: 0 });
  }, [filter]);

  const paged = items.slice(0, page.shown);
  const hasMore = items.length > paged.length;

  useEffect(() => {
    const el = sentinelRef.current;
    if (!hasMore || !el) return;
    const io = new IntersectionObserver(
      (entries) => {
        if (entries[0]?.isIntersecting)
          setPage((p) => ({ shown: p.shown + PAGE_SIZE }));
      },
      { root: boxRef.current, rootMargin: "400px 0px" },
    );
    io.observe(el);
    return () => io.disconnect();
    // Re-key on page so a sentinel still in view keeps filling.
  }, [hasMore, page]);

  async function withTracks(albumId: number, fn: (t: Track[]) => void) {
    try {
      const rows = await listAlbumTracks(albumId);
      if (rows.length) fn(rows);
    } catch (e) {
      console.error("album tracks failed", e);
    }
  }

  return (
    <div
      ref={boxRef}
      className="flex-1 min-h-0 overflow-y-auto pr-1 [scrollbar-gutter:stable]"
    >
      {items.length === 0 ? (
        <div className="px-2 py-4 text-sm text-muted">
          {filter.trim() ? "No albums match." : none}
        </div>
      ) : (
        // One grid for every year, so a year starts right after the last one ends.
        <YearGrid className={GRID[size]}>
          {paged.map((al, i) => {
            const year = yearOf(al);
            const starts = i === 0 || yearOf(paged[i - 1]) !== year;
            return (
              <YearCell
                key={al.id}
                label={starts ? { year, count: yearCounts.get(year) ?? 0 } : undefined}
              >
                <Tile
                  album={al}
                  playing={al.id === currentAlbumId}
                  size={size}
                  onPlay={() => withTracks(al.id, (t) => onPlay(t, 0))}
                  onAdd={() => withTracks(al.id, onAddToPlaylist)}
                  forPhone={phoneAdds?.includes(al.dir)}
                  onPhone={onPhone && (() => onPhone(al))}
                />
              </YearCell>
            );
          })}
        </YearGrid>
      )}
      {hasMore && <div ref={sentinelRef} className="h-px" />}
    </div>
  );
}

function Tile({
  album,
  playing,
  size,
  onPlay,
  onAdd,
  forPhone,
  onPhone,
}: {
  album: Album;
  playing: boolean;
  size: HomeSize;
  onPlay: () => void;
  onAdd: () => void;
  /** Waiting to go on the phone. */
  forPhone?: boolean;
  onPhone?: () => void;
}) {
  const [broken, setBroken] = useState(false);
  const cover = album.coverPath && !broken ? album.coverPath : null;
  return (
    <div
      className="group min-w-0"
      draggable={album.here}
      onDragStart={(e) => {
        // Same payload as a Collection album row, so it drops on the Playlist.
        e.dataTransfer.setData(
          COLLECTION_DND,
          JSON.stringify({ kind: "album", albumId: album.id }),
        );
        e.dataTransfer.setData("text/plain", album.album);
        e.dataTransfer.effectAllowed = "copy";
      }}
    >
      <div
        className={
          "relative aspect-square rounded-lg overflow-hidden bg-surface/40 border shadow-inner " +
          (!album.here
            ? "border-dashed border-muted/60"
            : playing
              ? "border-accent"
              : "border-surface/60")
        }
      >
        {cover ? (
          <img
            src={fileSrc(cover)}
            alt=""
            loading="lazy"
            decoding="async"
            onError={() => setBroken(true)}
            className={
              "absolute inset-0 w-full h-full object-cover " + (album.here ? "" : "opacity-40")
            }
          />
        ) : (
          <div className="absolute inset-0 flex items-center justify-center p-1.5">
            {/* Covers have no caption, so without artwork the title is the
                only thing that says which album this is. */}
            <span
              className={
                (size === "lg" ? "text-[12px]" : "text-[10px]") +
                " leading-tight text-center text-muted line-clamp-4 [overflow-wrap:anywhere]"
              }
            >
              {album.album}
            </span>
          </div>
        )}
        {/* ndisc's cover mark, when ndisc knows this album. The video badge
            moves to the top-right so the two never share a corner. */}
        {album.mark && <MarkChip mark={album.mark} size={size} />}
        {album.mark && <GenreDots genres={album.mark.genres} size={size} />}
        {album.hasVideo && (
          <Film
            size={13}
            className={
              "absolute top-1.5 text-fg/80 drop-shadow " +
              (album.mark ? "right-1.5" : "left-1.5")
            }
          />
        )}
        {/* Nothing to play: the whole tile only says what it is. */}
        {!album.here && (
          <div
            className="absolute inset-0"
            title={`${[album.album, album.artist, album.label].filter(Boolean).join(" · ")}\nNot on this device`}
          />
        )}
        {/* Click the art to play; the corner button appends instead. */}
        {album.here && (<>
        <button
          onClick={onPlay}
          title={[album.album, album.artist, album.label].filter(Boolean).join(" · ")}
          aria-label={`Play ${album.album}`}
          className="absolute inset-0 flex items-center justify-center bg-bg/0
                     group-hover:bg-bg/45 transition-colors"
        >
          <Play
            size={size === "sm" ? 18 : size === "md" ? 24 : 30}
            fill="currentColor"
            className="text-fg opacity-0 group-hover:opacity-90 transition-opacity"
          />
        </button>
        <button
          onClick={onAdd}
          title="Add album to playlist"
          aria-label={`Add ${album.album} to playlist`}
          className="absolute bottom-1.5 right-1.5 p-1 rounded bg-bg/70 text-fg/80
                     opacity-0 group-hover:opacity-100 hover:text-accent transition-opacity"
        >
          <Plus size={14} />
        </button>
        {onPhone && (
          <button
            onClick={onPhone}
            title={forPhone ? "Don't put on phone" : "Put on phone"}
            aria-label={`Put ${album.album} on phone`}
            aria-pressed={!!forPhone}
            className={
              "absolute bottom-1.5 right-8 p-1 rounded bg-bg/70 hover:text-accent transition-opacity " +
              "opacity-0 group-hover:opacity-100 " +
              (forPhone ? "text-accent" : "text-fg/80")
            }
          >
            <Smartphone size={14} />
          </button>
        )}
        </>)}
      </div>
    </div>
  );
}
