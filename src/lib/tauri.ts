// Typed wrappers around the Rust commands in src-tauri/src/lib.rs, plus
// the asset-protocol URL helper used to feed local files to <audio>/<img>.

import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { revealItemInDir } from "@tauri-apps/plugin-opener";

export interface Album {
  id: number;
  /** Its folder. Stays the same when a scan gives it another id. */
  dir: string;
  artist: string;
  album: string;
  year: number | null;
  trackCount: number;
  hasVideo: boolean;
  coverPath: string | null;
  /** Record label, joined from ndisc's catalogue export by folder. Null when
   *  the album isn't in ndisc's catalogue or has no label there. */
  label: string | null;
  /** The library source it was scanned from: `music` for the main library, or
   *  a roots.json name such as `music_mixes`. */
  source: string;
  /** ndisc's cover mark for this album, from its cover-marks.json; null when
   *  ndisc hasn't catalogued the folder (or hasn't written the file yet). */
  mark: CoverMark | null;
  /** The ndisc collections holding it, as ids (see `libraryCollections`). */
  collections: number[];
  /** False for a release ndisc lists that has no music on this device: it can
   *  be looked at, not played or queued. Its id is negative. */
  here: boolean;
  /** Ids of the albums shown as part of this one: other copies, merged into it
   *  in ndisc. */
  copies: number[];
}

/** What ndisc draws on a release's cover: medium ring, source dot (colour or
 *  grey, faded when partial) and genre dots. Decided in ndisc; drawn here. */
export interface CoverMark {
  dir: string;
  physical: boolean;
  color: string | null;
  partial: boolean;
  have: string;
  source: string;
  genres: string[];
  /** One dot per source, in order (cover-marks.json version 2). Absent in a
   *  version-1 file, where `color`/`partial` are the only dot. */
  sources?: { name: string | null; color: string | null; partial: boolean }[];
}

/** A library folder nplay scans: the main library, then every other
 *  `type: "source"` root in the suite's roots.json. */
export interface LibrarySource {
  name: string;
  path: string;
  primary: boolean;
  exists: boolean;
}

export async function librarySources(): Promise<LibrarySource[]> {
  return invoke<LibrarySource[]>("library_sources");
}

/** One of ndisc's collections. */
export interface LibraryCollection {
  id: number;
  name: string;
  /** `#rrggbb` chosen in ndisc, or null. */
  color: string | null;
}

/** ndisc's collections in its own order, from its `catalogue.json`. Empty when
 *  ndisc isn't installed or is too old to share them. */
export async function libraryCollections(): Promise<LibraryCollection[]> {
  return invoke<LibraryCollection[]>("library_collections");
}

/** A label present in the library, with how many albums carry it. */
export interface LabelCount {
  name: string;
  albums: number;
}

/** Distinct labels in the library — powers the Collection label filter. */
export async function listLabels(): Promise<LabelCount[]> {
  return invoke<LabelCount[]>("list_labels");
}

/** Re-pull labels from ndisc's `catalogue.json` without a full rescan. Returns
 *  how many albums matched. Use after re-exporting the manifest from ndisc. */
export async function refreshCatalogue(): Promise<number> {
  return invoke<number>("refresh_catalogue");
}

export interface Track {
  id: number;
  albumId: number;
  path: string;
  title: string;
  trackNo: number | null;
  discNo: number | null;
  duration: number | null;
  codec: string | null;
  sampleRate: number | null;
  bitDepth: number | null;
  isVideo: boolean;
  /** False when the audio backend has no decoder for this format (APE/WMA/
   *  WavPack/TAK) — known at scan time from the extension. */
  playable: boolean;
  /** Its own artist, else its album's (the table view gives the album's). With
   *  the album, what finds it again where its path is another. */
  artist?: string | null;
  album?: string | null;
}

/** What a saved playlist says of a track. Only the path is always known. */
export interface TrackEntry {
  path: string;
  title: string;
  artist?: string | null;
  album?: string | null;
  trackNo?: number | null;
  discNo?: number | null;
  duration: number | null;
}

