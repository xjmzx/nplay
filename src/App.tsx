import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Activity,
  AudioLines,
  Image as ImageIcon,
  X,
  CalendarClock,
  ChevronDown,
  Film,
  FolderOpen,
  Home,
  LayoutGrid,
  ListMusic,
  ListOrdered,
  ListPlus,
  Loader2,
  Music,
  MicVocal,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Search,
  Shuffle,
  Smartphone,
  SkipBack,
  SkipForward,
  Square,
  Table,
  Star,
  CircleDashed,
} from "lucide-react";
import { CollectionGrid } from "./components/CollectionGrid";
import { RefreshButton } from "./components/RefreshButton";
import { collectionButtons, inCollection } from "./lib/collections";
import { cn } from "./lib/cn";
import { Section } from "./components/Section";
import { LibraryTree, recentSince, type SortKey } from "./components/LibraryTree";
import { HomeGrid } from "./components/HomeGrid";
import {
  HOME_SIZES,
  readHomeSize,
  saveHomeSize,
  type HomeSize,
} from "./components/HomeSizeToggle";
import { NowPlaying } from "./components/NowPlaying";
import { Lyrics, LyricsEditor } from "./components/Lyrics";
import { CurrentCue, Tracklist } from "./components/Tracklist";
import { formatNdj, importNdj, mixLines, mixOf, outOfOrder, parseNdj } from "./lib/ndj";
import { PlayerBar } from "./components/PlayerBar";
import { Playlist, type PlaylistSortKey } from "./components/Playlist";
import { ScanProgressBar, scanStatusText } from "./components/ScanProgressBar";
import { Health, fmtAgo } from "./components/Health";
import { Spectrum, type SpectrumMode } from "./components/Spectrum";
import { TableView } from "./components/TableView";
import { ToolbarIconButton } from "./components/ToolbarIconButton";
import {
  audioPause,
  audioPlay,
  audioResume,
  audioSeek,
  audioSetVolume,
  audioStatus,
  IOS,
  PHONE,
  loadDiscography,
  readable,
  keepPlaylist,
  saveDiscography,
  phoneLoad,
  type PhoneFollow,
  audioPosition,
  audioStop,
  defaultPlaylistDir,
  getConfig,
  libraryDbPath,
  libraryStats,
  listAlbums,
  listElsewhere,
  listLabels,
  refreshCatalogue,
  type LabelCount,
  mediaBase,
  onScanProgress,
  readTextFile,
  scanLibrary,
  setMusicRoot,
  trackBpm,
  type TrackBpm,
  trackLyrics,
  saveTrackLyrics,
  type LyricsFile,
  trackNdj,
  saveTrackNdj,
  cueMarks,
  setCueStar,
  soundShape,
  type SoundShape,
  type CueLine,
  type CueMark,
  type Mix,
  resolveTracks,
  writeTextFile,
  type Album,
  type LibraryStats,
  type ScanProgress,
  type Track,
  type TrackEntry,
  libraryCollections,
  librarySources,
  type LibraryCollection,
  type LibrarySource,
} from "./lib/tauri";
import { buildXspf, parseXspf } from "./lib/xspf";
import { Listening } from "./components/Listening";
import { takeAlong } from "./lib/travel";
import { useSharing } from "./lib/sharing";
import { PhonePlaylists } from "./components/PhonePlaylists";
import { PhoneSync } from "./components/PhoneSync";
import { PhoneWindow } from "./components/PhoneWindow";
import { Stars } from "./components/Stars";
import { VersionChip } from "./components/VersionChip";

const VOLUME_KEY = "nplay.volume";
const THEME_KEY = "nplay.theme";
const ELSEWHERE_KEY = "nplay.elsewhere";

/** nplay had `.theme-upleb` in its CSS and NO switch — the theme was defined and
 *  unreachable, the only app in the suite like that. Adds the switch, and a
 *  third theme: monochrome, where chrome goes greyscale and the semantic colours
 *  (ok / warn / alert / auburn) deliberately do not. */
type Theme = "fizx" | "upleb" | "mono";

function loadTheme(): Theme {
  const v = localStorage.getItem(THEME_KEY);
  // Default = mono, like the rest of the suite. An existing choice is
  // respected; only a fresh install lands here.
  return v === "upleb" || v === "fizx" ? v : "mono";
}
const PLAYLIST_KEY = "nplay.playlist";
const PLAYLIST_OLD_KEY = "nplay.playlist.paths";
const PLAYLIST_FILE_KEY = "nplay.playlist.file";
const PHONE_ADDS_KEY = "nplay.phone.add";
const PHONE_FOLLOW_KEY = "nplay.phone.follow";
const PLAYLIST_SORT_KEY = "nplay.playlist.sort";
const REPEAT_KEY = "nplay.repeat";
const SHUFFLE_KEY = "nplay.shuffle";

type RepeatMode = "off" | "all" | "one";

/** A shuffled permutation of [0..len), with `first` (the current track) moved
 *  to the front so shuffle continues from what's playing. Fisher–Yates, so
 *  every track appears once — no track repeats until the list is exhausted. */
function makeShuffleOrder(len: number, first: number): number[] {
  const order = Array.from({ length: len }, (_, i) => i);
  for (let i = len - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [order[i], order[j]] = [order[j], order[i]];
  }
  if (first >= 0) {
    const k = order.indexOf(first);
    if (k > 0) {
      order.splice(k, 1);
      order.unshift(first);
    }
  }
  return order;
}

/** A track as a playlist saves it: the path finds it here, the names anywhere
 *  else. An older nplay reads the same list, by its paths. */
function toEntry(t: Track): TrackEntry {
  const { path, title, artist, album, trackNo, discNo, duration } = t;
  return { path, title, artist, album, trackNo, discNo, duration };
}

/** A playlist file's name, without its folder and ending. */
function playlistName(path: string): string {
  return (path.split(/[/\\]/).pop() ?? path).replace(/\.xspf$/i, "");
}

/** Build a Track from an entry the library couldn't resolve (file moved, or
 *  an .xspf pointing outside the library) so it still shows + plays by path. */
function synthTrack(e: TrackEntry, i: number): Track {
  return {
    id: -(i + 1),
    albumId: -1,
    path: e.path,
    title: e.title || e.path.split("/").pop() || e.path,
    trackNo: e.trackNo ?? null,
    discNo: e.discNo ?? null,
    artist: e.artist ?? null,
    album: e.album ?? null,
    duration: e.duration ?? null,
    codec: null,
    sampleRate: null,
    bitDepth: null,
    isVideo: false,
    playable: true,
  };
}

/** Resolve persisted/imported entries to library Tracks (preserving order),
 *  synthesizing any the library doesn't know. */
async function resolveEntries(entries: TrackEntry[]): Promise<Track[]> {
  if (!entries.length) return [];
  const found = await resolveTracks(entries);
  return entries.map((e, i) => found[i] ?? synthTrack(e, i));
}

function albumsById(albums: Album[]): Map<number, Album> {
  // By its copies' ids too: a track queued before they were merged has those.
  return new Map(albums.flatMap((a) => [a.id, ...a.copies].map((id) => [id, a] as const)));
}

/** The playing track after a scan, which numbers tracks and albums afresh: `row`
 *  is what it resolves to now. If its file is gone, or `row` is another file of
 *  the same track, it plays on as it was, with the ids of `row`. */
function relinkPlaying(cur: Track, row: Track): Track {
  return row.id >= 0 && row.path === cur.path
    ? row
    : { ...cur, id: row.id, albumId: row.albumId };
}

/** Comparator for a playlist sort view. Album metadata (artist, album,
 *  disc/track no) is resolved through albumById; ties fall through to a
 *  disc/track/title order so an album sort reads in play order. */
function makePlaylistCmp(
  key: PlaylistSortKey,
  albumById: Map<number, Album>,
): (a: Track, b: Track) => number {
  const meta = (t: Track) => albumById.get(t.albumId);
  const byAlbumTrack = (a: Track, b: Track) =>
    (a.discNo ?? 1) - (b.discNo ?? 1) ||
    (a.trackNo ?? 0) - (b.trackNo ?? 0) ||
    a.title.localeCompare(b.title);
  return (a, b) => {
    switch (key) {
      case "title":
        return a.title.localeCompare(b.title);
      case "duration":
        return (a.duration ?? 0) - (b.duration ?? 0);
      case "artist":
        return (
          (meta(a)?.artist ?? "").localeCompare(meta(b)?.artist ?? "") ||
          (meta(a)?.album ?? "").localeCompare(meta(b)?.album ?? "") ||
          byAlbumTrack(a, b)
        );
      case "album":
        return (
          (meta(a)?.album ?? "").localeCompare(meta(b)?.album ?? "") ||
          byAlbumTrack(a, b)
        );
    }
  };
}

/** Present the canonical manual order through an optional sort view. Returns
 *  the display tracks plus `toManual`, mapping each display row back to its
 *  index in `manual` — so a per-row edit (remove) under an active sort targets
 *  the right manual entry even with duplicate tracks. `key === null` is the
 *  Manual view: the manual order verbatim. The sort is stable (ties keep manual
 *  order) so it never scrambles equal keys. */
function derivePlaylistView(
  manual: Track[],
  key: PlaylistSortKey | null,
  albumById: Map<number, Album>,
): { tracks: Track[]; toManual: number[] } {
  if (!key) return { tracks: manual, toManual: manual.map((_, i) => i) };
  const cmp = makePlaylistCmp(key, albumById);
  const decorated = manual.map((t, i) => ({ t, i }));
  decorated.sort((a, b) => cmp(a.t, b.t) || a.i - b.i);
  return {
    tracks: decorated.map((d) => d.t),
    toManual: decorated.map((d) => d.i),
  };
}

/** A boolean persisted to localStorage (panel collapse states). */
type PanelId = "home" | "collection" | "playlist" | "nowplaying";
const PANEL_ICON = {
  home: LayoutGrid,
  collection: ListMusic,
  playlist: ListPlus,
  nowplaying: Music,
} as const;
// Which open panels keep their place as the window narrows, first to last.
const PANEL_PRIORITY: PanelId[] = ["home", "collection", "nowplaying", "playlist"];

function usePersistedBool(key: string, def = false) {
  const [v, setV] = useState(() => {
    const s = localStorage.getItem(key);
    return s === "1" ? true : s === "0" ? false : def;
  });
  useEffect(() => {
    localStorage.setItem(key, v ? "1" : "0");
  }, [key, v]);
  return [v, setV] as const;
}


const NO_MARKS: CueMark[] = [];
const NO_HINTS: number[] = [];

// A video this long is a film or a mix, so a tracklist is worth offering. A
// music video is one track, and gets neither that nor the offer of lyrics.
const LONG_VIDEO_S = 20 * 60;