export interface LibraryStats {
  tracks: number;
  unplayable: number;
  /** Of those, how many are NOT yet acknowledged. Acknowledging silences the
   *  warning, so this is what the header nags about — the total stays available
   *  so the fact itself isn't lost. */
  unplayableUnacked: number;
  /** When the index was last rebuilt (unix seconds), or null if never. */
  lastScannedAt: number | null;
}

/** A track joined with its album — one flat row for the sortable table view. */
export interface FlatTrack extends Track {
  artist: string;
  album: string;
  year: number | null;
  /** Its album's library source. */
  source: string;
}

export interface ScanSummary {
  albums: number;
  tracks: number;
  videos: number;
  /** Sources scanned. */
  scanned: string[];
  /** Sources whose folder wasn't there: not scanned, their albums kept. */
  missing: string[];
}

export interface ScanProgress {
  phase: "walk" | "read" | "index" | "done" | string;
  done: number;
  total: number;
  /** Current file being read (read phase); empty otherwise. */
  path: string;
}

export function getConfig(): Promise<{ musicRoot: string }> {
  return invoke("get_config");
}

export function setMusicRoot(path: string): Promise<void> {
  return invoke("set_music_root", { path });
}

export function scanLibrary(): Promise<ScanSummary> {
  return invoke("scan_library");
}

export function listAlbums(): Promise<Album[]> {
  return invoke("list_albums");
}

/** The releases ndisc lists that have no music here (`here` false). */
export function listElsewhere(): Promise<Album[]> {
  return invoke("list_elsewhere");
}

export function listAlbumTracks(albumId: number): Promise<Track[]> {
  return invoke("list_album_tracks", { albumId });
}

/** The library track of each entry, by its path or else its names; null for one
 *  that isn't here. */
export function resolveTracks(entries: TrackEntry[]): Promise<(Track | null)[]> {
  return invoke("resolve_tracks", { entries });
}

/** Headline library counts (total tracks + how many can't be decoded). */
export function libraryStats(): Promise<LibraryStats> {
  return invoke("library_stats");
}

/** A file nplay cannot fully play. Both kinds are fixable, not disposable —
 *  see the Rust side. `undecodable_audio` = APE/WavPack/TAK/WMA (no decoder,
 *  the file is fine); `pictureless_video` = not mp4/m4v, so it plays audio-only. */
export interface ProblemFile {
  path: string;
  kind: "undecodable_audio" | "pictureless_video";
  codec: string;
  artist: string;
  album: string;
  title: string;
  acknowledged: boolean;
}

export interface LibraryHealth {
  lastScannedAt: number | null;
  /** Sources whose folder isn't there: not walked, and not reported stale. */
  missingSources: string[];
  indexedTracks: number;
  /** Media files on disk under the music root, right now. */
  onDisk: number;
  /** Indexed, but the file is gone from disk. */
  stale: string[];
  /** On disk, but not indexed — a rescan picks these up. */
  unindexed: string[];
  problems: ProblemFile[];
}

/** Walk the music root, diff it against the index, and list what can't be
 *  played. Read-only — touches nothing on disk, changes nothing in the DB. */
export function libraryHealth(): Promise<LibraryHealth> {
  return invoke("library_health");
}

/** Mark problem files seen-and-accepted (or un-mark). A note to self: it changes
 *  nothing about playback and nothing on disk. Keyed by path, so it survives the
 *  wipe-and-rebuild a scan does. */
export function acknowledgeFiles(
  paths: string[],
  acknowledged: boolean,
): Promise<void> {
  return invoke("acknowledge_files", { paths, acknowledged });
}

/** Every track in the library, flat (joined with album), for the table view. */
export function listAllTracks(): Promise<FlatTrack[]> {
  return invoke("list_all_tracks");
}

export function readTextFile(path: string): Promise<string> {
  return invoke("read_text_file", { path });
}

export function writeTextFile(path: string, contents: string): Promise<void> {
  return invoke("write_text_file", { path, contents });
}

export interface LyricsFile {
  /** The sidecar that was read (`<track>.lrc` or `.txt`). */
  path: string;
  text: string;
}

/** The lyrics sidecar beside a track, or null when it has none. */
export function trackLyrics(path: string): Promise<LyricsFile | null> {
  return invoke("track_lyrics", { path });
}

/** Write a track's lyrics beside it: rewrites the existing sidecar, or creates
 *  `<track>.lrc`. Resolves with the file written. */
export function saveTrackLyrics(path: string, text: string): Promise<string> {
  return invoke("save_track_lyrics", { path, text });
}

export function defaultPlaylistDir(): Promise<string> {
  return invoke("default_playlist_dir");
}

/** Absolute path of the SQLite library in use (shown in the footer). */
export function libraryDbPath(): Promise<string> {
  return invoke("library_db_path");
}

export interface TrackBpm {
  bpm: number;
  /** Who asserted it: "bars" (nsmpl's bar count on a cut loop) or "tap". */
  source: string;
}

/** A track's hand-set BPM from the suite store, or null. nplay detects none. */
export function trackBpm(id: number): Promise<TrackBpm | null> {
  return invoke("track_bpm", { id });
}

/** The `.ndj` tracklist beside a mix, or null when it has none. */
export function trackNdj(path: string): Promise<string | null> {
  return invoke("track_ndj", { path });
}

export function saveTrackNdj(path: string, text: string): Promise<void> {
  return invoke("save_track_ndj", { path, text });
}

/** A release in the library that holds a tracklist's track. */
export interface Owned {
  artist: string;
  album: string;
  /** From ndisc's catalogue, where it has them. */
  label: string | null;
  catalog: string | null;
}

/** One line of a mix's tracklist. `artist` is empty when the line has none. */
export interface CueLine {
  artist: string;
  title: string;
}

/** A mix by its file, and by the names its tracklist gives it, if any. */
export interface Mix {
  path: string;
  artist: string | null;
  title: string | null;
}

/** What the user has to do with a track of a mix: the releases in the library
 *  that hold it (exact matches only), and whether they starred it. */
export interface CueMark {
  owned: Owned[];
  starred: boolean;
}

export function cueMarks(mix: Mix, lines: CueLine[]): Promise<CueMark[]> {
  return invoke("cue_marks", { mix, lines });
}

/** Star line `index`. A star means "of interest", in the library or not. */
export function setCueStar(mix: Mix, lines: CueLine[], index: number, on: boolean): Promise<void> {
  return invoke("set_cue_star", { mix, lines, index, on });
}

/** A starred track, and the mix it was starred in. */
export interface StarredTrack {
  id: number;
  artist: string;
  title: string;
  mix: Mix;
  /** False for an unknown track ("ID - ID"): its star belongs to one line. */
  named: boolean;
  owned: Owned[];
}

export function listStars(): Promise<StarredTrack[]> {
  return invoke("list_stars");
}

export function setStar(id: number, on: boolean): Promise<void> {
  return invoke("set_star", { id, on });
}

/** A playlist chosen to travel: its file as it is, and what is in it. */
export interface ChosenPlaylist {
  path: string;
  text: string;
  entries: TrackEntry[];
}

export interface ListeningItem {
  key: string;
  name: string;
  what: "same" | "older" | "new" | "updated" | "merged" | "waiting" | "otherEdit" | "ask" | "beside" | "failed";
  why: "noBase" | "sameTrack" | "lines" | "order" | null;
  /** Tracks with a time, and all tracks: here, and in the file. */
  mine: [number, number] | null;
  theirs: [number, number] | null;
  error: string | null;
}

export interface ListeningOutcome {
  savedAt: number;
  stars: { added: string[]; removed: string[] };
  tracklists: ListeningItem[];
  playlists: ListeningItem[];
  playlistPaths: string[];
}

export interface ListeningSaved {
  stars: number;
  starsLeft: number;
  tracklists: number;
  playlists: number;
}