export default function App() {
  const [musicRoot, setRoot] = useState("");
  const [appVersion, setAppVersion] = useState<string | null>(null);
  const [mediaBaseUrl, setMediaBaseUrl] = useState("");
  const [albums, setAlbums] = useState<Album[]>([]);
  // What ndisc lists that has no music here. Kept apart from `albums`, which
  // is what can be played; only the two browsing panels ever see both.
  const [elsewhere, setElsewhere] = useState<Album[]>([]);
  const [showElsewhere, setShowElsewhere] = useState(
    () => localStorage.getItem(ELSEWHERE_KEY) === "1",
  );
  useEffect(() => {
    localStorage.setItem(ELSEWHERE_KEY, showElsewhere ? "1" : "0");
  }, [showElsewhere]);
  const [stats, setStats] = useState<LibraryStats | null>(null);
  // Main work area: the column layout, or the flat sortable table view.
  // A phone has no table; it has the discography there instead, apart from
  // Home, which shows only what can be played.
  const [view, setView] = useState<"library" | "table" | "discography">("library");
  const disco = PHONE && view === "discography" && elsewhere.length > 0;
  const listed = useMemo(() => {
    if (PHONE) return disco ? [...albums.filter((a) => a.mark), ...elsewhere] : albums;
    return showElsewhere && elsewhere.length ? [...albums, ...elsewhere] : albums;
  }, [albums, elsewhere, showElsewhere, disco]);
  // Bumped on each library refresh so the table view reloads after a scan.
  const [libVersion, setLibVersion] = useState(0);
  const [loadingAlbums, setLoadingAlbums] = useState(true);
  // What the library load is currently doing — surfaced next to the spinner so
  // a slow step (e.g. re-joining a freshly exported catalogue) says so.
  const [loadPhase, setLoadPhase] = useState("loading library…");
  const [scanning, setScanning] = useState(false);
  // An update from ndisc is running (the refresh button's quick kind).
  const [updating, setUpdating] = useState(false);
  // The last refresh's failure, shown beside its button until the next one:
  // a scan that fails otherwise looks like one that did nothing.
  const [scanError, setScanError] = useState<string | null>(null);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [healthOpen, setHealthOpen] = useState(false);
  const [starsOpen, setStarsOpen] = useState(false);
  const [phoneOpen, setPhoneOpen] = useState(false);
  // Waiting to go on the phone: folders of albums, and files of tracks.
  const [phoneAdds, setPhoneAdds] = useState<string[]>(() => {
    try {
      const v: unknown = JSON.parse(localStorage.getItem(PHONE_ADDS_KEY) ?? "[]");
      return Array.isArray(v) ? v.filter((d) => typeof d === "string") : [];
    } catch {
      return [];
    }
  });
  useEffect(() => localStorage.setItem(PHONE_ADDS_KEY, JSON.stringify(phoneAdds)), [phoneAdds]);
  // And the playlists and collections to keep there.
  const [phoneFollow, setPhoneFollow] = useState<PhoneFollow[]>(() => {
    try {
      const v: unknown = JSON.parse(localStorage.getItem(PHONE_FOLLOW_KEY) ?? "[]");
      return Array.isArray(v) ? v.filter((f) => f && typeof f.id === "string" && typeof f.name === "string") : [];
    } catch {
      return [];
    }
  });
  useEffect(() => localStorage.setItem(PHONE_FOLLOW_KEY, JSON.stringify(phoneFollow)), [phoneFollow]);
  const phoneWaiting = phoneAdds.length + phoneFollow.length;
  const togglePhoneAdd = useCallback(
    (a: Album) => setPhoneAdds((d) => (d.includes(a.dir) ? d.filter((x) => x !== a.dir) : [...d, a.dir])),
    [],
  );
  const lastScannedAt = stats?.lastScannedAt ?? null;

  // The playlist IS the play queue: `index` points at the track playing
  // within it. Building a list (add / load) and playing it are the same list,
  // so there's no separate ephemeral queue to mirror.
  //
  // `manualOrder` is the canonical, drag-curated, persisted sequence.
  // `sortKey` selects a transient sort *view* over it (null = Manual, the raw
  // curated order). Sorting never mutates `manualOrder`, so switching back to
  // Manual always restores exactly what the user arranged. The played/shown
  // `playlist` is derived from the two just below, once `albumById` exists.
  const [manualOrder, setManualOrder] = useState<Track[]>([]);
  const [sortKey, setSortKey] = useState<PlaylistSortKey | null>(null);
  const [index, setIndex] = useState(-1);
  const [repeat, setRepeat] = useState<RepeatMode>(() => {
    const s = localStorage.getItem(REPEAT_KEY);
    return s === "all" || s === "one" ? s : "off";
  });
  const [shuffle, setShuffle] = useState(
    () => localStorage.getItem(SHUFFLE_KEY) === "1",
  );
  // Shuffle play order: a permutation of playlist indices walked by next/prev
  // while shuffle is on. Regenerated when shuffle turns on or the list resizes.
  const [order, setOrder] = useState<number[]>([]);
  const [playlistDir, setPlaylistDir] = useState<string | null>(null);
  // The file the list was opened from or last saved to, which Save offers
  // again. Kept between launches, as the list is. Dropped once the list is
  // replaced or cleared, so that Save never offers it for other music.
  const [playlistFile, setPlaylistFile] = useState<string | null>(() =>
    localStorage.getItem(PLAYLIST_FILE_KEY),
  );
  useEffect(() => {
    if (playlistFile) localStorage.setItem(PLAYLIST_FILE_KEY, playlistFile);
    else localStorage.removeItem(PLAYLIST_FILE_KEY);
  }, [playlistFile]);
  const [dbPath, setDbPath] = useState<string | null>(null);
  const [sort, setSort] = useState<SortKey>("artist");
  const [filter, setFilter] = useState("");
  const [videoOnly, setVideoOnly] = useState(false);
  const [recentOnly, setRecentOnly] = useState(false);
  // Record-label filter over the Collection. Labels are joined from ndisc's
  // catalogue export, so the list is empty until that manifest exists.
  const [labelFilter, setLabelFilter] = useState("");
  const [labels, setLabels] = useState<LabelCount[]>([]);
  // Library sources (roots.json). One library, with a filter by source; the
  // control shows only when there is more than one.
  const [sources, setSources] = useState<LibrarySource[]>([]);
  // ndisc's own collections (catalogue.json), each a button.
  const [collections, setCollections] = useState<LibraryCollection[]>([]);
  // Set when playback stopped because a track's collection went away (its
  // drive ejected): the name, shown beside the collection pills.
  const [offlineStop, setOfflineStop] = useState<string | null>(null);
  const [sourceFilter, setSourceFilter] = useState<string>(
    () => localStorage.getItem("nplay.source") ?? "",
  );
  useEffect(() => {
    localStorage.setItem("nplay.source", sourceFilter);
  }, [sourceFilter]);
  const colButtons = useMemo(
    () => collectionButtons(listed, sources, collections),
    [listed, sources, collections],
  );
  // A remembered choice that is gone (from roots.json or ndisc) would hide
  // everything.
  useEffect(() => {
    if (sources.length && sourceFilter && !colButtons.some((b) => b.key === sourceFilter)) {
      setSourceFilter("");
    }
  }, [sources, colButtons, sourceFilter]);
  const shownAlbums = useMemo(
    () => (sourceFilter ? listed.filter((a) => inCollection(a, sourceFilter)) : listed),
    [listed, sourceFilter],
  );
  // Home stays as it is behind a phone's discography, and so keeps its place.
  const homeAlbums = useMemo(
    () => (!PHONE ? shownAlbums : sourceFilter ? albums.filter((a) => inCollection(a, sourceFilter)) : albums),
    [shownAlbums, albums, sourceFilter],
  );
  // The same choice for the track table, or null for everything.
  const shownAlbumIds = useMemo(
    () => (sourceFilter ? new Set(shownAlbums.map((a) => a.id)) : null),
    [shownAlbums, sourceFilter],
  );
  // Home is the opening screen: always expanded at launch, whatever it was
  // left as. Its collapse state lives for the session only.
  const [homeCollapsed, setHomeCollapsed] = useState(false);
  // Home's cover size persists, unlike its collapse state.
  const [homeSize, setHomeSize] = useState<HomeSize>(readHomeSize);
  useEffect(() => saveHomeSize(homeSize), [homeSize]);
  const [colCollapsed, setColCollapsed] = usePersistedBool("nplay.col.collapsed");
  const [plCollapsed, setPlCollapsed] = usePersistedBool("nplay.playlist.collapsed");
  const [npCollapsed, setNpCollapsed] = usePersistedBool("nplay.nowplaying.collapsed");
  // The panel last opened from the header: first in line when space is short.
  const [lastOpened, setLastOpened] = useState<PanelId | null>(null);
  // Pinned overlays for when Now playing is off screen: the cover (or video),
  // lyrics, and the spectrum. They stay up until closed.
  const [ovCover, setOvCover] = usePersistedBool("nplay.overlay.cover");
  const [ovLyrics, setOvLyrics] = usePersistedBool("nplay.overlay.lyrics");
  const [ovSpectrum, setOvSpectrum] = usePersistedBool("nplay.overlay.spectrum");
  // A phone has one pop-up in place of the panel and its overlays.
  const [playingOpen, setPlayingOpen] = useState(false);
  // Window width in CSS px, which decides how many panels fit.
  const [mainWidth, setMainWidth] = useState(() => window.innerWidth);
  useEffect(() => {
    const on = () => setMainWidth(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [theme, setTheme] = useState<Theme>(loadTheme);
  useEffect(() => {
    const root = document.documentElement.classList;
    root.toggle("theme-upleb", theme === "upleb");
    root.toggle("theme-mono", theme === "mono");
    localStorage.setItem(THEME_KEY, theme);
  }, [theme]);

  const [volume, setVolume] = useState(() => {
    const s = localStorage.getItem(VOLUME_KEY);
    const v = s != null ? parseFloat(s) : NaN;
    return isFinite(v) ? Math.min(1, Math.max(0, v)) : 1;
  });

  // The authoritative now-playing track — a first-class state, deliberately
  // NOT derived from playlist[index]. Playback is decoupled from the queue so
  // that replacing the queue (opening a saved playlist), pruning it, or a
  // library rescan never interrupts the current track: it plays to the end
  // unless the user intervenes (audio and video alike). The playlist + `index`
  // are the up-next cursor that prev/next/auto-advance walk once it ends.
  const [nowPlaying, setNowPlaying] = useState<Track | null>(null);
  const current = nowPlaying;
  useEffect(() => {
    if (!current) setPlayingOpen(false);
  }, [current]);
  // For a scan, which outlives the render it was started from.
  const nowPlayingRef = useRef<Track | null>(null);
  nowPlayingRef.current = nowPlaying;
  // Picture-playable video = an mp4/m4v container (h264/aac/ac3 all play via
  // WebKit2GTK+libav over the loopback server); these route to the <video>
  // element. Other containers (mkv/avi/mpg/…) stay rodio audio-only until a
  // future ntree normalize pass remuxes them to mp4.
  const currentIsPlayableVideo =
    !!current?.isVideo && /\.(mp4|m4v)$/i.test(current.path);

  const albumById = useMemo(() => albumsById(albums), [albums]);
  const currentAlbum = current ? albumById.get(current.albumId) ?? null : null;

  // The played + displayed queue: the manual order seen through the active
  // sort view. `plToManual[displayIndex]` is the row's slot in `manualOrder`,
  // so a per-row edit under a sort still targets the right manual entry. All
  // playback reads (advance, playableSeq, index) run against this derived
  // order, so playback follows what the user sees.
  const { tracks: playlist, toManual: plToManual } = useMemo(
    () => derivePlaylistView(manualOrder, sortKey, albumById),
    [manualOrder, sortKey, albumById],
  );

  // The current track's hand-set BPM, if it has one in the suite store.
  const [bpm, setBpm] = useState<TrackBpm | null>(null);
  useEffect(() => {
    setBpm(null);
    const id = current?.id;
    if (id == null) return;
    let alive = true;
    trackBpm(id)
      .then((v) => {
        if (alive) setBpm(v);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [current?.id]);

  // Lyrics for the current track: a sidecar file beside it (`<track>.lrc`, or
  // `.txt`). Read from disk each time the track changes — nothing is cached or
  // stored, so adding or editing the file takes effect on the next play.
  const [lyrics, setLyrics] = useState<LyricsFile | null>(null);
  const [lyricsCollapsed, setLyricsCollapsed] = usePersistedBool("nplay.lyrics.collapsed");
  // An edit in progress is pinned to the track it was started for, not to
  // whatever is playing: if playback moves on mid-paste the draft stays put and
  // still saves beside the right file.
  const [lyricsEdit, setLyricsEdit] = useState<{
    path: string;
    title: string;
    initial: string;
  } | null>(null);
  // The tracklist of a DJ mix (`<track>.ndj`, schema/ndj-v1.md). It takes the
  // lyrics' place in the panel: a mix has one or the other.
  const [ndj, setNdj] = useState<{ track: string; text: string } | null>(null);
  const [ndjEdit, setNdjEdit] = useState<{
    path: string;
    title: string;
    initial: string;
  } | null>(null);
  // Its timed tracks, in seconds, for the ticks on the progress bar.
  const marks = useMemo(
    () => (ndj ? parseNdj(ndj.text).cues.flatMap((c) => (c.t === null ? [] : [c.t / 1000])) : []),
    [ndj],
  );
  // For each of its lines, whether the track is in the library or starred. Asked
  // again when a line, a star or the library changes, not when only a time does.
  const [marksFor, setMarksFor] = useState<{ asked: string; marks: CueMark[] } | null>(null);
  const [starVersion, setStarVersion] = useState(0);
  const asked = useMemo(() => {
    if (!ndj) return null;
    return JSON.stringify({ mix: mixOf(ndj.track, ndj.text), lines: mixLines(ndj.text) });
  }, [ndj]);
  useEffect(() => {
    if (asked === null) return;
    const { mix, lines } = JSON.parse(asked) as { mix: Mix; lines: CueLine[] };
    let alive = true;
    cueMarks(mix, lines)
      .then((marks) => {
        if (alive) setMarksFor({ asked, marks });
      })
      .catch((e) => console.error("tracklist marks", e));
    return () => {
      alive = false;
    };
  }, [asked, libVersion, starVersion]);
  // Marks go by line number, so never show those of another list.
  const cueMarkList = marksFor !== null && marksFor.asked === asked ? marksFor.marks : NO_MARKS;
  const starCue = (index: number, on: boolean) => {
    if (asked === null) return;
    const { mix, lines } = JSON.parse(asked) as { mix: Mix; lines: CueLine[] };
    setCueStar(mix, lines, index, on)
      .then(() => setStarVersion((v) => v + 1))
      .catch((e) => console.error("star", e));
  };
  // The sound of the mix, drawn on the progress bar. Only for one with a
  // tracklist: working it out takes seconds, and that is where it helps.
  const [shape, setShape] = useState<{ track: string; shape: SoundShape } | null>(null);
  const mixPath = ndj?.track ?? null;
  useEffect(() => {
    if (mixPath === null) return;
    let alive = true;
    soundShape(mixPath)
      .then((s) => {
        if (alive) setShape({ track: mixPath, shape: s });
      })
      .catch((e) => console.error("sound shape", e));
    return () => {
      alive = false;
    };
  }, [mixPath]);
  const mixShape = shape !== null && shape.track === mixPath ? shape.shape : null;
  const [marking, setMarking] = useState(false);
  const [laneSlot, setLaneSlot] = useState<HTMLElement | null>(null);
  // Bumped when the text editor saves, so the list starts again from the file.
  const [ndjVersion, setNdjVersion] = useState(0);
  const [listeningOpen, setListeningOpen] = useState(false);
  // Bumped when a file of my listening was loaded: the tracklist may be new.
  const [listeningVersion, setListeningVersion] = useState(0);
  // Bumped when a tracklist or playlist was saved here, for the computer.
  const [leaveVersion, setLeaveVersion] = useState(0);
  const sheetEdit = lyricsEdit !== null || ndjEdit !== null;
  const hasSheet = sheetEdit || lyrics !== null || ndj !== null;
  const lyricsOpen = sheetEdit || (hasSheet && !lyricsCollapsed);
  const startNdjEdit = () => {
    if (!current) return;
    // A `.txt` beside a mix is most likely its tracklist: start from it.
    const initial = ndj?.text ?? lyrics?.text ?? "";
    setNdjEdit({ path: current.path, title: current.title, initial });
    setOvLyrics(true);
  };
  const saveNdj = async (track: string, text: string) => {
    await saveTrackNdj(track, text);
    setNdj((was) => (was?.track === track ? { track, text } : was));
    setLeaveVersion((v) => v + 1);
  };
  const saveNdjEdit = async (text: string) => {
    if (!ndjEdit) return;
    const doc = importNdj(text);
    const wrong = outOfOrder(doc.cues);
    if (wrong >= 0) throw new Error(`Track ${wrong + 1} starts before the track above it.`);
    const body = formatNdj(doc);
    await saveTrackNdj(ndjEdit.path, body);
    if (current?.path === ndjEdit.path) {
      setNdj({ track: ndjEdit.path, text: body });
      setNdjVersion((v) => v + 1);
      setLyricsCollapsed(false);
    }
    setNdjEdit(null);
    setLeaveVersion((v) => v + 1);
  };
  useEffect(() => {
    setNdj(null);
    const path = current?.path;
    if (!path) return;
    let alive = true;
    trackNdj(path)
      .then((text) => {
        if (!alive || text === null) return;
        setNdj({ track: path, text });
        setNdjVersion((v) => v + 1);
      })
      .catch((e) => console.error("tracklist", e));
    return () => {
      alive = false;
    };
  }, [current?.path, listeningVersion]);
  const startLyricsEdit = () => {
    if (!current) return;
    setLyricsEdit({ path: current.path, title: current.title, initial: lyrics?.text ?? "" });
    setOvLyrics(true);
  };
  const saveLyricsEdit = async (text: string) => {
    if (!lyricsEdit) return;
    const written = await saveTrackLyrics(lyricsEdit.path, text);
    // Show the result straight away if that track is still the one playing.
    if (current?.path === lyricsEdit.path) {
      setLyrics({ path: written, text });
      setLyricsCollapsed(false);
    }
    setLyricsEdit(null);
  };
  useEffect(() => {
    setLyrics(null);
    const path = current?.path;
    if (!path) return;
    let alive = true;
    trackLyrics(path)
      .then((v) => {
        if (alive) setLyrics(v);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [current?.path]);

  // --- data loading ---------------------------------------------------------
  // `quiet` keeps the library on screen, and its scroll position, meanwhile.
  async function refreshAlbums(quiet = false): Promise<Album[]> {
    if (!quiet) setLoadingAlbums(true);
    try {
      // Re-join ndisc's catalogue before listing, so labels are current on every
      // library load — no rescan needed after re-exporting the manifest from
      // ndisc. Cheap (indexed UPDATE by dir) and a no-op if the export is absent.
      setLoadPhase("syncing labels…");
      await refreshCatalogue().catch(() => 0);
      setLoadPhase("loading library…");
      const [list, away] = await Promise.all([listAlbums(), listElsewhere().catch(() => [])]);
      // The playing track is looked up again by path and set together with the
      // new albums, so it never shows the album that now has its old id.
      const playing = nowPlayingRef.current;
      const row = playing && (await resolveEntries([toEntry(playing)]).catch(() => []))[0];
      setAlbums(list);
      setElsewhere(away);
      if (row) setNowPlaying((cur) => (cur?.path === playing.path ? relinkPlaying(cur, row) : cur));
      // Set together: a remembered collection is dropped if it isn't listed
      // once the folders are known.
      Promise.all([librarySources().catch(() => []), libraryCollections().catch(() => [])]).then(
        ([s, c]) => {
          setSources(s);
          setCollections(c);
        },
      );
      setLibVersion((v) => v + 1);
      libraryStats()
        .then(setStats)
        .catch(() => {});
      // Label vocabulary follows the library — a scan re-joins ndisc's
      // catalogue, so the filter's options refresh with it.
      listLabels()
        .then(setLabels)
        .catch(() => setLabels([]));
      return list;
    } finally {
      setLoadingAlbums(false);
    }
  }

  useEffect(() => {
    getConfig().then((c) => setRoot(c.musicRoot));
    getVersion()
      .then(setAppVersion)
      .catch(() => setAppVersion(null));
    mediaBase().then(setMediaBaseUrl).catch(() => {});
    libraryDbPath().then(setDbPath).catch(() => {});
    refreshAlbums();
    const un = onScanProgress(setProgress);
    return () => {
      un.then((f) => f());
    };
  }, []);

  // The discography goes to a phone as one file (carry.rs).
  const [carrying, setCarrying] = useState<{ busy: boolean; text: string } | null>(null);
  async function carryDiscography() {
    try {
      if (PHONE) {
        const picked = await open({ multiple: false, filters: IOS ? [{ name: "Discography", extensions: ["json"] }] : undefined });
        if (typeof picked !== "string") return;
        setCarrying({ busy: true, text: "Loading…" });
        const n = await loadDiscography(await readable(picked));
        await refreshAlbums(true);
        setCarrying({ busy: false, text: `${n.releases.toLocaleString()} releases loaded` });
        return;
      }
      const dest = await save({
        defaultPath: "discography-for-phone.json",
        filters: [{ name: "Discography", extensions: ["json"] }],
      });
      if (!dest) return;
      setCarrying({ busy: true, text: "Making small covers…" });
      const n = await saveDiscography(dest);
      setCarrying({ busy: false, text: `${n.releases.toLocaleString()} releases saved` });
    } catch (e) {
      setCarrying({ busy: false, text: String(e) });
    }
  }

  // The quick refresh: what ndisc shares, without reading the music folders.
  async function updateFromNdisc() {
    setUpdating(true);
    setScanError(null);
    try {
      // Asked for directly, so a file that can't be read is reported; the
      // reload below ignores one.
      await refreshCatalogue();
      await refreshAlbums(true);
    } catch (e) {
      console.error("update from ndisc failed", e);
      setScanError(`update from ndisc failed: ${e}`);
    } finally {
      setUpdating(false);
    }
  }

  const listeningBusy =
    marking || ndjEdit
      ? "A tracklist is being edited. Finish that before loading."
      : scanning
        ? "The library is being scanned. Wait for that before loading."
        : null;
  /** With the playlist files that were written over. */
  function listeningLoaded(replaced: string[]) {
    setStarVersion((v) => v + 1);
    setListeningVersion((v) => v + 1);
    // The open playlist is no longer what its file holds: don't offer to save
    // over it.
    if (playlistFile && replaced.includes(playlistFile)) setPlaylistFile(null);
  }

  async function doScan() {
    setScanning(true);
    setScanError(null);
    setProgress({ phase: "walk", done: 0, total: 0, path: "" });
    try {
      await scanLibrary();
      const byId = albumsById(await refreshAlbums());
      // Re-resolve the queue against the rebuilt index: entries whose files
      // vanished fall back to synthesized tracks (negative id → shown muted +
      // swept by the broom), and any that reappeared re-link to real tracks.
      // Order/length are preserved, so the play position stays valid.
      if (manualOrder.length) {
        const reresolved = await resolveEntries(
          manualOrder.map(toEntry),
        );
        setManualOrder(reresolved);
        // Keep the up-next cursor on the playing track across the rebuild
        // (matched by path — ids may be reassigned, and the row's path too if
        // its file was renamed), through the active sort view. Read now, not when the scan began: it may have moved on, to a
        // row that still had its old ids. Playback follows the path, so taking
        // the row's new ids does not interrupt it.
        const playing = nowPlayingRef.current;
        if (playing) {
          const view = derivePlaylistView(reresolved, sortKey, byId).tracks;
          const now = reresolved[manualOrder.findIndex((t) => t.path === playing.path)];
          const at = now ? view.findIndex((t) => t.path === now.path) : -1;
          setIndex(at);
          if (at >= 0) {
            setNowPlaying((cur) => (cur?.path === playing.path ? relinkPlaying(cur, view[at]) : cur));
          }
        }
      }
      // The scan can finish in a second or two; hold a full "done" bar briefly
      // so the user actually sees it complete instead of a flicker.
      setProgress({ phase: "done", done: 1, total: 1, path: "" });
      await new Promise((r) => setTimeout(r, 900));
    } catch (e) {
      console.error("scan failed", e);
      setScanError(`scan failed: ${e}`);
    } finally {
      setScanning(false);
      setProgress(null);
    }
  }

  useSharing({
    busy: marking || ndjEdit !== null || scanning,
    changed: `${starVersion} ${listeningVersion} ${leaveVersion} ${albums.length}`,
    onTaken: (t) => {
      if (t.listening) listeningLoaded(t.replaced);
      if (t.error) setScanError(t.error);
      if (t.discography) setShowElsewhere(true);
      if (t.scan) void doScan();
      else if (t.discography) void refreshAlbums(true);
    },
  });

  async function chooseRoot() {
    const picked = await open({ directory: true, defaultPath: musicRoot });
    if (typeof picked === "string" && picked) {
      await setMusicRoot(picked);
      setRoot(picked);
      await doScan();
    }
  }

  // --- playback (Rust rodio backend over IPC) -------------------------------
  // Video files play audio-only (Rust extracts the track via ffmpeg). A file
  // that genuinely can't be decoded flags `error` in the status poll and is
  // skipped to the next track. Latest next handler held in a ref so the poll
  // never closes over stale queue/index state.
  // The webview <video> element (mounted in the Now-playing stage for mp4
  // tracks); the app transport drives it directly for video, rodio otherwise.
  const videoElRef = useRef<HTMLVideoElement | null>(null);

  // Replay the current track from the top (Repeat One, and the wrap-to-self
  // case). The play effect keys on track id, so a same-index replay won't
  // retrigger it — we kick playback directly.
  function restartCurrent() {
    setCurrentTime(0);
    setIsPlaying(true);
    if (currentIsPlayableVideo) {
      const el = videoElRef.current;
      if (el) {
        el.currentTime = 0;
        el.play().catch(() => {});
      }
    } else if (current) {
      audioPlay(current.path).catch(() => {});
    }
  }

  // The playable tracks in play order (shuffled when shuffle is on), with
  // undecodable formats (APE/WMA/…) dropped so prev/next/auto-advance never
  // target them. Manual selection can still land on one (the play-time skip
  // is the backstop). `playable !== false` so synthesized tracks count.
  function playableSeq(): number[] {
    const len = playlist.length;
    const base =
      shuffle && order.length === len ? order : playlist.map((_, i) => i);
    return base.filter((i) => playlist[i]?.playable !== false);
  }

  // Advance handler, held in a ref so the 250ms poll never closes over stale
  // index/playlist/mode state. `auto` = the track ended on its own (honours
  // Repeat One); a user skip or an error-skip passes false so it never traps
  // on one track. Honours Shuffle and Repeat All, over the playable sequence.
  const advanceRef = useRef<(auto: boolean) => void>(() => {});
  advanceRef.current = (auto: boolean) => {
    if (playlist.length === 0) return;
    if (auto && repeat === "one") {
      restartCurrent();
      return;
    }
    const seq = playableSeq();
    if (seq.length === 0) {
      setIsPlaying(false);
      audioStop().catch(() => {});
      return;
    }
    const pos = seq.indexOf(index);
    let next: number | null = null;
    if (pos === -1) {
      next = seq[0]; // current isn't a playable target → first playable
    } else if (pos < seq.length - 1) {
      next = seq[pos + 1];
    } else if (repeat === "all") {
      if (shuffle) {
        const fresh = makeShuffleOrder(playlist.length, -1);
        setOrder(fresh);
        next = fresh.find((i) => playlist[i]?.playable !== false) ?? null;
      } else {
        next = seq[0];
      }
    }
    if (next === null) {
      setIsPlaying(false);
      audioStop().catch(() => {});
    } else if (nowPlaying && playlist[next]?.path === nowPlaying.path) {
      // Wrapping to the same track (repeat-all over a single entry).
      restartCurrent();
    } else {
      setIndex(next);
      setNowPlaying(playlist[next]);
    }
  };

  // Play a fresh selection (e.g. an album from the Collection): it replaces
  // the playlist and starts at `startIndex`. The `＋` buttons are the
  // non-destructive path (append without disturbing what's playing).
  // These handlers are passed to the memoized Collection/Playlist panels, so
  // they're useCallback-stable — otherwise a new identity each render would
  // defeat the memo and re-render those panels on every position tick.
  const play = useCallback((tracks: Track[], startIndex: number) => {
    if (!tracks.length) return;
    const i = Math.max(0, Math.min(startIndex, tracks.length - 1));
    setManualOrder(tracks);
    setPlaylistFile(null);
    setSortKey(null); // a fresh selection defines its own manual order
    setIndex(i);
    setNowPlaying(tracks[i]);
  }, []);

  // --- playlist (the live play queue) --------------------------------------
  const addToPlaylist = useCallback((tracks: Track[]) => {
    // Append to the canonical manual order. Under an active sort the new rows
    // slot into their sorted place in the derived view; the up-next cursor is
    // refreshed by the next view-changing edit (in Manual view it's unmoved).
    setManualOrder((m) => [...m, ...tracks]);
  }, []);
  const playPlaylistAt = useCallback(
    (i: number) => {
      if (!playlist.length) return;
      const clamped = Math.max(0, Math.min(i, playlist.length - 1));
      setIndex(clamped);
      setNowPlaying(playlist[clamped]);
    },
    [playlist],
  );
  const removeFromPlaylist = useCallback(
    (i: number) => {
      // `i` indexes the displayed order; map it back to the manual slot so the
      // right entry is removed even under a sort (and with duplicate tracks).
      const manualIdx = plToManual[i];
      if (manualIdx == null) return;
      const nextManual = manualOrder.filter((_, j) => j !== manualIdx);
      setManualOrder(nextManual);
      // The cursor follows the playing track to its new slot in the view (or
      // detaches to -1 if its row was the one removed) — playback is untouched.
      const view = derivePlaylistView(nextManual, sortKey, albumById).tracks;
      setIndex(nowPlaying ? view.findIndex((t) => t.id === nowPlaying.id) : -1);
    },
    [manualOrder, plToManual, sortKey, albumById, nowPlaying],
  );
  const clearPlaylist = useCallback(() => {
    // Playback is independent of the queue: Clear empties the up-next list but
    // never interrupts the current track. Keep the playing track as the sole
    // remaining row (it still shows + anchors prev/next); fully empty + stop
    // only when nothing is playing. Either way, drop back to the Manual view.
    setSortKey(null);
    setPlaylistFile(null);
    if (nowPlaying) {
      setManualOrder([nowPlaying]);
      setIndex(0);
      return;
    }
    setManualOrder([]);
    setIndex(-1);
    audioStop().catch(() => {});
    if (videoElRef.current) videoElRef.current.pause();
  }, [nowPlaying]);

  // Bulk-prune the playlist by a keep-predicate. The predicate is value-based,
  // so it filters the canonical manual order directly; the sort view and the
  // shuffle `order` re-derive. Backs the toolbar cleanup actions.
  const prunePlaylist = useCallback(
    (keep: (t: Track) => boolean) => {
      const nextManual = manualOrder.filter(keep);
      setManualOrder(nextManual);
      // Re-point the cursor at the playing track's new slot in the view (-1 if
      // it was itself pruned); playback continues regardless.
      const view = derivePlaylistView(nextManual, sortKey, albumById).tracks;
      setIndex(nowPlaying ? view.findIndex((t) => t.id === nowPlaying.id) : -1);
    },
    [manualOrder, sortKey, albumById, nowPlaying],
  );
  // "Unavailable" = can't contribute real playback from the library: either an
  // undecodable format (playable === false) or an entry that no longer matches
  // the collection (synthesized fallback → negative id; file moved/removed).
  const removeUnavailableFromPlaylist = useCallback(
    () => prunePlaylist((t) => t.playable !== false && t.id >= 0),
    [prunePlaylist],
  );
  const removeDuplicatesFromPlaylist = useCallback(() => {
    const seen = new Set<string>();
    prunePlaylist((t) => {
      if (seen.has(t.path)) return false;
      seen.add(t.path);
      return true;
    });
  }, [prunePlaylist]);

  // Drag-drop reorder: the move is expressed over the displayed rows, and the
  // result becomes the new manual order — so dragging while a sort is active
  // commits that exact arrangement and drops back to the Manual view. The
  // shuffle `order` re-derives via the [shuffle, playlist] effect below.
  const reorderPlaylist = useCallback(
    (from: number, to: number) => {
      if (from === to) return;
      const next = playlist.slice();
      const [moved] = next.splice(from, 1);
      next.splice(to, 0, moved);
      setManualOrder(next);
      setSortKey(null);
      setIndex(nowPlaying ? next.findIndex((t) => t.id === nowPlaying.id) : -1);
    },
    [playlist, nowPlaying],
  );
  // Sort is a non-destructive view over the manual order: `null` restores the
  // curated Manual order, any key sorts for display without touching
  // `manualOrder`, so switching back to Manual is always exact.
  const sortPlaylist = useCallback(
    (key: PlaylistSortKey | null) => {
      setSortKey(key);
      const view = derivePlaylistView(manualOrder, key, albumById).tracks;
      setIndex(nowPlaying ? view.findIndex((t) => t.id === nowPlaying.id) : -1);
    },
    [manualOrder, albumById, nowPlaying],
  );

  // Auto-persist the working playlist, and restore it on launch (resolving its
  // entries back to fresh library tracks). `hydrated` gates the
  // save effect so the initial empty render doesn't clobber saved data.
  const hydratedRef = useRef(false);
  useEffect(() => {
    (async () => {
      try {
        const raw = localStorage.getItem(PLAYLIST_KEY);
        const entries = raw ? (JSON.parse(raw) as TrackEntry[]) : [];
        if (Array.isArray(entries) && entries.length) {
          // The list as it was before playlists had names, kept once.
          if (raw && entries.every((e) => e.album === undefined) && !localStorage.getItem(PLAYLIST_OLD_KEY)) {
            localStorage.setItem(PLAYLIST_OLD_KEY, raw);
          }
          setManualOrder(await resolveEntries(entries));
        }
        // Restore the sort view too, so a relaunch reopens on the same order.
        const savedSort = localStorage.getItem(PLAYLIST_SORT_KEY);
        if (
          savedSort === "title" ||
          savedSort === "artist" ||
          savedSort === "album" ||
          savedSort === "duration"
        ) {
          setSortKey(savedSort);
        }
      } catch (e) {
        console.error("playlist restore failed", e);
      }
      hydratedRef.current = true;
    })();
    defaultPlaylistDir()
      .then(setPlaylistDir)
      .catch(() => {});
  }, []);

  // Persist the canonical manual order (never the transient sort view) so the
  // curated arrangement always comes back on launch.
  useEffect(() => {
    if (!hydratedRef.current) return;
    localStorage.setItem(PLAYLIST_KEY, JSON.stringify(manualOrder.map(toEntry)));
  }, [manualOrder]);
  useEffect(() => {
    if (!hydratedRef.current) return;
    localStorage.setItem(PLAYLIST_SORT_KEY, sortKey ?? "");
  }, [sortKey]);

  // Persist the play modes.
  useEffect(() => {
    localStorage.setItem(REPEAT_KEY, repeat);
  }, [repeat]);
  useEffect(() => {
    localStorage.setItem(SHUFFLE_KEY, shuffle ? "1" : "0");
  }, [shuffle]);

  // (Re)build the shuffle order when shuffle turns on or the displayed order
  // changes (resize, sort, reorder, manual restore), keeping the current track
  // at the front. Keyed on `playlist` (not just its length) so a same-length
  // re-sort still refreshes the permutation. Deliberately not keyed on `index`
  // (a track change shouldn't reshuffle); reading it here is fine.
  useEffect(() => {
    if (shuffle) setOrder(makeShuffleOrder(playlist.length, index));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shuffle, playlist]);

  function cycleRepeat() {
    setRepeat((r) => (r === "off" ? "all" : r === "all" ? "one" : "off"));
  }
  function toggleShuffle() {
    setShuffle((s) => !s);
  }

  // Import a Strawberry/XSPF playlist into the working list.
  const [phoneLists, setPhoneLists] = useState<"open" | "save" | null>(null);
  const openPlaylistFile = useCallback(async (picked: string) => {
    try {
      const items = parseXspf(await readTextFile(picked));
      setManualOrder(await resolveEntries(items));
      // Never offer to overwrite a file nothing could be read from.
      setPlaylistFile(items.length ? picked : null);
      setSortKey(null); // an opened file is its own fresh manual order
      // Opening a playlist replaces the up-next queue but must NOT interrupt
      // what's playing (audio or video). Detach the cursor (index → -1) and
      // leave nowPlaying untouched, so the current track plays to its end; when
      // it finishes, auto-advance rolls into this freshly-opened list from the
      // top. (If nothing is playing, the first Play/Next starts it there.)
      setIndex(-1);
    } catch (e) {
      console.error("playlist load failed", e);
    }
  }, []);
  const loadPlaylistFile = useCallback(async () => {
    if (PHONE) return setPhoneLists("open");
    const picked = await open({
      defaultPath: playlistDir ?? undefined,
      filters: [{ name: "XSPF playlist", extensions: ["xspf"] }],
    });
    if (typeof picked === "string" && picked) await openPlaylistFile(picked);
  }, [playlistDir, openPlaylistFile]);

  // Export the working list as an .xspf (Strawberry-compatible).
  const savePlaylistFile = useCallback(async () => {
    if (!playlist.length) return;
    if (PHONE) return setPhoneLists("save");
    const dest = await save({
      defaultPath: playlistFile ?? `${playlistDir ? playlistDir + "/" : ""}nplay.xspf`,
      filters: [{ name: "XSPF playlist", extensions: ["xspf"] }],
    });
    if (!dest) return;
    try {
      await writeTextFile(dest, buildXspf(playlist.map(toEntry), playlistName(dest)));
      setPlaylistFile(dest);
    } catch (e) {
      console.error("playlist save failed", e);
    }
  }, [playlist, playlistDir, playlistFile]);
  async function savePhonePlaylist(name: string) {
    const path = await keepPlaylist(name, buildXspf(playlist.map(toEntry), name));
    takeAlong(path);
    setLeaveVersion((v) => v + 1);
    setPlaylistFile(path);
  }

  // Stop = eject. Unloads the track and returns to the "Nothing playing" state
  // the app opens in — the only other way out of playback is letting the queue
  // run dry. The queue and its cursor survive, so Play picks up where it left
  // off (from the cursor, or the top if it was detached).
  function stop() {
    const el = videoElRef.current;
    if (el) {
      el.pause();
      el.currentTime = 0;
    }
    audioStop().catch(() => {});
    setNowPlaying(null);
    setIsPlaying(false);
    setCurrentTime(0);
    setDuration(0);
  }

  function toggle() {
    // Nothing loaded (fresh start, or just stopped) — Play re-enters the queue
    // at the cursor rather than being a dead button.
    if (!current) {
      if (playlist.length) playPlaylistAt(index >= 0 ? index : 0);
      return;
    }
    if (currentIsPlayableVideo) {
      const el = videoElRef.current;
      if (!el) return;
      if (el.paused) el.play().catch(() => {});
      else el.pause();
      setIsPlaying(!el.paused);
      return;
    }
    if (isPlaying) {
      setIsPlaying(false);
      audioPause().catch(() => {});
    } else {
      setIsPlaying(true);
      audioResume().catch(() => {});
    }
  }

  // Spacebar = play/pause, app-wide — but never while typing in a field (the
  // Collection / table filters). Held in a ref so the mount-once listener
  // always calls the latest toggle.
  const toggleRef = useRef(toggle);
  toggleRef.current = toggle;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.code !== "Space" && e.key !== " ") return;
      if (e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      const tag = el?.tagName;
      if (
        tag === "INPUT" ||
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        el?.isContentEditable
      )
        return;
      // Stop the page scroll and any focused-button Space activation.
      e.preventDefault();
      toggleRef.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  function prev() {
    const restart = () => {
      if (currentIsPlayableVideo) {
        if (videoElRef.current) videoElRef.current.currentTime = 0;
      } else {
        audioSeek(0).catch(() => {});
      }
      setCurrentTime(0);
    };
    // Past the first few seconds, "previous" restarts the track (familiar
    // transport behaviour) rather than stepping back.
    if (currentTime > 3) return restart();
    const seq = playableSeq();
    const pos = seq.indexOf(index);
    let p: number | null = null;
    if (pos === -1) p = seq[0] ?? null;
    else if (pos > 0) p = seq[pos - 1];
    else if (repeat === "all") p = seq[seq.length - 1];
    if (p === null) restart();
    else if (nowPlaying && playlist[p]?.path === nowPlaying.path) restart();
    else {
      setIndex(p);
      setNowPlaying(playlist[p]);
    }
  }

  function seek(t: number) {
    if (currentIsPlayableVideo) {
      if (videoElRef.current) videoElRef.current.currentTime = t;
    } else {
      audioSeek(t).catch(() => {});
    }
    setCurrentTime(t);
  }

  // Left and right skip 5 seconds, with Shift 30. Held in a ref so the listener
  // always calls the latest.
  const skipRef = useRef<(by: number) => void>(() => {});
  skipRef.current = (by) => {
    if (!current || !(duration > 0)) return;
    seek(Math.max(0, Math.min(duration - 1, currentTime + by)));
  };
  useEffect(() => {
    let last = 0;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const el = e.target as HTMLElement | null;
      if (el?.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el?.tagName ?? "")) return;
      e.preventDefault();
      // Held down, no faster than the decoder can follow.
      if (e.repeat && e.timeStamp - last < 200) return;
      last = e.timeStamp;
      skipRef.current((e.key === "ArrowLeft" ? -1 : 1) * (e.shiftKey ? 30 : 5));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // The position this instant, for marking: the polled one is up to 250 ms old.
  async function positionNow(): Promise<number> {
    if (currentIsPlayableVideo) return videoElRef.current?.currentTime ?? currentTime;
    return (await audioPosition()) / 1000;
  }

  function changeVolume(v: number) {
    setVolume(v);
    localStorage.setItem(VOLUME_KEY, String(v));
    audioSetVolume(v).catch(() => {});
    if (videoElRef.current) videoElRef.current.volume = v;
  }

  // Push the restored volume to the audio engine once on startup so the
  // backend matches the slider before the first track plays.
  useEffect(() => {
    audioSetVolume(volume).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Start playback whenever the current track changes (videos included —
  // Rust extracts their audio; the first play of a video transcodes, so it
  // may take a second or two to start). Keyed on the path: a scan gives the
  // playing track a new id, and that must not start it again.
  useEffect(() => {
    if (!current) return;
    setCurrentTime(0);
    setDuration(current.duration ?? 0);
    setIsPlaying(true);
    setOfflineStop(null);
    // mp4 → the <video> element owns playback (picture + sound); stop rodio,
    // and make sure the stage is open so the element actually exists.
    if (currentIsPlayableVideo) {
      audioStop().catch(() => {});
      setNpCollapsed(false);
      if (videoElRef.current) videoElRef.current.volume = volume;
      return;
    }
    // On a phone it starts with the play order, below.
    if (PHONE) return;
    audioPlay(current.path).catch((e) => console.error("play failed", e));
    audioSetVolume(volume).catch(() => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current?.path]);

  // On a phone the player has the whole play order: this window sleeps when the
  // screen is off. Tell it about every change, and follow where it went.
  const phone = useRef<{ gen: number; row: number; path: string | null }>({ gen: 0, row: -1, path: null });
  useEffect(() => {
    if (!PHONE) return;
    const seq = playableSeq();
    const gen = Math.max(Date.now(), phone.current.gen + 1);
    const play = current !== null && current.path !== phone.current.path;
    phone.current = { gen, row: index, path: current?.path ?? null };
    phoneLoad({
      gen,
      at: seq.indexOf(index),
      repeat,
      play,
      items: seq.map((row) => {
        const t = playlist[row];
        const a = albumById.get(t.albumId);
        return {
          row,
          path: t.path,
          title: t.title,
          artist: t.artist ?? a?.artist ?? "",
          album: t.album ?? a?.album ?? "",
          cover: a?.coverPath ?? null,
        };
      }),
    }).catch((e) => console.error("play order", e));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [playlist, order, shuffle, repeat, index, current?.path]);
  const followRef = useRef<(row: number) => void>(() => {});
  followRef.current = (row) => {
    const track = playlist[row];
    if (!track) return;
    phone.current = { ...phone.current, row, path: track.path };
    setIndex(row);
    setNowPlaying(track);
  };

  // Poll the backend for position / finished while a track is loaded.
  useEffect(() => {
    if (!current) return;
    let alive = true;
    const id = setInterval(async () => {
      // Video tracks: read position/duration straight off the <video> element
      // (it owns playback). It may not exist yet if the panel is mid-mount.
      if (currentIsPlayableVideo) {
        const el = videoElRef.current;
        if (!el || !alive) return;
        setCurrentTime(el.currentTime || 0);
        if (el.duration && isFinite(el.duration)) setDuration(el.duration);
        setIsPlaying(!el.paused && !el.ended);
        if (el.ended) advanceRef.current(true);
        return;
      }
      try {
        const s = await audioStatus();
        if (!alive) return;
        if (s.row !== undefined && s.gen === phone.current.gen && s.row !== phone.current.row) {
          followRef.current(s.row);
          return;
        }
        // A failed load (undecodable / audioless video) — skip to next.
        // `false` so a broken track can't trap us under Repeat One.
        if (s.error) {
          // The drive under this collection is gone: every following track
          // from it would fail too, so stop here instead of racing through
          // the queue, and refresh the pills so it shows as not found.
          if (s.offlineSource) {
            audioStop().catch(() => {});
            setIsPlaying(false);
            // The bar still holds the previous track's position (it played
            // until this one failed to open); show this track, unplayed.
            setCurrentTime(0);
            setDuration(current.duration ?? 0);
            setOfflineStop(s.offlineSource);
            librarySources().then(setSources).catch(() => {});
            return;
          }
          advanceRef.current(false);
          return;
        }
        setCurrentTime(s.positionMs / 1000);
        if (s.durationMs > 0) setDuration(s.durationMs / 1000);
        setIsPlaying(s.playing);
        if (s.finished) advanceRef.current(true);
      } catch {
        /* transient */
      }
    }, 250);
    return () => {
      alive = false;
      clearInterval(id);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [current?.path]);

  // Next is meaningful unless we're on the last track with no wrap (sequential,
  // repeat off); shuffle/repeat-all always have somewhere to go.
  // A detached cursor (index < 0, e.g. right after opening a playlist while a
  // track plays) still has somewhere to go — Next rolls into the queue's top.
  const canNext =
    playlist.length > 0 &&
    (index < 0 || repeat === "all" || shuffle || index < playlist.length - 1);

  // Header master-transport button — matches ndisc.smpl's MasterStrip
  // styling (h-8 square, surface fill, accent glyph) for suite consistency.
  const hdrBtn =
    "h-8 w-8 bg-surface text-accent hover:bg-accent/15 transition-colors " +
    "flex items-center justify-center shrink-0 disabled:opacity-40 disabled:hover:bg-surface";
  // Mode-toggle variant: same footprint, but tinted when active and muted
  // when off (it's a state indicator, not a one-shot action).
  // Bottom-bar overlay toggles: a smaller modeBtn.
  const ovBtn = (on: boolean) =>
    cn(
      "h-7 w-7 flex items-center justify-center shrink-0 transition-colors",
      on
        ? "bg-accent/20 text-accent hover:bg-accent/25"
        : "bg-surface text-muted hover:text-fg/80 hover:bg-accent/10",
    );
  const modeBtn = (on: boolean) =>
    cn(
      "h-8 w-8 flex items-center justify-center shrink-0 transition-colors",
      on
        ? "bg-accent/20 text-accent hover:bg-accent/25"
        : "bg-surface text-muted hover:text-fg/80 hover:bg-accent/10",
    );

  // The four panels, opened and closed from the header's buttons. A panel is
  // *open* (your choice, remembered) and *shown* (open, and the window has room
  // for it). When the window narrows, open panels drop out in priority order —
  // Playlist first, then Now playing, then Collection; Home stays — and come
  // back as it widens, so a narrow moment never rewrites your choices. The
  // panel you last opened jumps the queue, which turns a click on a panel that
  // doesn't fit into a swap. `min` is a width (CSS px) below which a panel is
  // not worth showing; `col` weights are whole numbers because a lone track
  // under 1fr would fill only that fraction of the row.
  const panels: {
    id: PanelId;
    title: string;
    open: boolean;
    setCollapsed: (v: boolean) => void;
    col: string;
    min: number;
  }[] = [
    // On a phone, Now playing is the pop-up.
    { id: "home", title: "Home", open: !homeCollapsed, setCollapsed: setHomeCollapsed, col: "minmax(0, 115fr)", min: 330 },
    { id: "collection", title: "Collection", open: !colCollapsed, setCollapsed: setColCollapsed, col: "minmax(0, 100fr)", min: 300 },
    { id: "playlist", title: "Playlist", open: !plCollapsed, setCollapsed: setPlCollapsed, col: "minmax(0, 100fr)", min: 280 },
    { id: "nowplaying", title: "Now playing", open: !PHONE && !npCollapsed, setCollapsed: setNpCollapsed, col: "minmax(280px, 78fr)", min: 290 },
  ];
  const shownIds = useMemo(() => {
    const byId = new Map(panels.map((p) => [p.id, p]));
    const order = [lastOpened, ...PANEL_PRIORITY.filter((id) => id !== lastOpened)].filter(
      (id): id is PanelId => !!id && !!byId.get(id)?.open,
    );
    // Main area: p-4 each side, gap-4 between panels.
    const room = mainWidth - 32;
    const shown = new Set<PanelId>();
    let used = 0;
    for (const id of order) {
      const need = byId.get(id)!.min + (shown.size ? 16 : 0);
      if (shown.size && used + need > room) continue;
      shown.add(id);
      used += need;
    }
    return shown;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mainWidth, lastOpened, homeCollapsed, colCollapsed, plCollapsed, npCollapsed]);
  const library = view !== "table" && !disco;
  const isShown = (id: PanelId) => library && shownIds.has(id);
  const shownPanels = panels.filter((p) => shownIds.has(p.id));
  // The last panel on screen can't be closed, so the screen is never empty.
  const onlyOnePanel = shownPanels.length === 1;
  const mainCols = disco ? "minmax(0, 1fr)" : shownPanels.map((p) => p.col).join(" ");
  // A click on a panel button: lit (shown) closes it; unlit opens it — or,
  // if it was open but squeezed out, brings it back in place of another.
  const togglePanel = (p: (typeof panels)[number]) => {
    if (isShown(p.id)) {
      if (!onlyOnePanel) p.setCollapsed(true);
      return;
    }
    setView("library");
    p.setCollapsed(false);
    setLastOpened(p.id);
  };
  const npShown = isShown("nowplaying");
  // Off screen, Now playing's parts float over the panels as pinned overlays.
  const stageFloating = PHONE
    ? playingOpen && !!current
    : library && !npShown && (ovCover || ovLyrics || ovSpectrum);
  const stageVisible = npShown || stageFloating;

  // Idle (nothing loaded — including at launch) runs the same gentle loop as a
  // playing mp4: in both cases there is no rodio signal to read, so the panel
  // idles rather than sitting dead. Paused holds the last frame.
  const spectrumMode: SpectrumMode = !current
    ? "idle"
    : !isPlaying || !stageVisible
      ? "hold"
      : currentIsPlayableVideo
        ? "idle"
        : "live";


  // In the header; on a phone at the bottom, under the thumb, and larger.
  const big = PHONE && "h-11 w-auto flex-1";
  const transport = (
    <div className={cn("inline-flex gap-1", PHONE ? "flex-1 max-w-md" : "shrink-0 min-[1100px]:justify-self-center")}>
      <button
        onClick={toggleShuffle}
        title={shuffle ? "Shuffle: on" : "Shuffle: off"}
        aria-label="Shuffle"
        aria-pressed={shuffle}
        className={cn(modeBtn(shuffle), big)}
      >
        <Shuffle size={14} />
      </button>
      <button
        onClick={prev}
        disabled={!current && !playlist.length}
        title="Previous"
        aria-label="Previous"
        className={cn(hdrBtn, big)}
      >
        <SkipBack size={15} fill="currentColor" />
      </button>
      <button
        onClick={toggle}
        disabled={!current && !playlist.length}
        title={isPlaying ? "Pause" : "Play"}
        aria-label={isPlaying ? "Pause" : "Play"}
        aria-pressed={isPlaying}
        className={cn(hdrBtn, big)}
      >
        {isPlaying ? (
          <Pause size={15} fill="currentColor" />
        ) : (
          <Play size={15} fill="currentColor" />
        )}
      </button>
      <button
        onClick={stop}
        disabled={!current}
        title="Stop"
        aria-label="Stop"
        className={cn(hdrBtn, big)}
      >
        <Square size={13} fill="currentColor" />
      </button>
      <button
        onClick={() => advanceRef.current(false)}
        disabled={!canNext}
        title="Next"
        aria-label="Next"
        className={cn(hdrBtn, big)}
      >
        <SkipForward size={15} fill="currentColor" />
      </button>
      <button
        onClick={cycleRepeat}
        title={
          repeat === "off"
            ? "Repeat: off"
            : repeat === "all"
              ? "Repeat: all"
              : "Repeat: one"
        }
        aria-label="Repeat"
        aria-pressed={repeat !== "off"}
        className={cn(modeBtn(repeat !== "off"), big)}
      >
        {repeat === "one" ? <Repeat1 size={14} /> : <Repeat size={14} />}
      </button>
    </div>
  );

  const albumCount = albums.length;

  return (
    <div className="h-full flex flex-col bg-bg text-fg">
      {/* Header — every control lives here (the bottom bar keeps only seek
          and volume). Left: theme glyph + version chip, the panel buttons
          (Home is three: one per cover size), search. Centre: transport.
          Right: the collections, scan + health, then the view switch.
          One row from 1100px (the opening size is 1104 with text at 125%),
          centred on the transport when there is room; narrower, it wraps. */}
      <header
        className="relative m-4 mb-0 shrink-0 rounded-lg bg-panel shadow-md px-4 py-3
                   flex flex-wrap items-center gap-x-3 min-[1280px]:gap-x-4 gap-y-2
                   min-[1100px]:grid min-[1100px]:grid-cols-[1fr_auto_1fr]
                   max-sm:m-2 max-sm:mb-0 max-sm:px-2 max-sm:py-2"
      >
        {/* No min-w-0: the group keeps its content width, so a narrow window
            wraps the transport onto a second row instead of overlapping it. */}
        <div className="flex items-center gap-2 min-[1280px]:gap-3 flex-1 max-sm:basis-full max-sm:flex-wrap">
          {/* Theme switch: [n], drawn in the theme's own colour. */}
          <button
            type="button"
            onClick={() =>
              setTheme((t) => (t === "fizx" ? "upleb" : t === "upleb" ? "mono" : "fizx"))
            }
            title={
              theme === "fizx"
                ? "Theme: fizx — click for upleb"
                : theme === "upleb"
                  ? "Theme: upleb — click for monochrome"
                  : "Theme: monochrome — click for fizx"
            }
            aria-label="Switch colour theme"
            className="h-8 shrink-0 px-1 font-mono text-lg font-bold leading-none text-accent
                       transition-opacity hover:opacity-70"
          >
            <span className="text-muted">[</span>n<span className="text-muted">]</span>
          </button>
          {appVersion && (
            <VersionChip
              version={appVersion}
              extra={
                <>
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate font-mono text-fg/80" title={musicRoot}>
                      {musicRoot.split(/[\\/]/).filter(Boolean).pop() ?? "…"}
                    </span>
                    {/* iOS lets nplay read its own folder only. */}
                    {!IOS && (
                      <button
                        type="button"
                        onClick={chooseRoot}
                        className="inline-flex items-center gap-1 shrink-0 hover:text-fg transition-colors"
                      >
                        <FolderOpen size={11} /> Music folder
                      </button>
                    )}
                  </div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="min-w-0">{carrying?.text ?? "Discography"}</span>
                    <button
                      type="button"
                      onClick={carryDiscography}
                      disabled={carrying?.busy}
                      title={PHONE ? "A file saved by nplay on your computer" : "One file with small covers, to load in nplay on a phone"}
                      className="inline-flex items-center gap-1 shrink-0 hover:text-fg transition-colors disabled:opacity-50"
                    >
                      <Smartphone size={11} /> {PHONE ? "Load from a file…" : "Save for a phone…"}
                    </button>
                  </div>
                  {dbPath && !PHONE && (
                    <p className="truncate" title={dbPath}>
                      db <span className="font-mono text-mauve">{dbPath}</span>
                    </p>
                  )}
                </>
              }
            />
          )}

          {/* Panel buttons: lit = on screen. Home is three buttons, one per
              cover size; the lit size closes Home, another switches to it. */}
          <div className="inline-flex gap-1 shrink-0" role="group" aria-label="Panels">
            {HOME_SIZES.map(({ v, label, icon }) => {
              const home = panels[0];
              const on = (disco || isShown("home")) && homeSize === v;
              const locked = on && (disco || onlyOnePanel);
              return (
                <button
                  key={v}
                  onClick={() => {
                    if (on) {
                      if (!disco) togglePanel(home);
                      return;
                    }
                    setHomeSize(v);
                    if (!disco && !isShown("home")) togglePanel(home);
                  }}
                  title={locked ? `Home — ${label.toLowerCase()} (the only panel open)` : `Home — ${label.toLowerCase()}`}
                  aria-label={`Home, ${label.toLowerCase()}`}
                  aria-pressed={on}
                  className={cn(modeBtn(on), locked && "cursor-default")}
                >
                  {icon}
                </button>
              );
            })}
            <span className="w-px h-8 bg-surface mx-0.5" aria-hidden="true" />
            {panels.slice(1).filter((p) => !PHONE || p.id !== "nowplaying").map((p) => {
              const Icon = PANEL_ICON[p.id];
              const on = isShown(p.id);
              const locked = on && onlyOnePanel;
              return (
                <button
                  key={p.id}
                  onClick={() => togglePanel(p)}
                  title={
                    locked
                      ? `${p.title} (the only panel open)`
                      : on
                        ? `Close ${p.title}`
                        : p.open && library
                          ? `${p.title} — no room; click to bring it in`
                          : `Open ${p.title}`
                  }
                  aria-label={p.title}
                  aria-pressed={on}
                  className={cn(modeBtn(on), locked && "cursor-default")}
                >
                  <Icon size={14} />
                </button>
              );
            })}
          </div>

          {offlineStop && (
            <span
              className="min-w-[6rem] truncate text-xs text-warn"
              title="Playback stopped: this collection's folder is not there (drive ejected, or the app may not read it). Reconnect it and press play."
            >
              {offlineStop} not found — stopped
            </span>
          )}

          {/* Library search: filters Home and the Collection. */}
          {(library || disco) && (
            <div className="relative flex-1 min-w-[5.5rem] max-w-[22rem] max-sm:max-w-none">
              <Search
                size={13}
                className="absolute left-2 top-1/2 -translate-y-1/2 text-fg/55 pointer-events-none"
              />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="Search…"
                aria-label="Search the collection"
                className="w-full min-w-0 h-8 pl-7 pr-2 bg-surface text-fg text-[12px] placeholder:text-muted focus:outline-none focus:ring-1 focus:ring-accent/40"
              />
            </div>
          )}
        </div>

        {!PHONE && transport}

        <div className="flex items-center gap-1 flex-1 min-[1100px]:min-w-0 justify-end max-sm:basis-full max-sm:flex-wrap">
          {/* Collections (lib/collections.ts), on their own between the transport
              and the right-hand buttons. */}
          {colButtons.length > 0 && (
            <div className="shrink-0 mr-auto pr-3 min-[1100px]:ml-auto max-sm:pr-0">
              <CollectionGrid buttons={colButtons} value={sourceFilter} onChange={setSourceFilter} />
            </div>
          )}
          {/* Only where ndisc lists something that isn't here to play. */}
          {!PHONE && library && elsewhere.length > 0 && (
            <button
              onClick={() => setShowElsewhere((v) => !v)}
              title={`${showElsewhere ? "Hide" : "Show"} the ${elsewhere.length.toLocaleString()} release${
                elsewhere.length === 1 ? "" : "s"
              } in ndisc with no music on this device`}
              aria-label="Releases not on this device"
              aria-pressed={showElsewhere}
              className={cn(hdrBtn, showElsewhere && "bg-accent/20 text-accent")}
            >
              <CircleDashed size={14} />
            </button>
          )}
          {scanning && (
            <span className="flex-1 min-w-0 max-w-[11rem] truncate text-right text-[11px] text-accent font-mono tabular-nums mr-1">
              {scanStatusText(progress)}
            </span>
          )}
          {!scanning && scanError && (
            <span
              className="flex-1 min-w-0 max-w-[11rem] truncate text-right text-[11px] text-warn font-mono mr-1"
              title={scanError}
            >
              {scanError}
            </span>
          )}
          <RefreshButton
            busy={scanning || updating}
            onScan={doScan}
            onNdisc={updateFromNdisc}
            title={
              scanning
                ? scanStatusText(progress) || "Scanning…"
                : updating
                  ? "Updating from ndisc…"
                  : `${scanError ? `${scanError}\n` : ""}Scan the library — ${albumCount} albums${stats ? ` · ${stats.tracks} tracks` : ""}${
                      lastScannedAt != null ? ` · scanned ${fmtAgo(lastScannedAt)}` : ""
                    }\nHold for a quick update from ndisc`
            }
            className={cn(
              hdrBtn,
              (scanning || updating) && "bg-surfaceHover",
              !scanning && scanError && "text-warn",
            )}
          />
          {/* Health: index vs disk, and what can't be played. Auburn only
              while something is unacknowledged. */}
          <button
            onClick={() => setHealthOpen(true)}
            title={`Library health — ${albumCount} albums${stats ? ` · ${stats.tracks} tracks` : ""}${
              stats && stats.unplayable > 0
                ? ` · ${stats.unplayable} unplayable${stats.unplayableUnacked === 0 ? " (acknowledged)" : ""}`
                : ""
            }`}
            aria-label="Library health"
            className={cn(
              hdrBtn,
              stats && stats.unplayableUnacked > 0 && "text-auburn",
            )}
          >
            <Activity size={14} />
          </button>
          <button
            onClick={() => setStarsOpen(true)}
            title="Starred tracks, from every mix"
            aria-label="Starred tracks"
            className={hdrBtn}
          >
            <Star size={14} />
          </button>
          <button
            onClick={() => setPhoneOpen(true)}
            title={PHONE ? "Sync with your computer" : phoneWaiting ? `Phone: ${phoneWaiting} to add` : "Phone: add and remove music"}
            aria-label={PHONE ? "Sync" : "Phone"}
            className={cn(hdrBtn, "relative")}
          >
            <Smartphone size={14} />
            {phoneWaiting > 0 && (
              <span className="absolute top-0 right-0.5 text-[9px] leading-tight text-fg/80">{phoneWaiting}</span>
            )}
          </button>
          <span className="w-px h-6 bg-surface shrink-0 mx-2 max-sm:mx-0" aria-hidden="true" />
          <div className="inline-flex gap-1">
            <ToolbarIconButton
              tone="digital"
              pressed={library}
              title={library ? "Player (current view)" : "Home — player"}
              onClick={() => setView("library")}
            >
              <Home size={14} />
            </ToolbarIconButton>
            {!PHONE ? (
              <ToolbarIconButton
                tone="digital"
                pressed={view === "table"}
                title="Track table"
                onClick={() => setView("table")}
              >
                <Table size={14} />
              </ToolbarIconButton>
            ) : elsewhere.length > 0 && (
              <ToolbarIconButton
                tone="digital"
                pressed={disco}
                title="Discography"
                onClick={() => setView("discography")}
              >
                <CircleDashed size={14} />
              </ToolbarIconButton>
            )}
          </div>
        </div>
        {/* Scan meter: a thin line along the header's bottom edge. */}
        {scanning && (
          <div className="absolute left-4 right-4 bottom-0">
            <ScanProgressBar progress={progress} active={scanning} />
          </div>
        )}
      </header>

      {/* Main — Collection · Playlist · Stage (art-or-video + Spectrum),
          or the flat sortable table view. */}
      {view === "table" ? (
        <div className="flex-1 min-h-0 p-4 max-sm:p-2">
          <TableView
            reloadKey={libVersion}
            albumIds={shownAlbumIds}
            currentTrackId={current?.id ?? null}
            onPlay={play}
            onAddToPlaylist={addToPlaylist}
          />
        </div>
      ) : (
      <div
        className="relative flex-1 min-h-0 grid gap-4 p-4 max-sm:p-2"
        style={{ gridTemplateColumns: mainCols }}
      >
        {/* Home — the whole library as covers, newest year first. Closed, it
            is hidden rather than unmounted, so it keeps its place. */}
        <Section
          title="Home"
          headless
          elastic
          className={cn("min-w-0", !isShown("home") && "hidden")}
        >
          {loadingAlbums ? (
            <div className="px-2 py-4 text-sm text-muted flex items-center gap-2">
              <Loader2 size={14} className="animate-spin" /> {loadPhase}
            </div>
          ) : (
            <HomeGrid
              albums={homeAlbums}
              none={PHONE ? "Open Sync to add music." : undefined}
              filter={filter}
              onPlay={play}
              onAddToPlaylist={addToPlaylist}
              currentAlbumId={current?.albumId ?? null}
              size={homeSize}
              phoneAdds={phoneAdds}
              onPhone={PHONE ? undefined : togglePhoneAdd}
            />
          )}
        </Section>

        {/* A phone's discography: every release ndisc lists, here or not. */}
        {disco && (
          <Section title="Discography" headless elastic className="min-w-0">
            <HomeGrid
              albums={shownAlbums}
              filter={filter}
              onPlay={play}
              onAddToPlaylist={addToPlaylist}
              currentAlbumId={current?.albumId ?? null}
              size={homeSize}
            />
          </Section>
        )}

        {/* Collection (with sort + filter) */}
        {isShown("collection") && (
          <Section title="Collection" headless elastic className="min-w-0">
            {/* sort + filter controls (the text search now lives in the
                header — see the left-zone Search input). */}
            {/* The label filter gives way first (it truncates); past that the
                row wraps, so a narrow four-panel Collection never clips a
                control off its right edge. */}
            <div className="flex flex-wrap items-center gap-2 shrink-0">
              <div className="inline-flex bg-surface/60 p-0.5 text-[11px] shrink-0">
                {(["artist", "album", "year"] as SortKey[]).map((k) => (
                  <button
                    key={k}
                    onClick={() => setSort(k)}
                    className={cn(
                      "px-2 py-0.5 capitalize transition-colors",
                      sort === k
                        ? "bg-accent/20 text-accent"
                        : "text-muted hover:text-fg/80",
                    )}
                  >
                    {k}
                  </button>
                ))}
              </div>
              <button
                onClick={() => setVideoOnly((v) => !v)}
                title="Show only albums with video"
                aria-pressed={videoOnly}
                className={cn(
                  "flex items-center gap-1 px-2 py-1 text-[11px] shrink-0 transition-colors",
                  videoOnly
                    ? "bg-accent/20 text-accent"
                    : "bg-surface/60 text-muted hover:text-fg/80",
                )}
              >
                <Film size={12} /> Video
              </button>
              {labels.length > 0 && (
                <div className="relative min-w-[5.5rem] flex-1 max-w-[9rem]">
                  {/* appearance-none drops WebKit's bright native chrome (the
                      sharp-contrast box) so the fill is ours; a dark bg-bg/40
                      lets it sit into the filter bar instead of standing off it.
                      Own chevron since the native one goes with appearance. */}
                  <select
                    value={labelFilter}
                    onChange={(e) => setLabelFilter(e.target.value)}
                    title="Filter the Collection by record label (from ndisc's catalogue)"
                    aria-label="Filter by label"
                    className={cn(
                      "appearance-none w-full pl-1.5 pr-6 py-1 text-[11px] truncate",
                      "focus:outline-none focus:ring-1 focus:ring-accent/40",
                      labelFilter
                        ? "bg-accent/20 text-accent"
                        : "bg-bg/40 text-muted hover:text-fg/80",
                    )}
                  >
                    <option value="">All labels</option>
                    {labels.map((l) => (
                      <option key={l.name} value={l.name}>
                        {l.name} ({l.albums})
                      </option>
                    ))}
                  </select>
                  <ChevronDown
                    size={12}
                    className="absolute right-1.5 top-1/2 -translate-y-1/2 pointer-events-none text-muted"
                  />
                </div>
              )}
              <button
                onClick={() => setRecentOnly((v) => !v)}
                title={`Show only albums released in ${recentSince()} or later (by year tag)`}
                aria-pressed={recentOnly}
                className={cn(
                  "flex items-center gap-1 px-2 py-1 text-[11px] shrink-0 transition-colors",
                  recentOnly
                    ? "bg-accent/20 text-accent"
                    : "bg-surface/60 text-muted hover:text-fg/80",
                )}
              >
                <CalendarClock size={12} /> Last year
              </button>
            </div>
            <div className="flex-1 min-h-0 overflow-y-auto pr-1 [scrollbar-gutter:stable]">
              {loadingAlbums ? (
                <div className="px-2 py-4 text-sm text-muted flex items-center gap-2">
                  <Loader2 size={14} className="animate-spin" /> {loadPhase}
                </div>
              ) : (
                <LibraryTree
                  albums={shownAlbums}
                  currentTrackId={current?.id ?? null}
                  onPlay={play}
                  onAddToPlaylist={addToPlaylist}
                  sort={sort}
                  filter={filter}
                  videoOnly={videoOnly}
                  labelFilter={labelFilter}
                  recentOnly={recentOnly}
                />
              )}
            </div>
          </Section>
        )}

        {/* Playlist */}
        {isShown("playlist") && (
          <Section title="Playlist" headless elastic className="min-w-0">
            <div className="flex-1 min-h-0 overflow-y-auto pr-1 [scrollbar-gutter:stable]">
              <Playlist
                tracks={playlist}
                albumById={albumById}
                currentTrackId={current?.id ?? null}
                onPlayAt={playPlaylistAt}
                onRemove={removeFromPlaylist}
                onClear={clearPlaylist}
                onLoad={loadPlaylistFile}
                onSave={savePlaylistFile}
                fileName={playlistFile && playlistName(playlistFile)}
                onRemoveUnavailable={removeUnavailableFromPlaylist}
                onRemoveDuplicates={removeDuplicatesFromPlaylist}
                onReorder={reorderPlaylist}
                onSort={sortPlaylist}
                sortKey={sortKey}
                onAdd={addToPlaylist}
              />
            </div>
          </Section>
        )}

        {/* Stage — album art or the live video, lyrics, the spectrum. Docked
            as the Now playing panel; off screen, the same element floats over
            the panels as a pinned card holding whichever parts are switched
            on in the bottom bar. Never unmounted: it holds the <video> that
            plays an mp4, and removing that would stop it. */}
        {PHONE && stageFloating && (
          <div className="absolute inset-0 z-20" aria-hidden onClick={() => setPlayingOpen(false)} />
        )}
        <div
          role={PHONE ? "dialog" : undefined}
          aria-label={PHONE ? "Now playing" : undefined}
          className={cn(
            "flex flex-col gap-3 min-h-0 min-w-0",
            stageFloating &&
              "absolute right-6 bottom-4 z-30 w-[21rem] max-h-[calc(100%-2rem)] overflow-y-auto " +
                "rounded-xl p-2 bg-bg/80 backdrop-blur shadow-2xl border border-surface/70",
            PHONE && stageFloating && "right-2 bottom-2 w-[26rem] max-w-[calc(100%-1rem)] max-h-[calc(100%-1rem)] bg-bg/95",
            !stageVisible && "hidden",
          )}
        >
          <Section
            title="Now playing"
            headless
            className={cn(!PHONE && stageFloating && !ovCover && "hidden")}
          >
            <NowPlaying
              track={current}
              album={currentAlbum}
              isPlayableVideo={currentIsPlayableVideo}
              mediaBase={mediaBaseUrl}
              volume={volume}
              elRef={videoElRef}
              bpm={bpm}
              compact={PHONE ? hasSheet : npShown && lyricsOpen}
              onAddLyrics={current && !current.isVideo && !hasSheet ? startLyricsEdit : undefined}
              onAddTracklist={
                current && !ndj && !sheetEdit && (!current.isVideo || duration >= LONG_VIDEO_S)
                  ? startNdjEdit
                  : undefined
              }
            />
          </Section>
          {/* Lyrics appear only for a track that has a sidecar file (or while
              one is being written). Docked, open lyrics halve the art and
              stand in for the spectrum; their header collapses them. Floating,
              they are their own card part, closed from the bottom bar. */}
          {hasSheet && (PHONE || !stageFloating || ovLyrics || sheetEdit) && (
            <Section
              title={
                ndj || ndjEdit
                  ? "Tracklist"
                  : lyrics
                    ? `Lyrics — ${lyrics.path.split(/[\\/]/).pop()}`
                    : "Lyrics"
              }
              icon={ndj || ndjEdit ? <ListOrdered size={15} /> : <MicVocal size={15} />}
              iconOnly
              elastic={stageFloating || lyricsOpen}
              className={
                stageFloating
                  ? "max-h-[24rem]"
                  : lyricsOpen
                    ? "flex-1 min-h-[10rem]"
                    : undefined
              }
              // Collapsing mid-edit would hide a draft; the editor has its
              // own Cancel.
              onTitleClick={
                sheetEdit || PHONE
                  ? undefined
                  : stageFloating
                    ? () => setOvLyrics(false)
                    : () => setLyricsCollapsed(!lyricsCollapsed)
              }
            >
              {ndjEdit ? (
                <LyricsEditor
                  key={`ndj:${ndjEdit.path}`}
                  noun="Tracklist"
                  placeholder={"One track per line, in the order played.\n\nTimes are optional:\n[04:12.00]artist - title"}
                  trackTitle={ndjEdit.title}
                  initial={ndjEdit.initial}
                  onSave={saveNdjEdit}
                  onCancel={() => setNdjEdit(null)}
                />
              ) : lyricsEdit ? (
                <LyricsEditor
                  key={lyricsEdit.path}
                  trackTitle={lyricsEdit.title}
                  initial={lyricsEdit.initial}
                  onSave={saveLyricsEdit}
                  onCancel={() => setLyricsEdit(null)}
                />
              ) : ndj ? (
                !stageFloating && !lyricsOpen ? (
                  <CurrentCue text={ndj.text} currentTime={currentTime} marks={cueMarkList} onStar={starCue} />
                ) : (
                  <Tracklist
                    key={`${ndj.track}:${ndjVersion}`}
                    text={ndj.text}
                    marks={cueMarkList}
                    onStar={starCue}
                    hints={mixShape?.hints ?? NO_HINTS}
                    laneSlot={laneSlot}
                    onMarking={setMarking}
                    currentTime={currentTime}
                    duration={duration}
                    getPosition={positionNow}
                    onSeek={seek}
                    onSave={(text) => saveNdj(ndj.track, text)}
                    onEdit={startNdjEdit}
                  />
                )
              ) : (
                (stageFloating || lyricsOpen) &&
                lyrics && (
                  <div className={cn(stageFloating && "flex-1 min-h-0 overflow-y-auto")}>
                    <Lyrics
                      text={lyrics.text}
                      currentTime={currentTime}
                      onSeek={seek}
                      onEdit={startLyricsEdit}
                    />
                  </div>
                )
              )}
            </Section>
          )}
          {/* Android plays the sound itself, so there is nothing to draw there. */}
          {!PHONE && (stageFloating ? ovSpectrum : !lyricsOpen) && (
            <Section
              title="Spectrum"
              headless
              elastic
              className={stageFloating ? "h-36 shrink-0" : "flex-1"}
            >
              <div className="flex-1 min-h-0">
                {/* Only animate while actually playing — gating on a loaded
                    track alone polled at 30fps even while paused. */}
                <Spectrum mode={spectrumMode} />
              </div>
            </Section>
          )}
        </div>
      </div>
      )}

      {/* Bottom bar: seek and volume; the track chip and the overlay
          toggles appear only while Now playing is off screen. */}
      <PlayerBar
        track={current}
        album={currentAlbum}
        currentTime={currentTime}
        duration={duration}
        volume={volume}
        marks={marks}
        shape={mixShape}
        marking={marking}
        laneRef={setLaneSlot}
        onSeek={seek}
        onVolume={changeVolume}
        showTitle={!PHONE && !npShown}
        right={
          PHONE ? (
            <div className="flex items-center justify-between gap-3 max-sm:basis-full sm:flex-1 pb-1">
              {transport}
              {current && (
                <button
                  onClick={() => setPlayingOpen((v) => !v)}
                  title="Now playing"
                  aria-label="Now playing"
                  aria-expanded={playingOpen}
                  className={cn(modeBtn(playingOpen), "h-11 w-12", !playingOpen && "text-accent")}
                >
                  <Music size={16} />
                </button>
              )}
            </div>
          ) : library && !npShown ? (
            <div className="inline-flex gap-1 shrink-0" role="group" aria-label="Overlays">
              <button
                onClick={() => setOvCover(!ovCover)}
                title={ovCover ? "Hide the cover" : currentIsPlayableVideo ? "Show the video" : "Show the cover"}
                aria-pressed={ovCover}
                className={ovBtn(ovCover)}
              >
                {currentIsPlayableVideo ? <Film size={13} /> : <ImageIcon size={13} />}
              </button>
              {hasSheet && (
                <button
                  onClick={() => setOvLyrics(!ovLyrics)}
                  title={`${ovLyrics ? "Hide" : "Show"} the ${ndj || ndjEdit ? "tracklist" : "lyrics"}`}
                  aria-pressed={ovLyrics}
                  className={ovBtn(ovLyrics)}
                >
                  {ndj || ndjEdit ? <ListOrdered size={13} /> : <MicVocal size={13} />}
                </button>
              )}
              <button
                onClick={() => setOvSpectrum(!ovSpectrum)}
                title={ovSpectrum ? "Hide the spectrum" : "Show the spectrum"}
                aria-pressed={ovSpectrum}
                className={ovBtn(ovSpectrum)}
              >
                <AudioLines size={13} />
              </button>
              {stageFloating && (
                <button
                  onClick={() => {
                    setOvCover(false);
                    setOvLyrics(false);
                    setOvSpectrum(false);
                  }}
                  title="Close the overlays"
                  className={ovBtn(false)}
                >
                  <X size={13} />
                </button>
              )}
            </div>
          ) : null
        }
      />

      {phoneOpen && PHONE && <PhoneSync onClose={() => setPhoneOpen(false)} />}
      {phoneOpen && !PHONE && (
        <PhoneWindow
          albums={albums}
          add={phoneAdds}
          setAdd={setPhoneAdds}
          follow={phoneFollow}
          setFollow={setPhoneFollow}
          collections={collections}
          playlistFile={playlistFile}
          busy={listeningBusy}
          onLoaded={listeningLoaded}
          onClose={() => setPhoneOpen(false)}
        />
      )}
      {starsOpen && (
        <Stars
          onClose={() => setStarsOpen(false)}
          onChanged={() => setStarVersion((v) => v + 1)}
          onCarry={() => {
            setStarsOpen(false);
            setListeningOpen(true);
          }}
        />
      )}
      {phoneLists && (
        <PhonePlaylists
          saving={phoneLists === "save"}
          current={playlistFile && playlistName(playlistFile)}
          onOpen={(path) => {
            setPhoneLists(null);
            void openPlaylistFile(path);
          }}
          onSave={savePhonePlaylist}
          onClose={() => setPhoneLists(null)}
        />
      )}
      {listeningOpen && (
        <Listening
          busy={listeningBusy}
          playlistDir={playlistDir}
          onClose={() => setListeningOpen(false)}
          onLoaded={listeningLoaded}
        />
      )}
      <Health
        open={healthOpen}
        onClose={() => setHealthOpen(false)}
        onRescan={doScan}
        scanning={scanning}
        onAcknowledged={() => {
          libraryStats()
            .then(setStats)
            .catch(() => {});
        }}
      />
    </div>
  );
}