export function saveListening(path: string, playlists: ChosenPlaylist[]): Promise<ListeningSaved> {
  return invoke("save_listening", { path, playlists });
}

/** Merge such a file in; with `preview`, only say what that would do. */
export function loadListening(
  path: string,
  playlists: ChosenPlaylist[],
  choices: Record<string, string>,
  preview: boolean,
): Promise<ListeningOutcome> {
  return invoke("load_listening", { path, playlists, choices, preview });
}

export function deviceName(): Promise<string> {
  return invoke("device_name");
}

/** Stars on unknown tracks of this mix whose line can't be told any more. */
export function unplacedStars(mix: Mix, lines: CueLine[]): Promise<number[]> {
  return invoke("unplaced_stars", { mix, lines });
}

/** The sound of a mix over its length, for the progress bar. */
export interface SoundShape {
  /** Seconds from one step to the next. */
  step: number;
  /** Bass, middle and treble for each step in turn, 0 to 255. */
  bands: number[];
  /** Where the sound changes, in seconds, the biggest change first. */
  hints: number[];
}

/** Takes seconds the first time for a long mix; kept after that. */
export function soundShape(path: string): Promise<SoundShape> {
  return invoke("sound_shape", { path });
}

/** Open the OS file manager with the given file selected. */
export function revealInFileManager(path: string): Promise<void> {
  return revealItemInDir(path);
}

export function onScanProgress(
  cb: (p: ScanProgress) => void,
): Promise<UnlistenFn> {
  return listen<ScanProgress>("scan-progress", (e) => cb(e.payload));
}

/** asset:// URL for a local file path — used for <img> covers. */
export function fileSrc(path: string): string {
  return convertFileSrc(path);
}

/** Base URL of the Rust loopback media server (`http://127.0.0.1:<port>`). */
export function mediaBase(): Promise<string> {
  return invoke("media_base");
}

/** Loopback-server URL for a local media file — used by the <video> element,
 *  since WebKit2GTK can't play local media over the asset protocol. */
export function videoSrc(base: string, path: string): string {
  return `${base}/media?path=${encodeURIComponent(path)}`;
}

// --- native audio playback (Rust rodio backend) ---------------------------
// WebKit2GTK can't play local media here, so playback is driven over IPC and
// the frontend polls audioStatus() for position / finished.

export interface AudioStatus {
  positionMs: number;
  durationMs: number;
  playing: boolean;
  /** True once (consumed on read) when the track reached its natural end. */
  finished: boolean;
  /** True once (consumed on read) when a load failed — frontend skips it. */
  error: boolean;
  /** With `error`: the collection the failed file is in, when that collection
   *  is no longer there (drive ejected or unreadable). Stop, don't skip. */
  offlineSource: string | null;
  /** On a phone: which play order the player has, and where it is in it. */
  gen?: number;
  row?: number;
}

/** Set before the window opens (moved.rs): an iPad calls itself a Mac. */
export const IOS = "nplayOnIos" in window;

/** On a phone its own player plays (Player.kt), and goes on by itself. */
export const PHONE = IOS || /Android/.test(navigator.userAgent);

const player = <T>(what: string, args?: Record<string, unknown>) => invoke<T>(`plugin:player|${what}`, args);

export interface PhoneQueue {
  /** Always higher than the last. */
  gen: number;
  /** In the order to play; `row` is the place in the playlist. */
  items: { row: number; path: string; title: string; artist: string; album: string; cover: string | null }[];
  at: number;
  repeat: string;
  /** Start the track at `at`, or only take the new order. */
  play: boolean;
}

export function phoneLoad(queue: PhoneQueue): Promise<void> {
  return player("load", { ...queue });
}

export interface DiscographyCounts {
  releases: number;
  covers: number;
}

/** The discography with small covers, in one file for a phone. */
export function saveDiscography(path: string): Promise<DiscographyCounts> {
  return invoke("save_discography", { path });
}

/** On a phone a picked file has no path: nplay's own copy of it. The next one
 *  picked replaces that copy. */
export async function readable(picked: string): Promise<string> {
  return PHONE ? (await player<{ path: string }>("fetch", { uri: picked })).path : picked;
}

/** Write a file where the person chose, which on a phone is no path either.
 *  Gives its name. */
export async function writeTo(dest: string, write: (path: string) => Promise<void>): Promise<string> {
  if (!PHONE) {
    await write(dest);
    return dest.split(/[\\/]/).pop() ?? dest;
  }
  const { path } = await player<{ path: string }>("outgoing");
  await write(path);
  return (await player<{ name: string }>("deliver", { uri: dest })).name;
}

/** The same on iOS, which takes a finished file and asks where to put it. Null if
 *  the person left without saving. */
export async function writeThenPlace(name: string, write: (path: string) => Promise<void>): Promise<string | null> {
  await write((await player<{ path: string }>("outgoing", { name })).path);
  return (await player<{ name: string | null }>("deliver")).name;
}

/** Whether a phone on a cable can be reached: Linux opens one as a folder.
 *  (Android calls itself Linux too.) Over Wi-Fi any computer can. */
export const CABLE = !PHONE && /Linux/.test(navigator.userAgent);

/** A playlist or collection whose music is kept on the phone. */
export interface PhoneFollow {
  kind: "playlist" | "collection";
  /** The playlist's file, or ndisc's number for the collection. */
  id: string;
  name: string;
}

export interface PhoneAsk {
  /** An album's folder, or a track's file. */
  add: string[];
  /** Albums on the phone to take off, by their folder there. */
  remove: string[];
  /** All that are followed from now on. A playlist with what it holds, or null
   *  if its file can't be read. */
  follows: (PhoneFollow & { entries?: TrackEntry[] | null })[];
}

export interface PhoneSum {
  tracks: number;
  bytes: number;
}

/** A device at the other end of the Wi-Fi. */
export interface Paired {
  key: string;
  name: string;
}

export interface PhoneLook {
  /** "closed": plugged in, but sharing no files. */
  cable: "none" | "closed" | "open";
  /** The phone's name, if it is there over Wi-Fi. */
  over: string | null;
  /** Those paired with this computer. */
  phones: Paired[];
  free: number | null;
  albums: {
    rel: string;
    tracks: number;
    bytes: number;
    ours: boolean;
    missing: number;
    /** Put there by hand, not only followed. */
    picked: boolean;
    wantedBy: string[];
    /** Tracks that will go. */
    going: number;
  }[];
  wanted: { dir: string; rel: string; bytes: number; what: "add" | "there" | "stays" | "yours" | "gone" }[];
  follows: (PhoneFollow & { lost: boolean; tracks: number; missing: number; add: PhoneSum; remove: PhoneSum })[];
  add: PhoneSum;
  remove: PhoneSum;
  /** Sync has something to do. */
  changes: boolean;
}

/** Read the phone afresh. Gives what is followed there. */
export function phoneFollows(): Promise<PhoneFollow[]> {
  return invoke("phone_follows");
}

/** What is on the phone as last read, and what Sync would do. */
export function phoneLook(ask: PhoneAsk): Promise<PhoneLook> {
  return invoke("phone_look", { ask });
}

/** `added` and `removed` are tracks. */
export function phoneSync(
  ask: PhoneAsk,
): Promise<{ added: number; removed: number; kept: number; stopped: boolean }> {
  return invoke("phone_sync", { ask });
}

export function phoneStop(): Promise<void> {
  return invoke("phone_stop");
}

/** Pair with the phone that shows this code. `address` if it wasn't found. */
export function wifiPair(code: string, address: string): Promise<void> {
  return invoke("wifi_pair", { code, address: address || null });
}

export function wifiForget(key: string): Promise<void> {
  return invoke("wifi_forget", { key });
}

export interface WifiWaiting {
  /** For a computer that isn't paired yet. */
  code: string;
  addresses: string[];
  computers: Paired[];
  /** The keys of those connected now. */
  connected: string[];
}

/** On a phone: wait for a computer, until `wifiClose`. Asked again, it tells how
 *  things are. */
export async function wifiWait(): Promise<WifiWaiting> {
  const { path, name } = await player<{ path: string; name: string }>("shared");
  return invoke("wifi_wait", { dir: path, name });
}

export function wifiClose(): Promise<void> {
  return invoke("wifi_close");
}

/** On a phone: keep the screen on. */
export function awake(on: boolean): Promise<void> {
  return player("awake", { on });
}

/** nplay's folder on this phone that a computer reaches. */
export async function sharedFolder(): Promise<string> {
  return (await player<{ path: string }>("shared")).path;
}

/** On a phone: leave its listening there for the computer. */
export function shareLeave(dir: string, playlists: ChosenPlaylist[]): Promise<void> {
  return invoke("share_leave", { dir, playlists });
}

/** On a phone: take in what the computer left there. Null if nothing. */
export function shareTake(
  dir: string,
  playlists: ChosenPlaylist[],
): Promise<{ listening: ListeningOutcome | null; discography: boolean; scan: boolean; error: string | null } | null> {
  return invoke("share_take", { dir, playlists });
}

export interface ShareLook {
  /** False until nplay has been opened on the phone. */
  ready: boolean;
  /** The phone's listening, to load. */
  path: string | null;
  listening: ListeningOutcome | null;
  /** This computer's listening has something the phone lacks. */
  send: boolean;
  discography: "none" | "same" | "waiting" | "send" | "newer" | "other";
  error: string | null;
}

/** What Sync would carry besides the music. */
export function shareLook(playlists: ChosenPlaylist[]): Promise<ShareLook> {
  return invoke("share_look", { playlists });
}

export function shareSend(playlists: ChosenPlaylist[]): Promise<boolean> {
  return invoke("share_send", { playlists });
}

/** False if it was stopped. */
export function shareSendDiscography(): Promise<boolean> {
  return invoke("share_send_discography");
}

/** Have nplay on the phone scan its music when it is next open. */
export function shareAskForScan(): Promise<void> {
  return invoke("share_ask_for_scan");
}

/** The playlists a phone keeps in nplay's own folder. */
export function ownPlaylists(): Promise<string[]> {
  return invoke("own_playlists");
}

/** Save one there by name. Gives its path. */
export function keepPlaylist(name: string, text: string): Promise<string> {
  return invoke("keep_playlist", { name, text });
}

/** Take such a file. */
export function loadDiscography(path: string): Promise<DiscographyCounts> {
  return invoke("load_discography", { path });
}

export function audioPlay(path: string): Promise<void> {
  return PHONE ? player("restart") : invoke("audio_play", { path });
}
export function audioPause(): Promise<void> {
  return PHONE ? player("pause") : invoke("audio_pause");
}
export function audioResume(): Promise<void> {
  return PHONE ? player("resume") : invoke("audio_resume");
}
export function audioStop(): Promise<void> {
  return PHONE ? player("stop") : invoke("audio_stop");
}
export function audioSeek(seconds: number): Promise<void> {
  return PHONE ? player("seek", { seconds }) : invoke("audio_seek", { seconds });
}
export function audioSetVolume(volume: number): Promise<void> {
  // A phone has its own volume buttons.
  return PHONE ? Promise.resolve() : invoke("audio_set_volume", { volume });
}
export function audioStatus(): Promise<AudioStatus> {
  return PHONE ? player("status") : invoke("audio_status");
}

/** The playback position alone, in ms, read when asked. */
export function audioPosition(): Promise<number> {
  return PHONE ? player<AudioStatus>("status").then((s) => s.positionMs) : invoke("audio_position");
}

/** Latest spectrum bar magnitudes (0..1), recomputed in Rust ~30×/s. The
 *  Now-playing visualizer polls this on a rAF loop. */
export function audioSpectrum(): Promise<number[]> {
  return invoke("audio_spectrum");
}
