// Tauri commands for nplay — a local music/video player for the ndisc
// suite. See https://tauri.app/develop/calling-rust/
//
// The library is indexed into a small SQLite cache (albums + tracks).
// Tags and embedded cover art are read with `lofty` (same crate ndisc
// uses); the walk + parallel tag read mirror ndisc.tree's scanner.
// Playback itself is done webview-side via HTMLMediaElement over the
// asset protocol — no Rust playback command is needed.

// External tools (ffmpeg/ffprobe) are resolved to an absolute path
// before spawning — see tools.rs for why PATH alone is not enough.
mod carry;
mod copies;
mod file_decoder;
mod listening;
#[cfg(any(test, target_os = "ios"))]
mod moved;
mod merge;
mod owned;
mod phone;
mod place;
mod relink;
mod shape;
mod share;
mod stars;
mod store;
mod tools;
mod wifi;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use lofty::config::{ParseOptions, ParsingMode};
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::ItemKey;
use unicode_normalization::UnicodeNormalization;
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use store::Store;
use tauri::{AppHandle, Emitter, Manager, State};
use walkdir::WalkDir;

// Audio + video extensions — the same sets the rest of the suite
// recognises (ndisc.tree), so "what counts as media" stays consistent.
const AUDIO_EXTS: &[&str] = &[
    "flac", "mp3", "m4a", "aac", "ogg", "oga", "opus", "wav", "aiff", "aif",
    "ape", "wv", "tak", "alac", "mp2", "wma",
];
const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "mov", "webm", "m4v", "avi", "wmv", "flv", "mpg", "mpeg", "ogv",
];

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];

// Alternate art — never a front cover, even when nothing better exists.
// Vetoed outright rather than merely ranked low, so a folder holding only a
// `back.jpg` yields no cover and we fall through to the embedded picture.
const COVER_NEG: &[&str] = &[
    "back", "tray", "inlay", "inside", "booklet", "spine", "label", "obi", "disc",
];

#[cfg(not(mobile))]
const DEFAULT_MUSIC_ROOT: &str = "/data/music";
#[cfg(target_os = "android")]
const DEFAULT_MUSIC_ROOT: &str = "/storage/emulated/0/Music";

/// The folder iOS gives nplay. All it may use is in there, and its path can
/// change with an update (moved.rs).
#[cfg(target_os = "ios")]
fn ios_folder() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// Where the suite's own folders are: the home folder, and on a phone a folder of
/// nplay's. (On Android HOME is set to that at the start. On iOS the system's
/// own folders are found by HOME, so it is left alone.)
fn home() -> Result<PathBuf, String> {
    #[cfg(target_os = "ios")]
    return Ok(ios_folder().join("Library/Application Support/uk.fizx.nplay"));
    #[cfg(not(target_os = "ios"))]
    std::env::var("HOME").map(PathBuf::from).map_err(|e| format!("HOME: {e}"))
}

fn has_ext(p: &Path, set: &[&str]) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            set.iter().any(|&x| x == lower)
        })
        .unwrap_or(false)
}

fn is_audio(p: &Path) -> bool {
    has_ext(p, AUDIO_EXTS)
}
fn is_video(p: &Path) -> bool {
    has_ext(p, VIDEO_EXTS)
}
fn is_media(p: &Path) -> bool {
    is_audio(p) || is_video(p)
}

// Audio formats the rodio/symphonia backend has no decoder for, so we know at
// scan time they can't play (no probing needed — the extension is enough).
// Monkey's Audio, WavPack, TAK, Windows Media. Everything else in AUDIO_EXTS
// decodes via `symphonia-all`; the rare corrupt-but-valid file is still caught
// by the play-time error skip. Video is always "playable" (mp4 shows picture,
// other containers play audio via the ffmpeg path).
const UNDECODABLE_AUDIO_EXTS: &[&str] = &["ape", "wv", "tak", "wma"];

fn is_playable(p: &Path) -> bool {
    !has_ext(p, UNDECODABLE_AUDIO_EXTS)
}

// ---- app data dir / config / db -------------------------------------------

fn app_data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app_data_dir: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Where the suite's apps hand each other state (ndisc's `published.json`,
/// this app's `bpm.json`). Not per-app data: deliberately outside every app's
/// own data dir, because the whole point is that the others can read it.
/// Same literal path as ndisc's `suite_shared_dir()`.
fn suite_shared_dir() -> Result<PathBuf, String> {
    // Deliberately OUTSIDE each app's private data dir — the whole point is that
    // the other suite apps can read it, so every app must resolve this the same
    // way. Linux is unchanged (existing installs depend on the path); macOS gets
    // the same location because nothing there uses it yet, so there is nothing
    // to migrate and consistency beats platform idiom. Windows uses LOCALAPPDATA
    // rather than APPDATA on purpose: everything here is MACHINE-specific
    // (roots.json points at local library paths), so it must not roam.
    #[cfg(windows)]
    {
        let base =
            std::env::var("LOCALAPPDATA").map_err(|e| format!("LOCALAPPDATA: {e}"))?;
        Ok(PathBuf::from(base).join("ndisc-suite"))
    }
    #[cfg(not(windows))]
    {
        Ok(home()?.join(".local/share/ndisc-suite"))
    }
}

// Debug builds (`tauri dev`) use a separate db + config so development
// never clobbers the installed-app library. Matches the suite pattern.
fn db_path(app: &AppHandle) -> Result<PathBuf, String> {
    let name = if cfg!(debug_assertions) {
        "library-dev.db"
    } else {
        "library.db"
    };
    Ok(app_data_dir(app)?.join(name))
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let name = if cfg!(debug_assertions) {
        "config.dev.json"
    } else {
        "config.json"
    };
    Ok(app_data_dir(app)?.join(name))
}

fn covers_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("app_cache_dir: {e}"))?
        .join("covers");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS albums (
  id          INTEGER PRIMARY KEY,
  artist      TEXT NOT NULL,
  album       TEXT NOT NULL,
  year        INTEGER,
  dir         TEXT NOT NULL UNIQUE,
  cover_path  TEXT,
  track_count INTEGER NOT NULL DEFAULT 0,
  has_video   INTEGER NOT NULL DEFAULT 0,
  merged_into INTEGER
);
CREATE TABLE IF NOT EXISTS tracks (
  id          INTEGER PRIMARY KEY,
  album_id    INTEGER NOT NULL,
  path        TEXT NOT NULL UNIQUE,
  title       TEXT NOT NULL,
  artist      TEXT,
  track_no    INTEGER,
  disc_no     INTEGER,
  duration    REAL,
  codec       TEXT,
  sample_rate INTEGER,
  bit_depth   INTEGER,
  is_video    INTEGER NOT NULL DEFAULT 0,
  playable    INTEGER NOT NULL DEFAULT 1,
  spare       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_tracks_album ON tracks(album_id);
CREATE INDEX IF NOT EXISTS idx_albums_artist ON albums(artist);

-- Key/value store for facts about the index itself (e.g. when it was last
-- rebuilt). Deliberately NOT wiped by a scan: albums/tracks are derived from
-- disk and get wiped-and-rebuilt, but this describes the derivation.
CREATE TABLE IF NOT EXISTS meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

-- Files the user has seen, understood, and chosen to live with — an APE rip
-- that will never decode, a .avi that will never show picture. Keyed by PATH,
-- not track id: ids are reassigned on every wipe-and-rebuild, so an id-keyed
-- acknowledgement would silently detach at the next scan. Survives scans by
-- design; that is the entire point of acknowledging something.
CREATE TABLE IF NOT EXISTS acknowledged (
  path      TEXT PRIMARY KEY,
  acked_at  INTEGER NOT NULL DEFAULT (strftime('%s','now'))
);

-- Stars as nplay kept them at first. Only read now, and never changed: stars.rs
-- copies them to `stars`, and this stays as the copy from before.
CREATE TABLE IF NOT EXISTS starred (
  key        TEXT PRIMARY KEY,
  artist     TEXT NOT NULL,
  title      TEXT NOT NULL,
  mix        TEXT NOT NULL,
  starred_at INTEGER NOT NULL DEFAULT (strftime('%s','now'))
);
";

/// Read a `meta` value, or None.
fn meta_get(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn meta_set(conn: &Connection, key: &str, value: &str) {
    let _ = conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    );
}

fn open(app: &AppHandle) -> Result<Connection, String> {
    let conn = Connection::open(db_path(app)?).map_err(|e| e.to_string())?;
    // Concurrency (see the scan's Tier-2 staging): WAL lets readers — the
    // playback queries a track change fires — proceed alongside the scan's
    // writer instead of blocking on its big rebuild transaction. NORMAL is the
    // safe durability pairing for WAL, and a busy_timeout turns a transient
    // lock into a short wait rather than an immediate SQLITE_BUSY error.
    // journal_mode=WAL is persisted in the DB file (idempotent to re-set);
    // synchronous and busy_timeout are per-connection, so set on every open.
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|e| e.to_string())?;
    conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    conn.execute_batch(stars::SCHEMA).map_err(|e| e.to_string())?;
    conn.execute_batch(listening::SCHEMA).map_err(|e| e.to_string())?;
    conn.execute_batch(place::SCHEMA).map_err(|e| e.to_string())?;
    // Migrate DBs created before `playable` existed (next scan repopulates it).
    let _ = conn.execute(
        "ALTER TABLE tracks ADD COLUMN playable INTEGER NOT NULL DEFAULT 1",
        [],
    );
    // The track's own artist, where the file names one: on a compilation or a
    // remix collection it is not the album's. NULL until the next scan.
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN artist TEXT", []);
    // Label / catalog are enrichment joined from ndisc's catalogue export, not
    // read from the files — only ~28% of them carry a label tag, where ndisc has
    // it for ~77% of the catalogue. Populated by apply_catalogue().
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN label TEXT", []);
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN catalog TEXT", []);
    // Which library source an album was scanned from (roots.json name, or
    // `music` for the main library). NULL on rows from before sources existed:
    // those are the main library's, and the next scan rewrites them.
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN source TEXT", []);
    // ndisc's cover mark for the album (JSON, from cover-marks.json): what the
    // Home grid draws over the cover. Joined by folder, like the label.
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN mark TEXT", []);
    // The ndisc collections holding the album: a JSON array of ids into the
    // list kept in meta (`collections`). Joined by folder, like the label.
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN collections TEXT", []);
    // The album this one is shown as part of, and a track left out there
    // because the album has it already (copies.rs). Set by each join.
    let _ = conn.execute("ALTER TABLE albums ADD COLUMN merged_into INTEGER", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN spare INTEGER NOT NULL DEFAULT 0", []);
    Ok(conn)
}

// ---- library sources (ndisc docs/library-roots-design-2026-12-08) ----------
//
// The main library is `musicRoot`, as it always was. Every other
// `type: "source"` folder in the suite's roots.json (such as `music_mixes`) is
// scanned into the same index, each album tagged with the source it came from,
// so the player shows one library with a source filter. A source folder that
// isn't there (an unmounted drive) is skipped, and its albums are kept as they
// were rather than dropped. With no roots.json, only `musicRoot` is scanned.

#[derive(Debug, Deserialize, Default)]
struct SuiteRootEntry {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    /// A folder that mirrors this source's tree with each release's cover in
    /// it (`<covers>/<Artist>/<Release>/cover.jpg`), for a library whose own
    /// folders hold no images, such as one managed by Music.app.
    #[serde(default)]
    covers: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct SuiteRootsManifest {
    #[serde(default)]
    roots: BTreeMap<String, SuiteRootEntry>,
}

/// Config counterpart of `suite_shared_dir`; resolves as ndisc, ntree and
/// nsmpl do.
fn suite_config_dir() -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let base =
            std::env::var("LOCALAPPDATA").map_err(|e| format!("LOCALAPPDATA: {e}"))?;
        Ok(PathBuf::from(base).join("ndisc-suite"))
    }
    #[cfg(not(windows))]
    {
        Ok(home()?.join(".config/ndisc-suite"))
    }
}

/// Tolerant: a missing or malformed file is "no extra sources", never an error.
fn load_suite_roots() -> SuiteRootsManifest {
    suite_config_dir()
        .ok()
        .and_then(|d| fs::read_to_string(d.join("roots.json")).ok())
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// One folder the scan walks.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySource {
    /// roots.json name; `music` for a main library roots.json doesn't name.
    pub name: String,
    pub path: String,
    /// The main library (`musicRoot`).
    pub primary: bool,
    pub exists: bool,
    /// The cover tree that mirrors it, from roots.json's `covers`.
    pub covers: Option<String>,
}

const MAIN_SOURCE: &str = "music";

/// The main library first, then every other source root. Pure apart from
/// `exists`. A root inside one already listed is skipped: the outer walk finds
/// it anyway, and a file must not be indexed twice.
fn library_sources_from(main_root: &str, m: &SuiteRootsManifest) -> Vec<LibrarySource> {
    let norm = |p: &str| PathBuf::from(p.trim().trim_end_matches(['/', '\\']));
    let main = norm(main_root);
    let first_path = |e: &SuiteRootEntry| {
        e.paths.iter().map(|p| p.trim()).find(|p| !p.is_empty()).map(str::to_owned)
    };
    let covers_of = |e: &SuiteRootEntry| {
        e.covers.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned)
    };
    let main_entry = m
        .roots
        .iter()
        .find(|(_, e)| e.kind.as_deref() == Some("source") && e.paths.iter().any(|x| norm(x) == main));
    let mut out = vec![LibrarySource {
        name: main_entry.map(|(n, _)| n.clone()).unwrap_or_else(|| MAIN_SOURCE.to_string()),
        path: main_root.trim().to_string(),
        primary: true,
        exists: false,
        covers: main_entry.and_then(|(_, e)| covers_of(e)),
    }];
    for (name, e) in &m.roots {
        if e.kind.as_deref() != Some("source") {
            continue;
        }
        let Some(path) = first_path(e) else { continue };
        let pp = norm(&path);
        if out.iter().any(|s| pp.starts_with(norm(&s.path)) || s.name == *name) {
            continue;
        }
        out.push(LibrarySource { name: name.clone(), path, primary: false, exists: false, covers: covers_of(e) });
    }
    for s in &mut out {
        s.exists = source_readable(Path::new(&s.path));
    }
    out
}

/// The album's cover from its source's cover tree: the same path under
/// `covers` as the album has under the source, picked the way a release
/// folder's own images are.
fn cover_from_tree(src: &LibrarySource, album_dir: &Path) -> Option<PathBuf> {
    let tree = src.covers.as_deref()?;
    let rel = album_dir.strip_prefix(Path::new(&src.path)).ok()?;
    if rel.as_os_str().is_empty() {
        return None;
    }
    let dir = Path::new(tree).join(rel);
    folder_cover(&dir).or_else(|| lone_image(&dir))
}

/// A source counts as there only if its folder can be listed. On macOS a
/// removable volume the app hasn't been allowed to read is a directory that
/// `read_dir` refuses, and the walk would then find nothing and wipe the
/// source's albums; treat it exactly like an unmounted drive instead.
fn source_readable(p: &Path) -> bool {
    p.is_dir() && fs::read_dir(p).is_ok()
}

/// Sources that walked to zero media files while the index still holds albums
/// for them. Those are not rebuilt: an empty mount point left behind by an
/// ejected drive, or a folder the OS let us open but not walk, looks exactly
/// like this, and rebuilding would delete the whole collection. A collection
/// that really is empty can be cleared by removing its roots.json entry. Music
/// from a computer does all go when the last of it is taken off there.
fn emptied_sources(found: &[(String, usize)], indexed: &HashMap<String, i64>) -> Vec<String> {
    found
        .iter()
        .filter(|(name, n)| *n == 0 && name != SYNCED && indexed.get(name).copied().unwrap_or(0) > 0)
        .map(|(name, _)| name.clone())
        .collect()
}

/// The main library's source name (what a NULL `albums.source` means).
fn main_source_name(app: &AppHandle) -> String {
    library_sources_for(app)
        .into_iter()
        .next()
        .map(|s| s.name)
        .unwrap_or_else(|| MAIN_SOURCE.to_string())
}

fn library_sources_for(app: &AppHandle) -> Vec<LibrarySource> {
    #[allow(unused_mut)]
    let mut all = library_sources_from(&read_music_root(app), &load_suite_roots());
    #[cfg(mobile)]
    all.extend(synced_source(&all));
    all
}

/// The music a computer put on this phone (store.rs).
pub const SYNCED: &str = "From the computer";

/// Made if it isn't there, so that "no music in it" can be told from "gone".
#[cfg(mobile)]
fn synced_source(others: &[LibrarySource]) -> Option<LibrarySource> {
    #[cfg(target_os = "android")]
    let storage = fs::canonicalize("/sdcard").ok()?;
    #[cfg(target_os = "ios")]
    let storage = home().ok()?;
    let dir = storage.join(store::MUSIC);
    fs::create_dir_all(&dir).ok()?;
    // Somebody may have picked a folder that holds it.
    let held = others.iter().any(|s| dir.starts_with(&s.path));
    (!held).then(|| LibrarySource {
        name: SYNCED.into(),
        path: dir.to_string_lossy().into_owned(),
        primary: false,
        exists: true,
        covers: None,
    })
}

/// The source a path lives under (deepest match, component-wise).
fn source_for_path<'a>(sources: &'a [LibrarySource], path: &str) -> Option<&'a LibrarySource> {
    let p = Path::new(path);
    sources
        .iter()
        .filter(|s| p.starts_with(Path::new(&s.path)))
        .max_by_key(|s| Path::new(&s.path).components().count())
}

#[tauri::command]
fn library_sources(app: AppHandle) -> Vec<LibrarySource> {
    library_sources_for(&app)
}

// ---- ndisc catalogue enrichment (read-only) --------------------------------
//
// `~/.local/share/ndisc-suite/catalogue.json`, exported by ndisc: the whole
// catalogue keyed by release folder. nplay joins it onto `albums.dir` to get
// label / catalog. Read-only — ndisc owns this data; we cache it on our own rows
// so the library filters by label offline, with no relay round-trip. (Sibling of
// published.json, which means something different: what ndisc has *published*.)

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CatalogueRelease {
    /// Its number in the discography the file is of.
    #[serde(default)]
    id: Option<i64>,
    /// The full path on the computer that wrote the file. Empty for a release
    /// with no folder.
    #[serde(default)]
    dir: String,
    /// The named library folder it is in and the path inside that (ndisc
    /// 0.27.0), which is what another device can go by. See place.rs.
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    relpath: Option<String>,
    #[serde(default)]
    artist: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    year: Option<i64>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    catalog: Option<String>,
    #[serde(default)]
    collections: Vec<i64>,
    /// Other copies merged into it in ndisc, still on disk (ndisc 0.29.0).
    #[serde(default)]
    merged_folders: Vec<CatalogueFolder>,
}

/// A folder, named as a release's own is.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CatalogueFolder {
    #[serde(default)]
    dir: String,
    #[serde(default)]
    root: Option<String>,
    #[serde(default)]
    relpath: Option<String>,
}

/// One of ndisc's collections.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct LibraryCollection {
    id: i64,
    name: String,
    /// `#rrggbb`. Absent when it has none, or from an older ndisc.
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CatalogueManifest {
    /// Absent from an older ndisc's file, which is read as no collections.
    #[serde(default)]
    collections: Vec<LibraryCollection>,
    #[serde(default)]
    releases: Vec<CatalogueRelease>,
    /// Releases ndisc has no folder for, such as a record never ripped.
    #[serde(default)]
    without_folder: Vec<CatalogueRelease>,
    /// The library folders of the computer that wrote it, name to path.
    #[serde(default)]
    roots: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LabelCount {
    name: String,
    albums: i64,
}

fn catalogue_path() -> Result<PathBuf, String> {
    Ok(suite_shared_dir()?.join("catalogue.json"))
}

/// A folder path as compared when the exact one isn't there: macOS can hand the
/// same accented name back composed or decomposed, and its disks ignore case, so
/// ndisc and nplay may hold two spellings of one folder.
fn loose_dir(dir: &str) -> String {
    dir.nfc().collect::<String>().to_lowercase()
}

/// For each of ndisc's folders, the `albums.dir` it means. An exact match always
/// wins. A loose one counts only when a single album fits and no other release
/// names that album exactly: on Linux two folders can differ by case alone.
fn match_dirs(conn: &Connection, wanted: &[&str]) -> Result<Vec<Option<String>>, String> {
    let mut stmt = conn.prepare("SELECT dir FROM albums").map_err(|e| e.to_string())?;
    let dirs = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .and_then(|rows| rows.collect::<Result<HashSet<_>, _>>())
        .map_err(|e| e.to_string())?;
    let named: HashSet<&str> = wanted.iter().copied().collect();
    // None = more than one album fits.
    let mut loose: HashMap<String, Option<&String>> = HashMap::new();
    for d in dirs.iter().filter(|d| !named.contains(d.as_str())) {
        loose
            .entry(loose_dir(d))
            .and_modify(|one| *one = None)
            .or_insert(Some(d));
    }
    Ok(wanted
        .iter()
        .map(|w| match dirs.get(*w) {
            Some(d) => Some(d.clone()),
            None => loose.get(&loose_dir(w)).copied().flatten().cloned(),
        })
        .collect())
}

/// Join ndisc's catalogue onto our albums by folder. Returns how many albums
/// matched. A missing manifest is not an error — the columns just stay null and
/// the label filter is simply empty.
fn apply_catalogue(conn: &Connection, sources: &[LibrarySource]) -> Result<usize, String> {
    let raw = match fs::read_to_string(catalogue_path()?) {
        Ok(s) => s,
        Err(_) => return Ok(0),
    };
    apply_catalogue_json(conn, &raw, sources)
}

/// The album each release is, by its full path and then by its place inside a
/// library folder. None where it isn't in this library.
fn locate(
    conn: &Connection,
    releases: &[&CatalogueRelease],
    roots: &BTreeMap<String, String>,
    sources: &[LibrarySource],
) -> Result<Vec<Option<String>>, String> {
    let wanted: Vec<&str> = releases.iter().map(|r| r.dir.as_str()).collect();
    let mut dirs = match_dirs(conn, &wanted)?;
    place::by_place(releases, &mut dirs, roots, sources, &album_dirs(conn)?);
    Ok(dirs)
}

fn album_dirs(conn: &Connection) -> Result<Vec<String>, String> {
    conn.prepare("SELECT dir FROM albums")
        .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| e.to_string())
}

fn apply_catalogue_json(
    conn: &Connection,
    raw: &str,
    sources: &[LibrarySource],
) -> Result<usize, String> {
    let manifest: CatalogueManifest =
        serde_json::from_str(raw).map_err(|e| format!("catalogue.json: {e}"))?;
    // ONE transaction for the whole join. Left unbatched, ~2.4k individual
    // UPDATEs each commit (and fsync) on their own, which costs seconds on every
    // library load; batched it is milliseconds.
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    // Collections are replaced whole, so an album taken out of one leaves it.
    tx.execute("UPDATE albums SET collections = NULL", [])
        .map_err(|e| e.to_string())?;
    let mut matched = 0usize;
    {
        let releases: Vec<&CatalogueRelease> = manifest.releases.iter().collect();
        let dirs = locate(&tx, &releases, &manifest.roots, sources)?;
        let copies = copies::locate(&tx, &releases, &dirs, &manifest.roots, sources, &album_dirs(&tx)?)?;
        copies::join(&tx, &copies).map_err(|e| e.to_string())?;
        let elsewhere: Vec<&CatalogueRelease> = releases
            .iter()
            .zip(&dirs)
            .filter(|(_, dir)| dir.is_none())
            .map(|(r, _)| *r)
            .chain(&manifest.without_folder)
            .collect();
        place::keep_elsewhere(&tx, &elsewhere, &manifest.roots, sources)
            .map_err(|e| e.to_string())?;
        let mut stmt = tx
            .prepare("UPDATE albums SET label = ?1, catalog = ?2, collections = ?3 WHERE dir = ?4")
            .map_err(|e| e.to_string())?;
        for (r, dir) in manifest.releases.iter().zip(dirs) {
            let Some(dir) = dir else { continue };
            let held = (!r.collections.is_empty())
                .then(|| serde_json::to_string(&r.collections).unwrap_or_default());
            matched += stmt
                .execute(params![r.label, r.catalog, held, dir])
                .map_err(|e| e.to_string())?;
        }
    }
    meta_set(
        &tx,
        "collections",
        &serde_json::to_string(&manifest.collections).map_err(|e| e.to_string())?,
    );
    tx.commit().map_err(|e| e.to_string())?;
    Ok(matched)
}

fn collections_from(conn: &Connection) -> Vec<LibraryCollection> {
    meta_get(conn, "collections")
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// ndisc's collections, in its order, as of the last catalogue join.
#[tauri::command]
fn library_collections(app: AppHandle) -> Result<Vec<LibraryCollection>, String> {
    Ok(collections_from(&open(&app)?))
}

#[derive(Deserialize)]
struct CoverMarksFile {
    #[serde(default)]
    releases: Vec<serde_json::Value>,
}

/// Join ndisc's `cover-marks.json` onto our albums by folder: each album gets
/// the mark ndisc draws on its cover (medium, source colour, partial, genres),
/// kept as ndisc wrote it. Every mark is replaced, so one ndisc no longer has
/// goes too. A missing file leaves the marks as they are.
///
/// The file names folders by their full path only, so the catalogue written
/// beside it says where each of them is on another device. Runs after the
/// catalogue join, which makes the list of releases that aren't here.
fn apply_cover_marks(conn: &Connection, sources: &[LibrarySource]) -> Result<usize, String> {
    let raw = match fs::read_to_string(suite_shared_dir()?.join("cover-marks.json")) {
        Ok(s) => s,
        Err(_) => return Ok(0),
    };
    let catalogue = fs::read_to_string(catalogue_path()?).ok();
    apply_cover_marks_json(conn, &raw, catalogue.as_deref(), sources)
}

fn apply_cover_marks_json(
    conn: &Connection,
    raw: &str,
    catalogue: Option<&str>,
    sources: &[LibrarySource],
) -> Result<usize, String> {
    let manifest: CatalogueManifest =
        catalogue.and_then(|c| serde_json::from_str(c).ok()).unwrap_or_default();
    let known: HashMap<&str, &CatalogueRelease> =
        manifest.releases.iter().map(|r| (r.dir.as_str(), r)).collect();
    let file: CoverMarksFile =
        serde_json::from_str(raw).map_err(|e| format!("cover-marks.json: {e}"))?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("UPDATE albums SET mark = NULL", [])
        .map_err(|e| e.to_string())?;
    let mut matched = 0usize;
    {
        let marks: Vec<(&serde_json::Value, &str)> = file
            .releases
            .iter()
            .filter_map(|m| Some((m, m.get("dir")?.as_str()?)))
            .collect();
        // A mark for a folder the catalogue doesn't have goes by its path alone.
        let bare: Vec<CatalogueRelease> = marks
            .iter()
            .map(|(_, dir)| CatalogueRelease { dir: dir.to_string(), ..Default::default() })
            .collect();
        let wanted: Vec<&CatalogueRelease> =
            marks.iter().zip(&bare).map(|((_, dir), b)| known.get(dir).copied().unwrap_or(b)).collect();
        let dirs = locate(&tx, &wanted, &manifest.roots, sources)?;
        let mut stmt = tx
            .prepare("UPDATE albums SET mark = ?1 WHERE dir = ?2")
            .map_err(|e| e.to_string())?;
        let mut away = tx
            .prepare("UPDATE elsewhere SET mark = ?1 WHERE dir = ?2")
            .map_err(|e| e.to_string())?;
        for ((m, written), dir) in marks.iter().zip(dirs) {
            let Some(dir) = dir else {
                away.execute(params![m.to_string(), written]).map_err(|e| e.to_string())?;
                continue;
            };
            matched += stmt
                .execute(params![m.to_string(), dir])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(matched)
}

/// Re-pull labels and cover marks from ndisc's exports without a full rescan —
/// use after ndisc has rewritten them.
#[tauri::command]
fn refresh_catalogue(app: AppHandle) -> Result<usize, String> {
    let conn = open(&app)?;
    let sources = library_sources_for(&app);
    let matched = apply_catalogue(&conn, &sources);
    let _ = apply_cover_marks(&conn, &sources);
    let _ = apply_small_covers(&app, &conn, &sources);
    matched
}

/// Where the covers that came with a discography are (carry.rs).
fn small_covers_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app_data_dir(app)?.join("small-covers"))
}

fn apply_small_covers(app: &AppHandle, conn: &Connection, sources: &[LibrarySource]) -> Result<(), String> {
    let small = small_covers_dir(app)?;
    if !small.is_dir() {
        return Ok(());
    }
    let raw = fs::read_to_string(catalogue_path()?).map_err(|e| e.to_string())?;
    carry::use_small_covers(conn, &raw, &small, sources)
}

/// Save the discography with small covers as one file, for a phone.
#[tauri::command]
async fn save_discography(app: AppHandle, path: String) -> Result<carry::Counts, String> {
    let sources = library_sources_for(&app);
    with_library(app, move |c| {
        apply_catalogue(c, &sources)?;
        apply_cover_marks(c, &sources)?;
        carry::save(c, &suite_shared_dir()?, &sources, Path::new(&path), carry::small_jpeg)
    })
    .await
}

/// Take such a file as this device's discography. On a phone only: on a
/// computer ndisc writes it, and this would replace ndisc's own.
#[tauri::command]
async fn load_discography(app: AppHandle, path: String) -> Result<carry::Counts, String> {
    if !cfg!(mobile) {
        return Err("on a computer the discography comes from ndisc".into());
    }
    let small = small_covers_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        // nplay's own copy of the picked file, and a large one.
        let _ = fs::remove_file(&path);
        carry::load(&raw, &suite_shared_dir()?, &small)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The releases ndisc lists that have no music in this library, as albums with
/// `here` false. They can be looked at, not played.
#[tauri::command]
fn list_elsewhere(app: AppHandle) -> Result<Vec<AlbumRow>, String> {
    place::list_elsewhere(&open(&app)?).map_err(|e| e.to_string())
}

/// Distinct labels present in the library, with album counts — powers the filter.
#[tauri::command]
fn list_labels(app: AppHandle) -> Result<Vec<LabelCount>, String> {
    let conn = open(&app)?;
    let mut stmt = conn
        .prepare(
            "SELECT label, COUNT(*) FROM albums
              WHERE label IS NOT NULL AND TRIM(label) <> '' AND merged_into IS NULL
              GROUP BY label ORDER BY label COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(LabelCount {
                name: r.get(0)?,
                albums: r.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Config {
    music_root: String,
}

#[cfg(target_os = "ios")]
fn read_music_root(_app: &AppHandle) -> String {
    // What Files and the Finder show as nplay's. iOS lets it read no other.
    ios_folder().join("Documents").to_string_lossy().into_owned()
}

#[cfg(not(target_os = "ios"))]
fn read_music_root(app: &AppHandle) -> String {
    config_path(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| {
            v.get("musicRoot")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_MUSIC_ROOT.to_string())
}

#[tauri::command]
fn get_config(app: AppHandle) -> Config {
    Config {
        music_root: read_music_root(&app),
    }
}

#[tauri::command]
fn set_music_root(app: AppHandle, path: String) -> Result<(), String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("empty path".into());
    }
    let cfg = config_path(&app)?;
    let json = serde_json::json!({ "musicRoot": path });
    fs::write(&cfg, json.to_string()).map_err(|e| e.to_string())?;
    Ok(())
}

// ---- tag extraction -------------------------------------------------------

/// Per-file metadata gathered during a scan. `dir` (the file's parent
/// folder) is the grouping key for an album.
struct FileMeta {
    path: PathBuf,
    dir: PathBuf,
    is_video: bool,
    title: Option<String>,
    artist: Option<String>,
    /// The track's own artist; `artist` above prefers the album's.
    track_artist: Option<String>,
    album: Option<String>,
    year: Option<i64>,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    duration: Option<f64>,
    codec: Option<String>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    playable: bool,
}

fn parse_leading_int(s: &str) -> Option<i64> {
    // "3", "3/12", "03" → 3
    let digits: String = s.trim().chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok().filter(|&n| n > 0)
}

/// Is this a disc subfolder name — "CD1", "CD 2", "Disc 3", "Disk1", …? Kept
/// deliberately in step with the suite reference (nsmpl `is_disc_dir_name`,
/// src-tauri/src/lib.rs) so multi-disc release layouts collapse identically
/// across ndisc/nplay/ntree/nsmpl.
fn is_disc_dir_name(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    for prefix in ["cd", "disc", "disk"] {
        if let Some(rest) = n.strip_prefix(prefix) {
            let rest = rest.trim_start_matches([' ', '-', '_', '.']);
            if matches!(rest.chars().next(), Some(c) if c.is_ascii_digit()) {
                return true;
            }
        }
    }
    false
}

/// The disc number encoded in a disc-folder name ("CD2" → 2). Used to order
/// discs when the files carry no DISCNUMBER tag.
fn disc_no_from_dir_name(name: &str) -> Option<i64> {
    let n = name.trim().to_ascii_lowercase();
    for prefix in ["cd", "disc", "disk"] {
        if let Some(rest) = n.strip_prefix(prefix) {
            return parse_leading_int(rest.trim_start_matches([' ', '-', '_', '.']));
        }
    }
    None
}

/// The album grouping directory for a track's parent folder. Normally the
/// parent folder is the album; but when it is a disc subfolder ("CD1"/"Disc 2"/
/// …) of a multi-disc rip, the release is the PARENT, so the two discs collapse
/// into one album. Never collapses the music root itself.
fn release_dir(dir: &Path, root: &Path) -> PathBuf {
    if dir != root {
        if let Some(name) = dir.file_name().and_then(|n| n.to_str()) {
            if is_disc_dir_name(name) {
                if let Some(parent) = dir.parent() {
                    return parent.to_path_buf();
                }
            }
        }
    }
    dir.to_path_buf()
}

fn file_stem_string(p: &Path) -> String {
    p.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string()
}

fn ext_upper(p: &Path) -> Option<String> {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_uppercase())
}

/// Trim a tag value and normalise it to **NFC**.
///
/// Tags arrive in whichever normalisation the tagger wrote. A handful of this
/// library's FLACs carry NFD titles (`Começo` as `o` + U+0327), which look
/// identical on screen but are different strings — so the substring search
/// missed them entirely when the query was typed in NFC, and they sorted and
/// grouped apart from their neighbours.
///
/// NFC is *canonical equivalence*: it does not change the text, only its
/// encoding, so this is safe to store. Note the deliberate asymmetry with
/// **paths**, which are never normalised — a filename on Linux is a byte
/// string with no canonical equivalence, and rewriting one to NFC yields a
/// path that does not exist. Text gets normalised; paths are kept verbatim.
fn tag_text(s: &str) -> Option<String> {
    let t: String = s.trim().nfc().collect();
    if t.is_empty() {
        None
    } else {
        Some(t)
    }
}

fn read_meta(path: &Path) -> FileMeta {
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut m = FileMeta {
        path: path.to_path_buf(),
        dir,
        is_video: is_video(path),
        title: None,
        artist: None,
        track_artist: None,
        album: None,
        year: None,
        track_no: None,
        disc_no: None,
        duration: None,
        codec: ext_upper(path),
        sample_rate: None,
        bit_depth: None,
        playable: is_playable(path),
    };

    // Video files: don't probe with lofty (it's an audio tag reader).
    // Use the filename as the title and leave the rest empty.
    if m.is_video {
        m.title = Some(file_stem_string(path));
        return m;
    }

    let opts = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    let Ok(probe) = Probe::open(path) else {
        m.title = Some(file_stem_string(path));
        return m;
    };
    let Ok(tagged) = probe.options(opts).read() else {
        m.title = Some(file_stem_string(path));
        return m;
    };

    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        m.title = tag.get_string(&ItemKey::TrackTitle).and_then(tag_text);
        m.artist = tag
            .get_string(&ItemKey::AlbumArtist)
            .or_else(|| tag.get_string(&ItemKey::TrackArtist))
            .and_then(tag_text);
        m.track_artist = tag.get_string(&ItemKey::TrackArtist).and_then(tag_text);
        m.album = tag.get_string(&ItemKey::AlbumTitle).and_then(tag_text);
        m.year = tag
            .get_string(&ItemKey::Year)
            .or_else(|| tag.get_string(&ItemKey::RecordingDate))
            .or_else(|| tag.get_string(&ItemKey::OriginalReleaseDate))
            .and_then(|s| s.get(..4).and_then(|p| p.parse::<i64>().ok()));
        m.track_no = tag
            .get_string(&ItemKey::TrackNumber)
            .and_then(parse_leading_int);
        m.disc_no = tag
            .get_string(&ItemKey::DiscNumber)
            .and_then(parse_leading_int);
    }

    let props = tagged.properties();
    let secs = props.duration().as_secs_f64();
    if secs > 0.0 {
        m.duration = Some(secs);
    }
    m.sample_rate = props.sample_rate().map(|v| v as i64);
    m.bit_depth = props.bit_depth().map(|v| v as i64);

    if m.title.is_none() {
        m.title = Some(file_stem_string(path));
    }
    m
}

// ---- cover art ------------------------------------------------------------

fn ext_for_image(mime: Option<&lofty::picture::MimeType>, data: &[u8]) -> &'static str {
    use lofty::picture::MimeType;
    match mime {
        Some(MimeType::Jpeg) => "jpg",
        Some(MimeType::Png) => "png",
        Some(MimeType::Gif) => "gif",
        Some(MimeType::Bmp) => "bmp",
        Some(MimeType::Tiff) => "tiff",
        _ => sniff_image_ext(data),
    }
}

fn sniff_image_ext(data: &[u8]) -> &'static str {
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if data.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        "png"
    } else if data.starts_with(b"RIFF") && data.len() >= 12 && &data[8..12] == b"WEBP" {
        "webp"
    } else if data.starts_with(b"GIF8") {
        "gif"
    } else {
        "jpg"
    }
}

/// Score a filename stem as a likely album-front cover. Higher = more likely;
/// 0 = never use. Kept deliberately in step with ndisc's `cover_name_score` so
/// the two apps pick the same image for the same release.
fn cover_name_score(stem: &str, dir_name: &str) -> u32 {
    let stem_lc = stem.to_lowercase();
    let dir_lc = dir_name.to_lowercase();

    for tok in COVER_NEG {
        if stem_lc == *tok
            || stem_lc.ends_with(&format!("_{tok}"))
            || stem_lc.ends_with(&format!("-{tok}"))
            || stem_lc.ends_with(&format!(" {tok}"))
            || stem_lc.starts_with(&format!("{tok}_"))
            || stem_lc.starts_with(&format!("{tok}-"))
            || stem_lc.starts_with(&format!("{tok} "))
        {
            return 0;
        }
    }
    if stem_lc.contains("back cover")
        || stem_lc.contains("back_cover")
        || stem_lc.contains("back-cover")
        || stem_lc.contains("disc art")
    {
        return 0;
    }

    match stem_lc.as_str() {
        "cover" | "folder" | "front" => return 100,
        "albumart" | "albumartlarge" | "albumartsmall" => return 95,
        "art" | "artwork" => return 90,
        _ => {}
    }
    if stem_lc.starts_with("cover") {
        return 85;
    }
    if stem_lc.starts_with("front") {
        return 80;
    }
    if stem_lc.starts_with("folder") {
        return 75;
    }
    if stem_lc.starts_with("albumart") {
        return 72;
    }
    if !dir_lc.is_empty() && stem_lc == dir_lc {
        return 70;
    }
    if !dir_lc.is_empty() && stem_lc.contains(&dir_lc) {
        return 60;
    }
    if stem_lc.contains("cover") {
        return 50;
    }
    if stem_lc.contains("front") {
        return 45;
    }
    0
}

/// Find a folder cover image in `dir` by score. Returns None when nothing
/// scores — the caller then falls back to the embedded picture, which beats
/// guessing at an unnamed image (that guess is how you end up showing a
/// booklet scan or the back of the sleeve as the release art).
fn folder_cover(dir: &Path) -> Option<PathBuf> {
    let dir_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let images: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && has_ext(p, IMAGE_EXTS))
        .collect();
    if images.is_empty() {
        return None;
    }

    let mut scored: Vec<(u32, &PathBuf)> = images
        .iter()
        .map(|p| {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("");
            (cover_name_score(stem, dir_name), p)
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    if scored[0].0 > 0 {
        return Some(scored[0].1.clone());
    }
    None
}

/// Folder cover for a collapsed multi-disc release: scan each disc subfolder
/// (CD1/CD2/…) for a scored cover image. A multi-disc rip often keeps its front
/// art inside the disc folders rather than the release parent, so without this
/// the parent-level `folder_cover` would miss it and fall through to embedded.
fn folder_cover_in_discs(dir: &Path) -> Option<PathBuf> {
    let mut subdirs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .map(is_disc_dir_name)
                    .unwrap_or(false)
        })
        .collect();
    subdirs.sort();
    subdirs.iter().find_map(|sub| folder_cover(sub))
}

/// The one unnamed image in a folder is almost certainly the cover; with
/// several unidentified images we decline to guess (ndisc's rule). Only
/// consulted after the embedded picture has come up empty.
fn lone_image(dir: &Path) -> Option<PathBuf> {
    let images: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && has_ext(p, IMAGE_EXTS))
        .collect();
    if images.len() == 1 {
        return images.into_iter().next();
    }
    None
}

/// Extract the first embedded picture from `audio_path` into the cache
/// dir, keyed by a hash of the album dir. Returns the cache path.
fn extract_embedded_cover(
    audio_path: &Path,
    dir: &Path,
    covers: &Path,
) -> Option<PathBuf> {
    let opts = ParseOptions::new().parsing_mode(ParsingMode::Relaxed);
    let tagged = Probe::open(audio_path).ok()?.options(opts).read().ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let picture = tag.pictures().first()?;
    let data = picture.data().to_vec();
    if data.is_empty() {
        return None;
    }
    let ext = ext_for_image(picture.mime_type(), &data);

    let mut h = std::collections::hash_map::DefaultHasher::new();
    dir.hash(&mut h);
    let out = covers.join(format!("{:016x}.{ext}", h.finish()));
    // Reuse an already-extracted cover so re-scans don't rewrite it.
    if !out.exists() {
        fs::write(&out, &data).ok()?;
    }
    Some(out)
}

// ---- scan -----------------------------------------------------------------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ScanProgress {
    phase: String,
    done: usize,
    total: usize,
    /// The file currently being read (read phase) — for a live "what's it
    /// chewing on" line; empty for the walk/index/done phases.
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScanSummary {
    albums: usize,
    tracks: usize,
    videos: usize,
    /// Sources scanned (names).
    scanned: Vec<String>,
    /// Sources whose folder wasn't there: not scanned, their albums kept.
    missing: Vec<String>,
}

/// Pick the most common non-empty value, falling back to `default`.
fn mode_or<'a>(values: impl Iterator<Item = &'a str>, default: &str) -> String {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for v in values {
        if !v.is_empty() {
            *counts.entry(v).or_insert(0) += 1;
        }
    }
    counts
        .into_iter()
        .max_by_key(|&(_, n)| n)
        .map(|(s, _)| s.to_string())
        .unwrap_or_else(|| default.to_string())
}

/// Rebuild the whole library index from the configured music root.
/// Emits `scan-progress` events ({phase, done, total}) as it goes.
///
/// Tier-1 staging: `command(async)` runs this sync body on a worker thread from
/// Tauri's runtime instead of the main thread. A plain `#[tauri::command]` fn
/// runs on the UI thread, so on a large library (~19k tracks) the whole
/// walk → parallel tag-read → cover extraction → DB rewrite blocked the event
/// loop — the OS flagged the window "not responding", the progress bar couldn't
/// repaint until it returned, and playback controls froze. Off the main thread,
/// the emitted `scan-progress` events render live and the transport stays
/// responsive; the rayon parallelism inside is unchanged.
#[tauri::command(async)]
fn scan_library(app: AppHandle) -> Result<ScanSummary, String> {
    let root = read_music_root(&app);
    let root_pb = PathBuf::from(&root);
    if !root_pb.is_dir() {
        return Err(format!("music root is not a directory: {root}"));
    }
    let covers = covers_dir(&app)?;
    // Every source folder that is there; the main one always is (checked above).
    let sources = library_sources_for(&app);
    let scanned: Vec<LibrarySource> = sources.iter().filter(|s| s.exists).cloned().collect();
    let mut missing: Vec<String> = sources.iter().filter(|s| !s.exists).map(|s| s.name.clone()).collect();

    // 1. Walk for media files. On a large tree the walk alone runs for
    //    several seconds; a single up-front event would leave the header dead
    //    until the read phase, so stream a running "found N" count instead —
    //    total is still unknown (0), but the growing number reads as progress.
    let _ = app.emit(
        "scan-progress",
        ScanProgress { phase: "walk".into(), done: 0, total: 0, path: String::new() },
    );
    let mut files: Vec<PathBuf> = Vec::new();
    // Each file's source, by index into `scanned`.
    let mut file_src: Vec<usize> = Vec::new();
    for (si, src) in scanned.iter().enumerate() {
    for entry in WalkDir::new(&src.path).into_iter().filter_map(|e| e.ok()) {
        if entry.file_type().is_file() && is_media(entry.path()) {
            files.push(entry.into_path());
            file_src.push(si);
            if files.len() % 256 == 0 {
                let _ = app.emit(
                    "scan-progress",
                    ScanProgress {
                        phase: "walk".into(),
                        done: files.len(),
                        total: 0,
                        path: String::new(),
                    },
                );
            }
        }
    }
    }
    let total = files.len();

    // A source that walked to nothing while the index still has its albums is
    // kept as it was (see `emptied_sources`), and reported as missing.
    let kept: Vec<String> = {
        let found: Vec<(String, usize)> = scanned
            .iter()
            .enumerate()
            .map(|(si, s)| (s.name.clone(), file_src.iter().filter(|&&i| i == si).count()))
            .collect();
        let conn = open(&app)?;
        let main_name = scanned.iter().find(|s| s.primary).map(|s| s.name.clone()).unwrap_or_default();
        let indexed: HashMap<String, i64> = {
            let mut st = conn
                .prepare("SELECT COALESCE(source, ?1), COUNT(*) FROM albums GROUP BY 1")
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map(params![main_name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| e.to_string())?;
            rows.filter_map(|r| r.ok()).collect()
        };
        emptied_sources(&found, &indexed)
    };
    for name in &kept {
        eprintln!("scan: {name} walked to no files but has albums indexed; kept as it was");
        missing.push(name.clone());
    }

    // 2. Read tags in parallel. Emit progress on a fine cadence (~200 ticks
    //    across the whole library) so the header bar sweeps smoothly even on
    //    a fast scan rather than jumping in coarse steps.
    let counter = AtomicUsize::new(0);
    let step = (total / 200).max(1);
    let metas: Vec<FileMeta> = files
        .par_iter()
        .map(|p| {
            let m = read_meta(p);
            let done = counter.fetch_add(1, Ordering::Relaxed) + 1;
            if done % step == 0 || done == total {
                let _ = app.emit(
                    "scan-progress",
                    ScanProgress {
                        phase: "read".into(),
                        done,
                        total,
                        path: p.to_string_lossy().into_owned(),
                    },
                );
            }
            m
        })
        .collect();

    // Tags are read; the rest (grouping, cover extraction, DB rewrite) is a
    // silent stretch on a large library, so flag an indeterminate "index"
    // phase before it rather than letting the bar sit at 100%.
    let _ = app.emit(
        "scan-progress",
        ScanProgress { phase: "index".into(), done: total, total, path: String::new() },
    );

    // 3. Group into albums by the release directory. A track's parent folder is
    //    normally the album, but for a multi-disc rip laid out as sibling disc
    //    subfolders (CD1/CD2/…) the release is the PARENT, so the discs collapse
    //    into one album (matching nsmpl). When such a track carries no DISCNUMBER
    //    tag, synthesise its disc number from the folder name so CD1 orders
    //    before CD2.
    let mut groups: HashMap<PathBuf, (usize, Vec<FileMeta>)> = HashMap::new();
    for (mut m, si) in metas.into_iter().zip(file_src.iter().copied()) {
        let src_root = PathBuf::from(&scanned[si].path);
        let key = release_dir(&m.dir, &src_root);
        if key != m.dir && m.disc_no.is_none() {
            m.disc_no = m
                .dir
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(disc_no_from_dir_name);
        }
        groups.entry(key).or_insert_with(|| (si, Vec::new())).1.push(m);
    }

    // 4. Build albums (covers resolved in parallel — disk-bound).
    let mut albums: Vec<AlbumAgg> = groups
        .into_par_iter()
        .map(|(dir, (si, mut tracks))| {
            let root_for_album = PathBuf::from(&scanned[si].path);
            tracks.sort_by(|a, b| {
                (a.disc_no, a.track_no, &a.path)
                    .cmp(&(b.disc_no, b.track_no, &b.path))
            });
            let artist_default = artist_from_path(&dir, &root_for_album);
            let artist = mode_or(
                tracks.iter().filter_map(|t| t.artist.as_deref()),
                &artist_default,
            );
            let album_default = dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Unknown")
                .to_string();
            let album = mode_or(
                tracks.iter().filter_map(|t| t.album.as_deref()),
                &album_default,
            );
            let year = tracks.iter().filter_map(|t| t.year).min();
            let has_video = tracks.iter().any(|t| t.is_video);

            // Hierarchy (matches ndisc): a folder image whose name identifies
            // it as the front → the source's cover tree (roots.json `covers`,
            // for a library whose folders hold no images; ndisc likewise only
            // prefers the release folder when it has one) → the track's own
            // embedded picture → a lone unnamed image. Embedded outranks an
            // unnamed guess: it is stated by the release itself rather than
            // inferred from a filename.
            let cover = folder_cover(&dir)
                .or_else(|| folder_cover_in_discs(&dir))
                .or_else(|| cover_from_tree(&scanned[si], &dir))
                .or_else(|| {
                    tracks
                        .iter()
                        .find(|t| !t.is_video)
                        .and_then(|t| extract_embedded_cover(&t.path, &dir, &covers))
                })
                .or_else(|| lone_image(&dir));

            AlbumAgg {
                source: scanned[si].name.clone(),
                dir,
                artist,
                album,
                year,
                cover_path: cover.map(|p| p.to_string_lossy().into_owned()),
                has_video,
                tracks,
            }
        })
        .collect();

    albums.sort_by(|a, b| {
        a.artist
            .to_lowercase()
            .cmp(&b.artist.to_lowercase())
            .then(a.year.cmp(&b.year))
            .then(a.album.to_lowercase().cmp(&b.album.to_lowercase()))
    });

    // 5. Rewrite the index in one transaction (full rebuild — the index
    //    is derived, so wipe-and-replace is the simplest correct path).
    let mut conn = open(&app)?;
    let mut n_tracks = 0usize;
    let mut n_videos = 0usize;
    let n_albums = albums.len();

    {
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        // Ids are about to be reused; the join below sets this again.
        copies::clear(&tx).map_err(|e| e.to_string())?;
        // Rebuild only what was scanned. A missing source's albums stay as they
        // were: its drive is unmounted, not emptied. NULL is the main library's
        // (rows from before sources existed).
        let main_name = scanned.iter().find(|s| s.primary).map(|s| s.name.clone()).unwrap_or_default();
        for src in scanned.iter().filter(|s| !kept.contains(&s.name)) {
            let null_too = src.name == main_name;
            tx.execute(
                "DELETE FROM tracks WHERE album_id IN
                   (SELECT id FROM albums WHERE source = ?1 OR (?2 AND source IS NULL))",
                params![src.name, null_too],
            )
            .map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM albums WHERE source = ?1 OR (?2 AND source IS NULL)",
                params![src.name, null_too],
            )
            .map_err(|e| e.to_string())?;
        }
        // A source no longer in roots.json at all: its albums go.
        let known: Vec<String> = sources.iter().map(|s| s.name.clone()).collect();
        let placeholders = known.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let gone_sql = format!(
            "SELECT id FROM albums WHERE source IS NOT NULL AND source NOT IN ({placeholders})"
        );
        let gone: Vec<i64> = {
            let mut st = tx.prepare(&gone_sql).map_err(|e| e.to_string())?;
            let ids = st
                .query_map(rusqlite::params_from_iter(known.iter()), |r| r.get::<_, i64>(0))
                .map_err(|e| e.to_string())?
                .filter_map(|r| r.ok())
                .collect();
            ids
        };
        for id in gone {
            tx.execute("DELETE FROM tracks WHERE album_id = ?1", params![id]).map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM albums WHERE id = ?1", params![id]).map_err(|e| e.to_string())?;
        }
        for a in &albums {
            tx.execute(
                "INSERT INTO albums (artist, album, year, dir, cover_path, track_count, has_video, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    a.artist,
                    a.album,
                    a.year,
                    a.dir.to_string_lossy(),
                    a.cover_path,
                    a.tracks.len() as i64,
                    a.has_video as i64,
                    a.source,
                ],
            )
            .map_err(|e| e.to_string())?;
            let album_id = tx.last_insert_rowid();
            for t in &a.tracks {
                let path = t.path.to_string_lossy().to_string();
                tx.execute(
                    "INSERT OR IGNORE INTO tracks
                     (album_id, path, title, track_no, disc_no, duration, codec, sample_rate, bit_depth, is_video, playable, artist)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        album_id,
                        path,
                        t.title.as_deref().unwrap_or(""),
                        t.track_no,
                        t.disc_no,
                        t.duration,
                        t.codec,
                        t.sample_rate,
                        t.bit_depth,
                        t.is_video as i64,
                        t.playable as i64,
                        t.track_artist,
                    ],
                )
                .map_err(|e| e.to_string())?;
                n_tracks += 1;
                if t.is_video {
                    n_videos += 1;
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
    }

    // Stamp the rebuild. Written after commit so a failed scan never claims to
    // have happened.
    meta_set(
        &conn,
        "last_scanned_at",
        &SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
            .to_string(),
    );

    // Enrich the freshly-indexed albums with ndisc's label / catalog. Best
    // effort: a missing or stale export must never fail a scan.
    let _ = apply_catalogue(&conn, &sources);
    let _ = apply_cover_marks(&conn, &sources);
    let _ = apply_small_covers(&app, &conn, &sources);
    // A mix that turned up gets the tracklist kept for it.
    if let Ok(places) = listening_places(&app) {
        let _ = listening::load(&conn, &Default::default(), &[], &HashMap::new(), &places, listening::Run::Arrived);
    }

    let _ = app.emit(
        "scan-progress",
        ScanProgress { phase: "done".into(), done: total, total, path: String::new() },
    );

    Ok(ScanSummary {
        albums: n_albums,
        tracks: n_tracks,
        videos: n_videos,
        scanned: scanned.iter().map(|s| s.name.clone()).collect(),
        missing,
    })
}

struct AlbumAgg {
    /// The library source it was scanned from.
    source: String,
    dir: PathBuf,
    artist: String,
    album: String,
    year: Option<i64>,
    cover_path: Option<String>,
    has_video: bool,
    tracks: Vec<FileMeta>,
}

/// Default artist when no tag is present: the name of the album dir's
/// parent (…/Artist/Album), unless the album dir sits directly under the
/// music root (…/Artist with loose tracks), where the album dir name is
/// the best guess.
fn artist_from_path(dir: &Path, root: &Path) -> String {
    if dir.parent() == Some(root) {
        return dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Unknown")
            .to_string();
    }
    dir.parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Unknown")
        .to_string()
}

// ---- queries --------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AlbumRow {
    id: i64,
    dir: String,
    artist: String,
    album: String,
    year: Option<i64>,
    track_count: i64,
    has_video: bool,
    cover_path: Option<String>,
    /// Joined from ndisc's catalogue export (null when unmatched/unset).
    label: Option<String>,
    /// The library source it was scanned from.
    source: String,
    /// ndisc's cover mark (see `apply_cover_marks`), or null.
    mark: Option<serde_json::Value>,
    /// The ndisc collections holding it (ids, see `library_collections`).
    collections: Vec<i64>,
    /// False for a release ndisc lists that has no music here (place.rs).
    here: bool,
    /// The albums shown as part of this one (copies.rs).
    copies: Vec<i64>,
}

#[tauri::command]
fn list_albums(app: AppHandle) -> Result<Vec<AlbumRow>, String> {
    albums_of(&open(&app)?, &main_source_name(&app)).map_err(|e| e.to_string())
}

/// Every album, a release's merged copies counted in its own.
fn albums_of(conn: &Connection, main_source: &str) -> rusqlite::Result<Vec<AlbumRow>> {
    conn.prepare(
        "SELECT a.id, a.artist, a.album, a.year, a.track_count + COALESCE(c.more, 0),
                a.has_video OR COALESCE(c.video, 0), COALESCE(a.cover_path, c.cover), a.label,
                COALESCE(a.source, ?1), a.mark, a.collections, c.ids, a.dir
           FROM albums a
           LEFT JOIN (SELECT m.merged_into AS id, SUM(t.spare = 0) AS more,
                             MAX(t.is_video AND t.spare = 0) AS video, MIN(m.cover_path) AS cover,
                             json_group_array(DISTINCT m.id) AS ids
                        FROM albums m JOIN tracks t ON t.album_id = m.id
                       WHERE m.merged_into IS NOT NULL
                       GROUP BY m.merged_into) c ON c.id = a.id
          WHERE a.merged_into IS NULL
          ORDER BY a.artist COLLATE NOCASE, a.year, a.album COLLATE NOCASE",
    )?
    .query_map(params![main_source], |r| {
        let json = |i: usize| r.get::<_, Option<String>>(i);
        let ids = |i: usize| Ok::<Vec<i64>, rusqlite::Error>(json(i)?.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or_default());
        Ok(AlbumRow {
            id: r.get(0)?,
            artist: r.get(1)?,
            album: r.get(2)?,
            year: r.get(3)?,
            track_count: r.get(4)?,
            has_video: r.get::<_, i64>(5)? != 0,
            cover_path: r.get(6)?,
            label: r.get(7)?,
            source: r.get(8)?,
            mark: json(9)?.and_then(|m| serde_json::from_str(&m).ok()),
            collections: ids(10)?,
            here: true,
            copies: ids(11)?,
            dir: r.get(12)?,
        })
    })?
    .collect()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TrackRow {
    id: i64,
    album_id: i64,
    path: String,
    title: String,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    duration: Option<f64>,
    codec: Option<String>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    is_video: bool,
    playable: bool,
    /// The track's own artist, else its album's. With the album, what finds the
    /// track again where its path is another (relink.rs).
    artist: String,
    album: String,
}

/// The columns `map_track_row` reads, of `tracks t JOIN albums a`.
/// The album is the one it is shown in; the names are its own folder's.
const TRACK_COLUMNS: &str = "t.id, COALESCE(a.merged_into, a.id), t.path, t.title, t.track_no, t.disc_no, t.duration,
    t.codec, t.sample_rate, t.bit_depth, t.is_video, t.playable,
    COALESCE(NULLIF(TRIM(t.artist), ''), a.artist), a.album";

#[tauri::command]
fn list_album_tracks(app: AppHandle, album_id: i64) -> Result<Vec<TrackRow>, String> {
    album_tracks(&open(&app)?, album_id).map_err(|e| e.to_string())
}

fn album_tracks(conn: &Connection, album_id: i64) -> rusqlite::Result<Vec<TrackRow>> {
    conn.prepare(&format!(
        "SELECT {TRACK_COLUMNS}
           FROM tracks t JOIN albums a ON a.id = t.album_id
          WHERE t.album_id IN (SELECT id FROM albums WHERE id = ?1 OR merged_into = ?1)
            AND t.spare = 0
          ORDER BY COALESCE(t.disc_no, 1), t.track_no, t.path COLLATE NOCASE"
    ))?
    .query_map(params![album_id], map_track_row)?
    .collect()
}

fn map_track_row(r: &rusqlite::Row) -> rusqlite::Result<TrackRow> {
    Ok(TrackRow {
        id: r.get(0)?,
        album_id: r.get(1)?,
        path: r.get(2)?,
        title: r.get(3)?,
        track_no: r.get(4)?,
        disc_no: r.get(5)?,
        duration: r.get(6)?,
        codec: r.get(7)?,
        sample_rate: r.get(8)?,
        bit_depth: r.get(9)?,
        is_video: r.get::<_, i64>(10)? != 0,
        playable: r.get::<_, i64>(11)? != 0,
        artist: r.get(12)?,
        album: r.get(13)?,
    })
}

/// The library track of each playlist entry, by its path or else its names;
/// null for one this library doesn't have. Rebuilds a saved or opened playlist
/// with fresh ids.
#[tauri::command(async)]
fn resolve_tracks(
    app: AppHandle,
    entries: Vec<relink::Entry>,
) -> Result<Vec<Option<TrackRow>>, String> {
    relink::find(&open(&app)?, &entries).map_err(|e| e.to_string())
}

// A track joined with its album's artist/album/year — the flat row the
// sortable table view consumes (one row per track across the whole library).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FlatTrackRow {
    id: i64,
    album_id: i64,
    artist: String,
    album: String,
    year: Option<i64>,
    path: String,
    title: String,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    duration: Option<f64>,
    codec: Option<String>,
    sample_rate: Option<i64>,
    bit_depth: Option<i64>,
    is_video: bool,
    playable: bool,
    /// The library source its album was scanned from.
    source: String,
}

/// Every track in the library, flat, joined with its album. Powers the
/// sortable table view (the hierarchically-flat counterpart to the tree).
#[tauri::command]
fn list_all_tracks(app: AppHandle) -> Result<Vec<FlatTrackRow>, String> {
    let conn = open(&app)?;
    let mut stmt = conn
        .prepare(
            "SELECT t.id, a.id, a.artist, a.album, a.year, t.path, t.title,
                    t.track_no, t.disc_no, t.duration, t.codec, t.sample_rate,
                    t.bit_depth, t.is_video, t.playable, COALESCE(f.source, ?1)
             FROM tracks t JOIN albums f ON f.id = t.album_id
                           JOIN albums a ON a.id = COALESCE(f.merged_into, f.id)
             WHERE t.spare = 0
             ORDER BY a.artist COLLATE NOCASE, a.year, a.album COLLATE NOCASE,
                      COALESCE(t.disc_no, 1), t.track_no, t.path COLLATE NOCASE",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![main_source_name(&app)], |r| {
            Ok(FlatTrackRow {
                id: r.get(0)?,
                album_id: r.get(1)?,
                artist: r.get(2)?,
                album: r.get(3)?,
                year: r.get(4)?,
                path: r.get(5)?,
                title: r.get(6)?,
                track_no: r.get(7)?,
                disc_no: r.get(8)?,
                duration: r.get(9)?,
                codec: r.get(10)?,
                sample_rate: r.get(11)?,
                bit_depth: r.get(12)?,
                is_video: r.get::<_, i64>(13)? != 0,
                playable: r.get::<_, i64>(14)? != 0,
                source: r.get(15)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryStats {
    tracks: i64,
    /// Tracks whose format the audio backend can't decode (APE/WMA/etc.).
    unplayable: i64,
    /// Of those, how many the user has NOT yet acknowledged. Acknowledging is
    /// meant to silence the warning, so this — not `unplayable` — is what the
    /// header nags about; the total stays available so the fact isn't lost.
    unplayable_unacked: i64,
    /// When the index was last rebuilt. Cheap (a `meta` read) — deliberately
    /// here rather than in library_health, which walks the whole music root.
    last_scanned_at: Option<i64>,
}

// ---------------------------------------------------------------------------
// Library health — what nplay cannot play, and how far the index has drifted
// ---------------------------------------------------------------------------
//
// nplay is a PLAYER: this surface reports, it never deletes. The two things it
// can't play are both fixable, not disposable:
//
//   * undecodable audio — APE/WavPack/TAK/WMA. Lossless formats rodio has no
//     decoder for. The files are fine; transcoding APE→FLAC is lossless→lossless.
//   * pictureless video — anything that isn't mp4/m4v. WebKit renders the
//     web-baseline container only; the rest play audio-only via ffmpeg. The fix
//     is to remux/transcode (ntree's "Normalize videos"), not to bin them.
//
// Deleting library files is deliberately NOT offered here. It belongs where
// release identity and Nostr publish state live (ndisc), which can refuse to
// destroy anything already published.

/// Containers the webview `<video>` element can actually draw.
const PICTURE_EXTS: &[&str] = &["mp4", "m4v"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProblemFile {
    path: String,
    /// "undecodable_audio" | "pictureless_video"
    kind: String,
    codec: String,
    artist: String,
    album: String,
    title: String,
    acknowledged: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibraryHealth {
    last_scanned_at: Option<i64>,
    /// Sources whose folder isn't there: not walked, and their indexed files
    /// are not reported as stale.
    missing_sources: Vec<String>,
    indexed_tracks: i64,
    /// Media files found on disk right now under the music root.
    on_disk: i64,
    /// Indexed, but the file is no longer on disk.
    stale: Vec<String>,
    /// On disk, but not in the index — a rescan would pick these up.
    unindexed: Vec<String>,
    problems: Vec<ProblemFile>,
}

/// Walk the music root and diff it against the index, and list what we can't
/// play. Read-only: touches nothing on disk, changes nothing in the DB.
#[tauri::command]
fn library_health(app: AppHandle) -> Result<LibraryHealth, String> {
    let sources = library_sources_for(&app);
    let conn = open(&app)?;

    let last_scanned_at = meta_get(&conn, "last_scanned_at")
        .and_then(|s| s.parse::<i64>().ok());

    // Index side.
    let mut indexed: HashSet<String> = HashSet::new();
    {
        let mut stmt = conn
            .prepare("SELECT path FROM tracks")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for r in rows {
            indexed.insert(r.map_err(|e| e.to_string())?);
        }
    }

    // Disk side — same media filter the scanner uses, so the diff is apples to
    // apples (anything the scanner would skip must not read as "unindexed").
    let mut on_disk: HashSet<String> = HashSet::new();
    for src in sources.iter().filter(|s| s.exists) {
        for entry in WalkDir::new(&src.path).into_iter().filter_map(|e| e.ok()) {
            if !entry.file_type().is_file() {
                continue;
            }
            if is_media(entry.path()) {
                on_disk.insert(entry.path().to_string_lossy().to_string());
            }
        }
    }
    // A file under a source that isn't there was not looked for, so it is not
    // "gone" — its drive is unmounted.
    let missing: Vec<&LibrarySource> = sources.iter().filter(|s| !s.exists).collect();
    let unmounted = |p: &String| {
        missing.iter().any(|m| Path::new(p).starts_with(Path::new(&m.path)))
    };

    let mut stale: Vec<String> = indexed
        .difference(&on_disk)
        .filter(|p| !unmounted(p))
        .cloned()
        .collect();
    let mut unindexed: Vec<String> = on_disk.difference(&indexed).cloned().collect();
    stale.sort();
    unindexed.sort();

    // Acknowledged set.
    let mut acked: HashSet<String> = HashSet::new();
    {
        let mut stmt = conn
            .prepare("SELECT path FROM acknowledged")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?;
        for r in rows {
            acked.insert(r.map_err(|e| e.to_string())?);
        }
    }

    // What we cannot play, and why.
    let mut problems: Vec<ProblemFile> = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT t.path, t.title, t.codec, t.is_video, t.playable,
                        a.artist, a.album
                   FROM tracks t JOIN albums a ON a.id = t.album_id",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, i64>(3)? != 0,
                    r.get::<_, i64>(4)? != 0,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        for row in rows {
            let (path, title, codec, is_video, playable, artist, album) =
                row.map_err(|e| e.to_string())?;
            let ext = std::path::Path::new(&path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();

            let kind = if !playable {
                "undecodable_audio"
            } else if is_video && !PICTURE_EXTS.contains(&ext.as_str()) {
                // Plays, but audio-only — no picture in the webview.
                "pictureless_video"
            } else {
                continue;
            };

            problems.push(ProblemFile {
                acknowledged: acked.contains(&path),
                kind: kind.to_string(),
                codec: codec.unwrap_or_else(|| ext.clone()),
                path,
                artist,
                album,
                title,
            });
        }
    }
    problems.sort_by(|a, b| (&a.kind, &a.path).cmp(&(&b.kind, &b.path)));

    Ok(LibraryHealth {
        last_scanned_at,
        missing_sources: missing.iter().map(|m| m.name.clone()).collect(),
        indexed_tracks: indexed.len() as i64,
        on_disk: on_disk.len() as i64,
        stale,
        unindexed,
        problems,
    })
}

/// Mark problem files as seen-and-accepted (or un-mark them). Purely a note to
/// self — it changes nothing about playback, and nothing on disk.
#[tauri::command]
fn acknowledge_files(
    app: AppHandle,
    paths: Vec<String>,
    acknowledged: bool,
) -> Result<(), String> {
    let mut conn = open(&app)?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    for p in &paths {
        if acknowledged {
            tx.execute(
                "INSERT OR IGNORE INTO acknowledged (path) VALUES (?1)",
                params![p],
            )
            .map_err(|e| e.to_string())?;
        } else {
            tx.execute("DELETE FROM acknowledged WHERE path = ?1", params![p])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

/// Headline counts so the user can see what a scan brought in.
#[tauri::command]
fn library_stats(app: AppHandle) -> Result<LibraryStats, String> {
    let conn = open(&app)?;
    let last_scanned_at =
        meta_get(&conn, "last_scanned_at").and_then(|s| s.parse::<i64>().ok());
    conn.query_row(
        "SELECT COALESCE(SUM(spare = 0), 0),
                COALESCE(SUM(CASE WHEN playable = 0 THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN playable = 0
                                   AND path NOT IN (SELECT path FROM acknowledged)
                              THEN 1 ELSE 0 END), 0)
           FROM tracks",
        [],
        |r| {
            Ok(LibraryStats {
                tracks: r.get(0)?,
                unplayable: r.get(1)?,
                unplayable_unacked: r.get(2)?,
                last_scanned_at,
            })
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn read_text_file(path: String) -> Result<String, String> {
    fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))
}

#[tauri::command]
fn write_text_file(path: String, contents: String) -> Result<(), String> {
    if let Some(p) = Path::new(&path).parent() {
        let _ = fs::create_dir_all(p);
    }
    fs::write(&path, contents).map_err(|e| format!("{path}: {e}"))
}

// --- Lyrics (sidecar files) --------------------------------------------------
//
// Lyrics are a plain file beside the track: `<track stem>.lrc`, or `.txt` as a
// fallback. Nothing is stored in the library DB and nothing is ever published —
// the library folder is the one place every suite app already meets, so a
// sidecar needs no schema, no migration and no wire contract. The scanner
// ignores these files (it only picks up audio, video and image extensions).

/// A lyric file is text; anything bigger than this is something else that
/// happens to share the track's name.
const LYRICS_MAX_BYTES: u64 = 1024 * 1024;

#[derive(Serialize)]
struct Lyrics {
    /// The sidecar that was read, so the UI can name it.
    path: String,
    text: String,
}

/// Decode a lyric file without trusting it to be UTF-8: `.lrc` files in the
/// wild are often UTF-16 (with a BOM) or a legacy 8-bit encoding. BOMs are
/// honoured; anything else is read as UTF-8 with bad bytes replaced rather
/// than refused, since a few wrong accents beat no lyrics.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |b: &[u8], be: bool| {
        let units: Vec<u16> = b
            .chunks_exact(2)
            .map(|c| if be { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, rest @ ..] => utf16(rest, false),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, true),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[cfg(test)]
mod lyrics_tests {
    use super::decode_text;

    #[test]
    fn decodes_by_bom_and_survives_bad_bytes() {
        assert_eq!(decode_text(b"[00:01.00]plain"), "[00:01.00]plain");
        assert_eq!(decode_text(b"\xEF\xBB\xBF[ti:x]"), "[ti:x]");
        assert_eq!(decode_text(b"\xFF\xFEh\x00i\x00"), "hi");
        assert_eq!(decode_text(b"\xFE\xFF\x00h\x00i"), "hi");
        // Latin-1 "café": the bad byte is replaced, the rest is kept.
        assert_eq!(decode_text(b"caf\xE9 au lait"), "caf\u{FFFD} au lait");
    }
}

/// The extensions a lyrics sidecar may carry, in the order they are tried.
const LYRICS_EXTS: &[&str] = &["lrc", "LRC", "txt"];

/// The sidecars that exist beside `track`, in lookup order. Never the track
/// itself (a `.txt` "track" cannot exist, but the guard is cheaper than the
/// argument).
fn lyrics_sidecars(track: &Path) -> Vec<PathBuf> {
    LYRICS_EXTS
        .iter()
        .map(|ext| track.with_extension(ext))
        .filter(|side| side != track && side.is_file())
        .collect()
}

/// The lyrics sidecar for a track, or `None` if it has none. `path` is the
/// track's own file; only its siblings `<stem>.lrc` / `<stem>.txt` are looked at.
#[tauri::command]
async fn track_lyrics(path: String) -> Result<Option<Lyrics>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        for side in lyrics_sidecars(Path::new(&path)) {
            let Ok(meta) = fs::metadata(&side) else { continue };
            if meta.len() > LYRICS_MAX_BYTES {
                continue;
            }
            let Ok(bytes) = fs::read(&side) else { continue };
            let text = decode_text(&bytes);
            if text.trim().is_empty() {
                continue;
            }
            return Some(Lyrics { path: side.to_string_lossy().into_owned(), text });
        }
        None
    })
    .await
    .map_err(|e| e.to_string())
}

/// Write a track's lyrics. An existing sidecar is rewritten in place (a `.txt`
/// stays a `.txt`); otherwise `<stem>.lrc` is created beside the track. This is
/// the only file nplay ever writes into the library, and it can only land next
/// to a track that exists — the path is derived here, never taken from the
/// webview. Returns the sidecar written.
#[tauri::command]
async fn save_track_lyrics(path: String, text: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let track = Path::new(&path);
        if !track.is_file() {
            return Err(format!("{path}: no such track"));
        }
        let side = lyrics_sidecars(track)
            .into_iter()
            .next()
            .unwrap_or_else(|| track.with_extension("lrc"));
        if side == track {
            return Err("refusing to overwrite the track itself".to_string());
        }
        // One trailing newline, LF endings: a text file other tools open cleanly.
        let body = format!("{}\n", text.replace("\r\n", "\n").trim_end());
        fs::write(&side, body).map_err(|e| format!("{}: {e}", side.display()))?;
        Ok(side.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- Tracklists of DJ mixes (`<track stem>.ndj`, schema/ndj-v1.md) -----------

/// The tracklist beside a mix, or `None` if it has none.
#[tauri::command]
async fn track_ndj(path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let side = ndj_file(Path::new(&path));
        match fs::metadata(&side) {
            Ok(m) if m.is_file() && m.len() <= LYRICS_MAX_BYTES => {}
            _ => return Ok(None),
        }
        let bytes = fs::read(&side).map_err(|e| format!("{}: {e}", side.display()))?;
        Ok(Some(decode_text(&bytes)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Write a mix's tracklist beside it. Like the lyrics, the place is derived from
/// a track that exists, never taken from the webview.
#[tauri::command]
async fn save_track_ndj(path: String, text: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || write_ndj(Path::new(&path), &text))
        .await
        .map_err(|e| e.to_string())?
}

/// For each line of a mix's tracklist, the releases in the library that hold the
/// track, and its star. Off the main thread: it reads every track's name.
#[tauri::command]
async fn cue_marks(app: AppHandle, mix: stars::Mix, lines: Vec<owned::Wanted>) -> Result<Vec<stars::Mark>, String> {
    with_library(app, move |c| stars::marks(c, &mix, lines)).await
}

/// Star line `index` of a mix, or take its star away. All the lines come along:
/// they are what tells one unknown track from another.
#[tauri::command]
async fn set_cue_star(
    app: AppHandle,
    mix: stars::Mix,
    lines: Vec<owned::Wanted>,
    index: usize,
    on: bool,
) -> Result<(), String> {
    with_library(app, move |c| stars::set(c, &mix, &lines, index, on)).await
}

/// Every star, and whether the track is in this library.
#[tauri::command]
async fn list_stars(app: AppHandle) -> Result<Vec<stars::Listed>, String> {
    with_library(app, |c| stars::list(c)).await
}

#[tauri::command]
async fn set_star(app: AppHandle, id: i64, on: bool) -> Result<(), String> {
    with_library(app, move |c| stars::set_by_id(c, id, on)).await
}

/// The stars on unknown tracks of this mix whose line can't be told any more.
#[tauri::command]
async fn unplaced_stars(app: AppHandle, mix: stars::Mix, lines: Vec<owned::Wanted>) -> Result<Vec<i64>, String> {
    with_library(app, move |c| stars::unplaced(c, &mix, &lines)).await
}

fn listening_places(app: &AppHandle) -> Result<listening::Places, String> {
    Ok(listening::Places {
        replaced: app_data_dir(app)?.join("replaced"),
        playlists: PathBuf::from(default_playlist_dir(app.clone())?),
    })
}

/// Whose discography this computer has, by ndisc's id for it.
fn discography_id() -> Option<String> {
    let raw = fs::read_to_string(catalogue_path().ok()?).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v["discography"]["id"].as_str().map(String::from)
}

/// Save this device's stars, tracklists and chosen playlists to `path`, for
/// one's own other devices (listening.rs).
#[tauri::command]
async fn save_listening(app: AppHandle, path: String, playlists: Vec<listening::Chosen>) -> Result<listening::Saved, String> {
    with_library(app, move |c| {
        let (json, saved) = listening::save(c, &playlists, discography_id())?;
        listening::write_whole(Path::new(&path), &json)?;
        Ok(saved)
    })
    .await
}

/// Merge such a file in, or with `preview` only say what that would do.
#[tauri::command]
async fn load_listening(
    app: AppHandle,
    path: String,
    playlists: Vec<listening::Chosen>,
    choices: HashMap<String, String>,
    preview: bool,
) -> Result<listening::Outcome, String> {
    let places = listening_places(&app)?;
    with_library(app, move |c| {
        let raw = fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        let file = listening::read(&raw, discography_id().as_deref())?;
        let run = if preview { listening::Run::Preview } else { listening::Run::Apply };
        listening::load(c, &file, &playlists, &choices, &places, run)
    })
    .await
}

/// What the Phone window shows (phone.rs).
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct PhoneLook {
    /// "none", "closed" (plugged in, sharing nothing) or "open".
    cable: &'static str,
    /// The phone's name, if it is there over Wi-Fi.
    over: Option<String>,
    /// Those paired with this computer.
    phones: Vec<wifi::Peer>,
    free: Option<u64>,
    #[serde(flatten)]
    look: phone::Look,
}

/// What the Phone window has chosen.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PhoneAsk {
    /// An album's folder, or a track's file.
    add: Vec<String>,
    remove: Vec<String>,
    follows: Vec<FollowAsk>,
}

#[derive(Serialize, Deserialize)]
struct FollowAsk {
    kind: String,
    id: String,
    name: String,
    /// What a playlist holds. `None` if its file can't be read.
    #[serde(default)]
    entries: Option<Vec<relink::Entry>>,
}

/// Where GNOME opens a phone.
fn phone_mounts() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_default().join("gvfs")
}

/// The album in `dir` as it goes to a phone: as it is listed here, with what only
/// a merged copy has (copies.rs). `only` these files of it, if given.
fn phone_album(
    conn: &Connection,
    sources: &[LibrarySource],
    dir: &str,
    only: Option<&HashSet<String>>,
) -> Result<Option<phone::Album>, String> {
    // A track left out of the list comes last, so that it changes no names.
    let rows = conn
        .prepare_cached(
            "SELECT t.path, a.dir, a.cover_path, t.spare FROM tracks t JOIN albums a ON a.id = t.album_id
              WHERE t.album_id IN (SELECT id FROM albums WHERE dir = ?1 UNION ALL
                                   SELECT id FROM albums WHERE merged_into = (SELECT id FROM albums WHERE dir = ?1))
                AND t.is_video = 0
              ORDER BY t.spare, a.dir <> ?1, a.dir, t.path",
        )
        .and_then(|mut st| {
            st.query_map([dir], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, bool>(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    let Some(source) = source_for_path(sources, dir) else { return Ok(None) };
    let Ok(inside) = Path::new(dir).strip_prefix(&source.path) else { return Ok(None) };
    let rel = phone::place(inside);
    if rel.is_empty() {
        return Ok(None);
    }
    // All in the album's one folder there, so that it is one album.
    let mut taken = HashSet::new();
    let mut place = |p: &str, d: &str| -> Option<String> {
        let name = format!("{rel}/{}", phone::place(Path::new(p).strip_prefix(d).ok()?));
        let end = Path::new(&name).extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        let (mut path, mut n) = (name.clone(), 2);
        while !taken.insert(phone::key(&path)) {
            path = format!("{} ({n}){end}", name.strip_suffix(&end)?);
            n += 1;
        }
        Some(path)
    };
    let cover = rows.iter().find_map(|r| Some((r.2.as_ref()?, &r.1))).filter(|(c, d)| Path::new(c).starts_with(d));
    let cover = cover.and_then(|(c, d)| Some((c, place(c, d)?)));
    let mut out = phone::Album { rel: rel.clone(), whole: only.is_none(), ..Default::default() };
    let mut put = |from: &str, path: String| match fs::metadata(from) {
        Ok(m) => out.files.push((PathBuf::from(from), phone::Put { path, size: m.len() })),
        Err(_) => out.absent.push(path),
    };
    let mut any = false;
    for (p, d, _, spare) in &rows {
        let Some(path) = place(p, d) else { continue };
        if only.map_or(!spare, |o| o.contains(p)) {
            any = true;
            put(p, path);
        }
    }
    if let Some((c, path)) = cover.filter(|_| any) {
        put(c, path);
    }
    Ok(any.then_some(out))
}

/// The folder of the album that `path`, a track or an album's folder, is
/// listed in.
fn listed_in(conn: &Connection, path: &str) -> Result<Option<(String, bool)>, String> {
    conn.prepare_cached(
        "SELECT COALESCE(m.dir, a.dir), a.dir = ?1 FROM albums a LEFT JOIN albums m ON m.id = a.merged_into
          WHERE a.id = COALESCE((SELECT id FROM albums WHERE dir = ?1), (SELECT album_id FROM tracks WHERE path = ?1))",
    )
    .and_then(|mut st| st.query_row([path], |r| Ok((r.get(0)?, r.get(1)?))).optional())
    .map_err(|e| e.to_string())
}

fn phone_choice(conn: &Connection, sources: &[LibrarySource], ask: PhoneAsk) -> Result<phone::Choice, String> {
    let mut out = phone::Choice { remove: ask.remove, ..Default::default() };
    for path in ask.add {
        let album = match listed_in(conn, &path)? {
            None => None,
            Some((dir, true)) => phone_album(conn, sources, &dir, None)?,
            Some((dir, false)) => phone_album(conn, sources, &dir, Some(&HashSet::from([path.clone()])))?,
        };
        out.add.push((path, album.filter(|a| a.absent.is_empty())));
    }
    let named = collections_from(conn);
    for f in ask.follows {
        let mut albums = Vec::new();
        let (mut name, mut missing) = (f.name, 0);
        if f.kind == "playlist" {
            let mut of: BTreeMap<String, HashSet<String>> = BTreeMap::new();
            for t in relink::find(conn, f.entries.as_deref().unwrap_or_default()).map_err(|e| e.to_string())? {
                match t {
                    None => missing += 1,
                    Some(t) => {
                        if let Some((dir, _)) = listed_in(conn, &t.path)? {
                            of.entry(dir).or_default().insert(t.path);
                        }
                    }
                }
            }
            for (dir, only) in of {
                albums.extend(phone_album(conn, sources, &dir, Some(&only))?);
            }
        } else if let Some(c) = named.iter().find(|c| c.id.to_string() == f.id) {
            name = c.name.clone();
            let dirs = conn
                .prepare("SELECT dir, collections FROM albums WHERE merged_into IS NULL AND collections IS NOT NULL")
                .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<(String, String)>, _>>())
                .map_err(|e| e.to_string())?;
            for (dir, ids) in dirs {
                if serde_json::from_str::<Vec<i64>>(&ids).is_ok_and(|v| v.contains(&c.id)) {
                    albums.extend(phone_album(conn, sources, &dir, None)?);
                }
            }
        }
        // Holding nothing at all is taken for not being found: its music stays.
        out.follows.push(phone::Asked {
            follow: phone::Follow::new(&f.kind, &f.id, &name),
            albums: (!albums.is_empty()).then_some(albums),
            missing,
        });
    }
    Ok(out)
}

/// The phone as last read: listing its files takes a while over the cable.
static PHONE_SEEN: Mutex<Option<phone::Phone>> = Mutex::new(None);

/// The phone over Wi-Fi, while it answers.
static WIFI: Mutex<Option<Arc<wifi::Remote>>> = Mutex::new(None);

/// The phone at the other end: of the cable if there is one, or else over
/// Wi-Fi, where the window's first question connects.
fn phone_at(app: &AppHandle) -> Result<Arc<dyn Store>, &'static str> {
    match phone::find(&phone_mounts()) {
        phone::Cable::Open(s) => return Ok(Arc::new(store::Folder(s))),
        phone::Cable::Closed if WIFI.lock().is_ok_and(|w| w.is_none()) => return Err("closed"),
        _ => {}
    }
    let mut wifi = WIFI.lock().map_err(|_| "none")?;
    // A line that was idle for long may have been closed.
    let again = |_: &Arc<wifi::Remote>| wifi::reach(&*wifi_keys(app).ok()?, false).map(Arc::new);
    let there = wifi.as_ref().and_then(|w| if w.alive() { Some(w.clone()) } else { again(w) });
    *wifi = there.clone();
    there.map(|w| w as Arc<dyn Store>).ok_or("none")
}

fn phone_here(app: &AppHandle) -> Result<Arc<dyn Store>, String> {
    phone_at(app).map_err(|_| "The phone isn't connected any more.".into())
}

/// This device's key and those it is paired with.
fn wifi_keys(app: &AppHandle) -> Result<Arc<wifi::Keys>, String> {
    static KEYS: Mutex<Option<Arc<wifi::Keys>>> = Mutex::new(None);
    let mut keys = KEYS.lock().map_err(|e| e.to_string())?;
    if let Some(k) = &*keys {
        return Ok(k.clone());
    }
    let name = if cfg!(debug_assertions) { "paired-dev.json" } else { "paired.json" };
    let k = Arc::new(wifi::Keys::open(app_data_dir(app)?.join(name))?);
    *keys = Some(k.clone());
    Ok(k)
}

/// Look for a paired phone: where it was last, and now and then anywhere at home.
fn wifi_look_for(app: &AppHandle) -> Result<(), String> {
    static TURN: AtomicUsize = AtomicUsize::new(0);
    let keys = wifi_keys(app)?;
    let found = wifi::reach(&keys, TURN.fetch_add(1, Ordering::Relaxed) % 3 == 0);
    *WIFI.lock().map_err(|e| e.to_string())? = found.map(Arc::new);
    Ok(())
}

/// The playlists and collections followed on the phone. Reads it afresh.
#[tauri::command(async)]
fn phone_follows(app: AppHandle) -> Result<Vec<FollowAsk>, String> {
    let mut seen = PHONE_SEEN.lock().map_err(|e| e.to_string())?;
    if phone_at(&app).is_err() {
        wifi_look_for(&app)?;
    }
    *seen = match phone_at(&app) {
        Ok(s) => Some(phone::Phone::read(&*s)?),
        Err(_) => None,
    };
    let follows = seen.iter().flat_map(|p| p.follows());
    Ok(follows.map(|f| FollowAsk { kind: f.kind.clone(), id: f.id.clone(), name: f.name.clone(), entries: None }).collect())
}

/// What Sync would do, going by what `phone_follows` read.
#[tauri::command(async)]
fn phone_look(app: AppHandle, ask: PhoneAsk) -> Result<PhoneLook, String> {
    let phones = wifi_keys(&app)?.peers();
    let phone = match phone_at(&app) {
        Ok(s) => s,
        Err(cable) => return Ok(PhoneLook { cable, phones, ..Default::default() }),
    };
    let choice = phone_choice(&open(&app)?, &library_sources_for(&app), ask)?;
    let mut seen = PHONE_SEEN.lock().map_err(|e| e.to_string())?;
    if seen.as_ref().is_none_or(|p| p.id != phone.id()) {
        *seen = Some(phone::Phone::read(&*phone)?);
    }
    let look = seen.as_ref().map(|p| p.look(&choice)).unwrap_or_default();
    let over = phones.iter().find(|p| phone.id() == format!("wifi {}", p.key)).map(|p| p.name.clone());
    Ok(PhoneLook { cable: "open", over, phones, free: phone.free(), look })
}

static PHONE_STOP: AtomicBool = AtomicBool::new(false);
static PHONE_BUSY: Mutex<()> = Mutex::new(());

/// Emits `phone-progress` ({album, done, total} in bytes) as it copies.
#[tauri::command(async)]
fn phone_sync(app: AppHandle, ask: PhoneAsk) -> Result<phone::Done, String> {
    let _one = PHONE_BUSY.try_lock().map_err(|_| "A sync is already running.".to_string())?;
    PHONE_STOP.store(false, Ordering::Relaxed);
    let store = phone_here(&app)?;
    let choice = phone_choice(&open(&app)?, &library_sources_for(&app), ask)?;
    let phone = phone::Phone::read(&*store)?;
    let total = phone.look(&choice).add.bytes;
    let mut done = 0;
    phone::sync(&*store, phone, store.free(), &choice, &mut |album, n| {
        done += n;
        let _ = app.emit("phone-progress", serde_json::json!({ "album": album, "done": done, "total": total }));
        !PHONE_STOP.load(Ordering::Relaxed)
    })
}

/// Pair with the phone that shows this code.
#[tauri::command(async)]
fn wifi_pair(app: AppHandle, code: String, address: Option<String>) -> Result<(), String> {
    let phone = wifi::pair(&*wifi_keys(&app)?, &code, address.as_deref(), &device_name())?;
    *WIFI.lock().map_err(|e| e.to_string())? = Some(Arc::new(phone));
    Ok(())
}

/// On a phone: waiting for a computer, while its Sync window is open.
static WAITING: Mutex<Option<wifi::Listener>> = Mutex::new(None);

#[tauri::command(async)]
fn wifi_forget(app: AppHandle, key: String) -> Result<(), String> {
    if let Some(l) = &*WAITING.lock().map_err(|e| e.to_string())? {
        return l.forget(&key);
    }
    WIFI.lock().map_err(|e| e.to_string())?.take_if(|w| w.peer.key == key);
    wifi_keys(&app)?.forget(&key)
}

/// `dir` is nplay's folder on this phone, `name` what the phone is called.
#[tauri::command(async)]
fn wifi_wait(app: AppHandle, dir: String, name: String) -> Result<wifi::Waiting, String> {
    if !cfg!(mobile) {
        return Err("only on a phone".into());
    }
    let mut w = WAITING.lock().map_err(|e| e.to_string())?;
    if w.is_none() {
        *w = Some(wifi::Listener::start(wifi_keys(&app)?, storage_of(&dir)?.0, &name, wifi::PORT)?);
    }
    Ok(w.as_ref().map(|l| l.now()).unwrap_or_default())
}

#[tauri::command(async)]
fn wifi_close() -> Result<(), String> {
    WAITING.lock().map_err(|e| e.to_string())?.take();
    Ok(())
}

/// The phone's storage that `dir`, nplay's folder in it, is in.
fn storage_of(dir: &str) -> Result<store::Folder, String> {
    let dir = Path::new(dir);
    let top = dir.ancestors().nth(3).filter(|t| t.join(store::OURS) == dir);
    top.map(|t| store::Folder(t.into())).ok_or_else(|| "nplay's folder on this phone isn't where it was expected".into())
}

/// On a phone: leave its listening in `dir` for the computer (share.rs).
#[tauri::command]
async fn share_leave(app: AppHandle, dir: String, playlists: Vec<listening::Chosen>) -> Result<(), String> {
    with_library(app, move |c| share::leave(c, &storage_of(&dir)?, &suite_shared_dir()?, &playlists)).await
}

/// On a phone: take in what the computer left in `dir`.
#[tauri::command]
async fn share_take(app: AppHandle, dir: String, playlists: Vec<listening::Chosen>) -> Result<Option<share::Taken>, String> {
    // On a computer this would replace ndisc's own files.
    if !cfg!(mobile) {
        return Err("only on a phone".into());
    }
    let (places, small) = (listening_places(&app)?, small_covers_dir(&app)?);
    with_library(app, move |c| share::take(c, &storage_of(&dir)?, &suite_shared_dir()?, &small, &places, &playlists)).await
}

#[tauri::command]
async fn share_look(app: AppHandle, playlists: Vec<listening::Chosen>) -> Result<share::Look, String> {
    let to = app.clone();
    let places = listening_places(&app)?;
    let keep = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("phone-listening.json");
    with_library(app, move |c| share::look(c, &*phone_here(&to)?, &suite_shared_dir()?, &keep, &places, &playlists)).await
}

#[tauri::command]
async fn share_send(app: AppHandle, playlists: Vec<listening::Chosen>) -> Result<bool, String> {
    let to = app.clone();
    with_library(app, move |c| share::send(c, &*phone_here(&to)?, &suite_shared_dir()?, &playlists)).await
}

/// Send the discography with small covers. False if it was stopped.
#[tauri::command]
async fn share_send_discography(app: AppHandle) -> Result<bool, String> {
    let sources = library_sources_for(&app);
    let made = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("phone-discography.json");
    let to = app.clone();
    with_library(app, move |c| {
        let _one = PHONE_BUSY.try_lock().map_err(|_| "A sync is already running.".to_string())?;
        PHONE_STOP.store(false, Ordering::Relaxed);
        let (phone, shared) = (phone_here(&to)?, suite_shared_dir()?);
        let tell = |album: &str, done: u64, total: u64| {
            let _ = to.emit("phone-progress", serde_json::json!({ "album": album, "done": done, "total": total }));
        };
        tell("Making small covers for the discography…", 0, 0);
        apply_catalogue(c, &sources)?;
        apply_cover_marks(c, &sources)?;
        let stamp = share::stamp(&shared).ok_or("ndisc hasn't written a discography here yet")?;
        carry::save(c, &shared, &sources, &made, carry::small_jpeg)?;
        let total = fs::metadata(&made).map(|m| m.len()).map_err(|e| e.to_string())?;
        let name = format!("{}{}.json", share::DISCOGRAPHY, stamp.hash);
        let mut done = 0;
        let sent = phone.put(&made, &format!("{}/{name}", store::OURS), total, &mut |n| {
            done += n;
            tell("Discography", done, total);
            !PHONE_STOP.load(Ordering::Relaxed)
        });
        let _ = fs::remove_file(&made);
        match sent {
            Ok(()) => {
                share::clear(&*phone, share::DISCOGRAPHY, Some(&name))?;
                Ok(true)
            }
            Err(e) if e == store::STOPPED => Ok(false),
            Err(e) => Err(e),
        }
    })
    .await
}

#[tauri::command(async)]
fn share_ask_for_scan(app: AppHandle) -> Result<(), String> {
    share::ask_for_scan(&*phone_here(&app)?)
}

#[tauri::command]
fn phone_stop() {
    PHONE_STOP.store(true, Ordering::Relaxed);
}

/// The playlists in nplay's own folder: where a phone keeps them.
#[tauri::command]
fn own_playlists(app: AppHandle) -> Result<Vec<String>, String> {
    Ok(listening::own_playlists(Path::new(&default_playlist_dir(app)?)))
}

#[tauri::command]
fn keep_playlist(app: AppHandle, name: String, text: String) -> Result<String, String> {
    listening::keep_playlist(Path::new(&default_playlist_dir(app)?), &name, &text)
}

/// A name for this computer's file, so that each device has its own.
#[tauri::command]
fn device_name() -> String {
    let out = std::process::Command::new("hostname").output().ok();
    let name = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let short = name.split('.').next().unwrap_or("").to_string();
    if short.is_empty() { "this-device".into() } else { short }
}

async fn with_library<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&Connection) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(&open(&app)?)).await.map_err(|e| e.to_string())?
}

/// The sound of a mix over its length, for the progress bar (see shape.rs).
#[tauri::command]
async fn sound_shape(app: AppHandle, path: String) -> Result<shape::Shape, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let cache = app.path().app_cache_dir().map_err(|e| e.to_string())?.join("shapes");
        shape::of_track(Path::new(&path), &cache)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Where a track's tracklist is kept: beside it. Android lets an app put nothing
/// but media there, so on a phone it is in nplay's own folder, under the same path.
fn ndj_file(track: &Path) -> PathBuf {
    let own = if cfg!(mobile) { home().ok() } else { None };
    // By the path inside nplay's folder, as the path of that can change.
    #[cfg(target_os = "ios")]
    let inside = ios_folder();
    #[cfg(target_os = "ios")]
    let track = track.strip_prefix(&inside).unwrap_or(track);
    ndj_file_in(own.map(|h| h.join("tracklists")).as_deref(), track)
}

fn ndj_file_in(own: Option<&Path>, track: &Path) -> PathBuf {
    let beside = track.with_extension("ndj");
    match own {
        Some(dir) => dir.join(beside.strip_prefix("/").unwrap_or(&beside)),
        None => beside,
    }
}

/// Temp file and rename: this is saved on every mark, and a crash part way must
/// not cost the times already there.
fn write_ndj(track: &Path, text: &str) -> Result<(), String> {
    if !track.is_file() {
        return Err(format!("{}: no such track", track.display()));
    }
    let side = ndj_file(track);
    if side == track {
        return Err("refusing to overwrite the track itself".to_string());
    }
    if let Some(dir) = side.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = side.with_extension("ndj.tmp");
    let done = fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, &side));
    done.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", side.display())
    })
}

#[cfg(test)]
mod ndj_tests {
    use super::*;

    #[test]
    fn a_phone_keeps_it_in_its_own_folder() {
        let at = |own: Option<&str>, t: &str| ndj_file_in(own.map(Path::new), Path::new(t));
        assert_eq!(at(None, "/Music/A/01 - Mix vol. 2.mp3"), Path::new("/Music/A/01 - Mix vol. 2.ndj"));
        assert_eq!(at(Some("/own"), "/Music/A/01 - Mix vol. 2.mp3"), Path::new("/own/Music/A/01 - Mix vol. 2.ndj"));
        assert_ne!(at(Some("/own"), "/Music/A/Mix.mp3"), at(Some("/own"), "/Music/B/Mix.mp3"));
    }

    #[test]
    fn writes_beside_the_track_and_only_there() {
        let dir = std::env::temp_dir().join(format!("nplay-ndj-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let track = dir.join("01 - Mix vol. 2.mp3");
        assert!(write_ndj(&track, "x").is_err(), "no such track");
        fs::write(&track, "audio").unwrap();
        write_ndj(&track, "one\n").unwrap();
        write_ndj(&track, "[00:00.00]one\n").unwrap();
        assert_eq!(fs::read_to_string(dir.join("01 - Mix vol. 2.ndj")).unwrap(), "[00:00.00]one\n");
        assert_eq!(fs::read_to_string(&track).unwrap(), "audio");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no temp file left");
        assert!(write_ndj(&dir.join("01 - Mix vol. 2.ndj"), "x").is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

/// Default folder for playlist files — the user's Strawberry playlist dir.
#[tauri::command]
fn default_playlist_dir(app: AppHandle) -> Result<String, String> {
    // A phone keeps them in nplay's own folder.
    if cfg!(mobile) {
        return Ok(app_data_dir(&app)?.join("playlists").to_string_lossy().into_owned());
    }
    let dir = app
        .path()
        .home_dir()
        .map_err(|e| e.to_string())?
        .join("Music")
        .join("Strawberry");
    Ok(dir.to_string_lossy().into_owned())
}

/// Absolute path of the SQLite library the app is using (dev/installed split).
/// Surfaced in the footer, matching the sibling apps' db-path readout.
#[tauri::command]
fn library_db_path(app: AppHandle) -> Result<String, String> {
    Ok(db_path(&app)?.to_string_lossy().into_owned())
}

// ---- suite-shared BPM store -----------------------------------------------
//
// `~/.local/share/ndisc-suite/bpm.json` — see schema/bpm-store-v1.md.
//
// nplay only *reads* it. It used to detect BPM itself, running aubio over the
// whole file on first play; that froze the window (11 s for a 76-minute mix)
// and the answer was a guess. What is shown now is only what a person asserted,
// such as nsmpl's bar count on a cut loop. Detected values an older nplay left
// in the store stay there, unshown and untouched.
/// The suite's canonical name for the audio library root.
const BPM_ROOT_NAME: &str = "music";

/// The one *detected* source. Everything else is human-asserted, including a
/// source this build has never heard of.
const SOURCE_DETECTED: &str = "aubio";

#[derive(Deserialize, Clone)]
struct BpmEntry {
    bpm: f64,
    source: String,
}

/// The part of the store nplay reads: root name → relpath → entry.
#[derive(Deserialize, Default)]
struct BpmStore {
    #[serde(default)]
    entries: BTreeMap<String, BTreeMap<String, BpmEntry>>,
}

fn bpm_store_path() -> Result<PathBuf, String> {
    Ok(suite_shared_dir()?.join("bpm.json"))
}

/// A missing or unreadable store is "no BPM known", never an error.
fn load_bpm_store() -> BpmStore {
    bpm_store_path()
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// The stored entry for one absolute path, source and all.
fn bpm_store_entry(root_name: &str, root: &str, abs: &str) -> Option<BpmEntry> {
    let rel = Path::new(abs).strip_prefix(Path::new(root)).ok()?;
    let key = rel.to_string_lossy().to_string();
    load_bpm_store()
        .entries
        .get(root_name)
        .and_then(|t| t.get(&key))
        .cloned()
}

#[derive(Serialize)]
struct TrackBpm {
    bpm: f64,
    /// Who asserted it: `bars` (nsmpl) or `tap`. Never the detected `aubio`.
    source: String,
}

/// A track's hand-set BPM from the suite store, or `None`. Off the main thread:
/// the store is one JSON file for the whole library.
#[tauri::command]
async fn track_bpm(app: AppHandle, id: i64) -> Result<Option<TrackBpm>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path: String = open(&app)?
            .query_row("SELECT path FROM tracks WHERE id = ?1", params![id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        // The store keys BPM by source: find the one this track lives under.
        let sources = library_sources_for(&app);
        let (root_name, root) = source_for_path(&sources, &path)
            .map(|s| (s.name.clone(), s.path.clone()))
            .unwrap_or_else(|| (BPM_ROOT_NAME.to_string(), read_music_root(&app)));
        Ok(bpm_store_entry(&root_name, &root, &path)
            .filter(|e| e.source != SOURCE_DETECTED)
            .map(|e| TrackBpm { bpm: e.bpm, source: e.source }))
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- native audio playback (rodio) ---------------------------------------
//
// WebKit2GTK's media element here refuses to play from any app URI scheme
// (asset:// and a custom range scheme both yield MediaError 4), and a
// whole-file blob: URL stutters on long tracks. So playback lives in Rust:
// a dedicated thread owns the cpal OutputStream (which is !Send) + a rodio
// Sink and reacts to commands sent over a channel; the frontend drives it
// via commands and polls `audio_status` for position / finished.

enum AudioCmd {
    Play(String),
    Pause,
    Resume,
    Toggle,
    Stop,
    Seek(f64),
    SetVolume(f32),
}

#[derive(Default)]
struct AudioShared {
    position_ms: AtomicU64,
    /// Decoder-reported duration; 0 when unknown (frontend falls back to
    /// the tag duration it already holds).
    duration_ms: AtomicU64,
    playing: AtomicBool,
    /// Set when the current track reached its natural end; consumed (reset)
    /// on read so the frontend advances the queue exactly once.
    finished: AtomicBool,
    /// Set when a Play command failed to load (undecodable / no audio).
    /// Consumed on read so the frontend skips that track once.
    error: AtomicBool,
    /// The path of the last failed load, so `audio_status` can tell a broken
    /// file from one whose drive has gone.
    failed_path: Mutex<String>,
}

struct AudioState {
    tx: Mutex<std::sync::mpsc::Sender<AudioCmd>>,
    shared: Arc<AudioShared>,
}

/// Open a file for playback, through our own symphonia source (see
/// `file_decoder`). rodio 0.19's decoder hides the file's length from
/// symphonia, which makes it panic on MP4 audio and refuse to seek in a FLAC
/// without a seek table. rodio's decoder stays as the fallback for anything
/// ours can't open. A panic inside either is caught and returned as an error,
/// so one bad file fails its own track and never takes the audio thread down.
fn open_for_playback(path: &Path) -> Result<Box<dyn rodio::Source<Item = i16> + Send>, String> {
    use rodio::Decoder;
    use std::io::BufReader;
    let p = path.to_path_buf();
    std::panic::catch_unwind(move || -> Result<Box<dyn rodio::Source<Item = i16> + Send>, String> {
        let ours = match file_decoder::FileDecoder::open(&p) {
            Ok(d) => return Ok(Box::new(d)),
            Err(e) => e,
        };
        // rodio cannot open the MP4 family either (it panics), so don't try.
        if has_ext(&p, file_decoder::MP4_AUDIO_EXTS) {
            return Err(ours);
        }
        let f = fs::File::open(&p).map_err(|e| e.to_string())?;
        Decoder::new(BufReader::new(f))
            .map(|d| Box::new(d) as _)
            .map_err(|e| e.to_string())
    })
    .unwrap_or_else(|_| Err("decoder panicked".into()))
}

/// Extract a video file's audio track to a cached WAV via ffmpeg, so the
/// rodio engine can play it (audio-only). Cached by path hash — first play
/// transcodes (~1-3s), later plays reuse the WAV. Returns the WAV path.
fn transcode_video_audio(src: &str, cache_dir: &Path) -> Result<PathBuf, String> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    src.hash(&mut h);
    let out = cache_dir.join(format!("{:016x}.wav", h.finish()));
    if out.exists() && fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false) {
        return Ok(out);
    }
    let status = tools::command("ffmpeg")?
        .args(["-y", "-v", "error", "-i", src, "-vn", "-c:a", "pcm_s16le"])
        .arg(&out)
        .status()
        .map_err(|e| format!("ffmpeg launch failed: {e}"))?;
    if !status.success() {
        let _ = fs::remove_file(&out);
        return Err("ffmpeg failed to extract audio".to_string());
    }
    Ok(out)
}

fn spawn_audio_thread(
    rx: std::sync::mpsc::Receiver<AudioCmd>,
    shared: Arc<AudioShared>,
    spec: Arc<SpectrumShared>,
    cache_dir: PathBuf,
) {
    use rodio::{OutputStream, Sink, Source};
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Duration;

    std::thread::spawn(move || {
        let (_stream, handle) = match OutputStream::try_default() {
            Ok(v) => v,
            Err(e) => {
                eprintln!("audio: no output device: {e}");
                return;
            }
        };
        let mut sink = match Sink::try_new(&handle) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("audio: sink: {e}");
                return;
            }
        };
        let mut volume: f32 = 1.0;
        // True while a track is loaded and expected to play to its end —
        // distinguishes a natural finish (sink empties on its own) from an
        // explicit Stop / replace.
        let mut active = false;

        loop {
            match rx.recv_timeout(Duration::from_millis(150)) {
                Ok(AudioCmd::Play(path)) => {
                    // Video files: extract their audio to a cached WAV first
                    // (rodio is audio-only and can't pick the audio track out
                    // of a video container). Audio files decode directly.
                    let src = if is_video(Path::new(&path)) {
                        match transcode_video_audio(&path, &cache_dir) {
                            Ok(p) => Some(p.to_string_lossy().into_owned()),
                            Err(e) => {
                                eprintln!("audio: video extract {path}: {e}");
                                None
                            }
                        }
                    } else {
                        Some(path.clone())
                    };
                    // Decode first; only stop the current track + swap the sink
                    // if the new file actually loads, so an undecodable file
                    // never kills what's playing. On failure, flag an error so
                    // the frontend skips to the next track.
                    let loaded = src
                        .ok_or_else(|| "no audio".to_string())
                        .and_then(|p| open_for_playback(Path::new(&p)));
                    match loaded {
                        Ok(dec) => {
                            let dur =
                                dec.total_duration().map(|d| d.as_millis() as u64).unwrap_or(0);
                            let channels = dec.channels();
                            spec.sample_rate.store(dec.sample_rate(), Ordering::Relaxed);
                            sink.stop();
                            sink = match Sink::try_new(&handle) {
                                Ok(s) => s,
                                Err(_) => continue,
                            };
                            sink.set_volume(volume);
                            shared.duration_ms.store(dur, Ordering::Relaxed);
                            shared.position_ms.store(0, Ordering::Relaxed);
                            shared.finished.store(false, Ordering::Relaxed);
                            shared.error.store(false, Ordering::Relaxed);
                            // Tap the stream for the Now-playing spectrum.
                            sink.append(SpectrumTap::new(dec, spec.clone(), channels));
                            sink.play();
                            active = true;
                        }
                        Err(e) => {
                            // Keep current playback running; flag for skip.
                            eprintln!("audio: load {path}: {e}");
                            if let Ok(mut f) = shared.failed_path.lock() {
                                *f = path.clone();
                            }
                            shared.error.store(true, Ordering::Relaxed);
                        }
                    }
                }
                Ok(AudioCmd::Pause) => sink.pause(),
                Ok(AudioCmd::Resume) => sink.play(),
                Ok(AudioCmd::Toggle) => {
                    if sink.is_paused() {
                        sink.play()
                    } else {
                        sink.pause()
                    }
                }
                Ok(AudioCmd::Stop) => {
                    sink.stop();
                    active = false;
                    shared.position_ms.store(0, Ordering::Relaxed);
                }
                Ok(AudioCmd::Seek(secs)) => {
                    let _ = sink.try_seek(Duration::from_secs_f64(secs.max(0.0)));
                }
                Ok(AudioCmd::SetVolume(v)) => {
                    volume = v.clamp(0.0, 1.0);
                    sink.set_volume(volume);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }

            // Publish status for the frontend poll.
            shared
                .position_ms
                .store(sink.get_pos().as_millis() as u64, Ordering::Relaxed);
            if active && sink.empty() {
                active = false;
                shared.finished.store(true, Ordering::Relaxed);
                shared.playing.store(false, Ordering::Relaxed);
            } else {
                shared
                    .playing
                    .store(active && !sink.is_paused(), Ordering::Relaxed);
            }
        }
    });
}

fn send(state: &State<AudioState>, cmd: AudioCmd) -> Result<(), String> {
    state
        .tx
        .lock()
        .map_err(|e| e.to_string())?
        .send(cmd)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn audio_play(state: State<AudioState>, path: String) -> Result<(), String> {
    send(&state, AudioCmd::Play(path))
}
#[tauri::command]
fn audio_pause(state: State<AudioState>) -> Result<(), String> {
    send(&state, AudioCmd::Pause)
}
#[tauri::command]
fn audio_resume(state: State<AudioState>) -> Result<(), String> {
    send(&state, AudioCmd::Resume)
}
#[tauri::command]
fn audio_toggle(state: State<AudioState>) -> Result<(), String> {
    send(&state, AudioCmd::Toggle)
}
#[tauri::command]
fn audio_stop(state: State<AudioState>) -> Result<(), String> {
    send(&state, AudioCmd::Stop)
}
#[tauri::command]
fn audio_seek(state: State<AudioState>, seconds: f64) -> Result<(), String> {
    send(&state, AudioCmd::Seek(seconds))
}
#[tauri::command]
fn audio_set_volume(state: State<AudioState>, volume: f32) -> Result<(), String> {
    send(&state, AudioCmd::SetVolume(volume))
}

/// Just the position, for marking a tracklist. Not `audio_status`: reading that
/// clears its error flag, which belongs to the poll.
#[tauri::command]
fn audio_position(state: State<AudioState>) -> u64 {
    state.shared.position_ms.load(Ordering::Relaxed)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AudioStatus {
    position_ms: u64,
    duration_ms: u64,
    playing: bool,
    finished: bool,
    error: bool,
    /// With `error`: the library source the failed file belongs to, when that
    /// source is no longer there (drive ejected or unreadable). The frontend
    /// stops rather than skipping, or it would fail through the whole queue.
    offline_source: Option<String>,
}

#[tauri::command]
fn audio_status(app: AppHandle, state: State<AudioState>) -> AudioStatus {
    let s = &state.shared;
    let error = s.error.swap(false, Ordering::Relaxed);
    let offline_source = if error {
        let failed = s.failed_path.lock().map(|f| f.clone()).unwrap_or_default();
        offline_source_for(&library_sources_for(&app), &failed)
    } else {
        None
    };
    AudioStatus {
        position_ms: s.position_ms.load(Ordering::Relaxed),
        duration_ms: s.duration_ms.load(Ordering::Relaxed),
        playing: s.playing.load(Ordering::Relaxed),
        finished: s.finished.swap(false, Ordering::Relaxed),
        error,
        offline_source,
    }
}

/// The source `path` lives under, if that source is not there right now.
fn offline_source_for(sources: &[LibrarySource], path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    source_for_path(sources, path).filter(|s| !s.exists).map(|s| s.name.clone())
}

// ---- spectrum analysis (Now-playing visualizer) --------------------------
//
// The webview can't analyse the audio: it plays through rodio in Rust (and
// WebKit2GTK mutes Web Audio here anyway), so there's no signal on the page
// to FFT. Instead a `SpectrumTap` Source sits in the rodio chain, mirroring
// each decoded frame (downmixed to mono) into a ring buffer. A dedicated
// thread runs a windowed FFT over the latest window ~30×/s, folds the
// magnitudes into log-spaced bars, and the frontend polls `audio_spectrum`.

const SPEC_WINDOW: usize = 2048; // FFT size (mono samples)
const SPEC_BARS: usize = 28; // output bar count

struct SpectrumRing {
    buf: Vec<f32>,
    pos: usize,
}
impl SpectrumRing {
    fn new() -> Self {
        Self {
            buf: vec![0.0; SPEC_WINDOW],
            pos: 0,
        }
    }
    fn push(&mut self, s: f32) {
        self.buf[self.pos] = s;
        self.pos = (self.pos + 1) % SPEC_WINDOW;
    }
    /// Copy the window in chronological order (oldest → newest) into `out`.
    fn snapshot(&self, out: &mut [f32]) {
        let n = self.buf.len();
        for (i, slot) in out.iter_mut().enumerate().take(n) {
            *slot = self.buf[(self.pos + i) % n];
        }
    }
}

struct SpectrumShared {
    ring: Mutex<SpectrumRing>,
    /// Latest computed bar magnitudes (0..1); read by the frontend poll.
    bars: Mutex<Vec<f32>>,
    sample_rate: AtomicU32,
    /// Monotonic count of mono samples written. The analysis thread watches
    /// it to tell playing from paused/stopped and decay the bars to rest.
    written: AtomicU64,
}
impl SpectrumShared {
    fn new() -> Self {
        Self {
            ring: Mutex::new(SpectrumRing::new()),
            bars: Mutex::new(vec![0.0; SPEC_BARS]),
            sample_rate: AtomicU32::new(44_100),
            written: AtomicU64::new(0),
        }
    }
}

/// A passthrough rodio `Source` that mirrors the samples it forwards (one
/// mono value per frame) into the spectrum ring, flushed in small batches to
/// keep lock traffic off the per-sample hot path.
struct SpectrumTap<S> {
    inner: S,
    spec: Arc<SpectrumShared>,
    channels: u16,
    acc: f32,
    ch_i: u16,
    batch: Vec<f32>,
}
impl<S> SpectrumTap<S> {
    fn new(inner: S, spec: Arc<SpectrumShared>, channels: u16) -> Self {
        Self {
            inner,
            spec,
            channels: channels.max(1),
            acc: 0.0,
            ch_i: 0,
            batch: Vec::with_capacity(256),
        }
    }
    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        if let Ok(mut ring) = self.spec.ring.lock() {
            for &s in &self.batch {
                ring.push(s);
            }
        }
        self.spec
            .written
            .fetch_add(self.batch.len() as u64, Ordering::Relaxed);
        self.batch.clear();
    }
}
impl<S: Iterator<Item = i16>> Iterator for SpectrumTap<S> {
    type Item = i16;
    fn next(&mut self) -> Option<i16> {
        let s = self.inner.next();
        match s {
            Some(v) => {
                self.acc += v as f32 / 32_768.0;
                self.ch_i += 1;
                if self.ch_i >= self.channels {
                    self.batch.push(self.acc / self.channels as f32);
                    self.acc = 0.0;
                    self.ch_i = 0;
                    if self.batch.len() >= 256 {
                        self.flush();
                    }
                }
            }
            None => self.flush(),
        }
        s
    }
}
impl<S: rodio::Source<Item = i16>> rodio::Source for SpectrumTap<S> {
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }
    fn channels(&self) -> u16 {
        self.inner.channels()
    }
    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        self.inner.total_duration()
    }
    fn try_seek(&mut self, pos: std::time::Duration) -> Result<(), rodio::source::SeekError> {
        self.inner.try_seek(pos)
    }
}

fn spawn_spectrum_thread(spec: Arc<SpectrumShared>) {
    use rustfft::{num_complex::Complex, FftPlanner};
    use std::time::Duration;

    std::thread::spawn(move || {
        let fft = FftPlanner::<f32>::new().plan_fft_forward(SPEC_WINDOW);
        // Hann window to tame spectral leakage.
        let hann: Vec<f32> = (0..SPEC_WINDOW)
            .map(|i| {
                let x = std::f32::consts::PI * i as f32 / (SPEC_WINDOW as f32 - 1.0);
                x.sin().powi(2)
            })
            .collect();
        let mut scratch = vec![0.0f32; SPEC_WINDOW];
        let mut buf = vec![Complex::<f32>::new(0.0, 0.0); SPEC_WINDOW];
        let mut bars = vec![0.0f32; SPEC_BARS];
        let mut last_written = 0u64;
        // After a stretch with no new samples (paused / stopped / nothing
        // loaded) the thread backs off to a slow idle tick so it isn't waking
        // ~30×/s for nothing; it snaps back to 30fps as soon as samples flow.
        let mut idle_ticks = 0u32;
        let nyq = SPEC_WINDOW / 2;

        loop {
            let nap = if idle_ticks > 15 { 150 } else { 33 };
            std::thread::sleep(Duration::from_millis(nap));
            let written = spec.written.load(Ordering::Relaxed);
            let advancing = written != last_written;
            last_written = written;

            if advancing {
                idle_ticks = 0;
                if let Ok(ring) = spec.ring.lock() {
                    ring.snapshot(&mut scratch);
                }
                let sr = spec.sample_rate.load(Ordering::Relaxed).max(8_000) as f32;
                for i in 0..SPEC_WINDOW {
                    buf[i] = Complex::new(scratch[i] * hann[i], 0.0);
                }
                fft.process(&mut buf);

                // Fold magnitudes into log-spaced bars across ~40Hz..16kHz.
                let fmin = 40.0f32;
                let fmax = (sr / 2.0).min(16_000.0);
                for (b, bar) in bars.iter_mut().enumerate() {
                    let f0 = fmin * (fmax / fmin).powf(b as f32 / SPEC_BARS as f32);
                    let f1 = fmin * (fmax / fmin).powf((b + 1) as f32 / SPEC_BARS as f32);
                    let k0 = ((f0 / sr * SPEC_WINDOW as f32) as usize).min(nyq);
                    let k1 = (((f1 / sr * SPEC_WINDOW as f32) as usize).max(k0 + 1)).min(nyq);
                    let mut sum = 0.0f32;
                    for c in &buf[k0..k1] {
                        sum += c.norm();
                    }
                    let mag = sum / ((k1 - k0) as f32) / (SPEC_WINDOW as f32 * 0.5);
                    // dB scale, mapped from a -60..0 dB floor into 0..1.
                    let db = 20.0 * (mag + 1e-6).log10();
                    let norm = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
                    // Fast attack, slow decay reads as lively but not jittery.
                    if norm > *bar {
                        *bar = norm;
                    } else {
                        *bar += (norm - *bar) * 0.35;
                    }
                }
            } else {
                // Paused / stopped — let the bars settle to rest, and count
                // toward the idle back-off.
                idle_ticks = idle_ticks.saturating_add(1);
                for bar in bars.iter_mut() {
                    *bar *= 0.85;
                }
            }

            if let Ok(mut out) = spec.bars.lock() {
                out.clone_from_slice(&bars);
            }
        }
    });
}

#[tauri::command]
fn audio_spectrum(spec: State<Arc<SpectrumShared>>) -> Vec<f32> {
    spec.bars.lock().map(|b| b.clone()).unwrap_or_default()
}

// --- loopback media server ------------------------------------------------
// WebKit2GTK can't play local media over app URI schemes (asset:// →
// MediaError 4), so the webview <video> element streams from a tiny
// 127.0.0.1 HTTP server with Range support instead. Loopback-only and it
// only serves existing files the suite recognises as media.

/// Base URL of the loopback media server (`http://127.0.0.1:<port>`).
struct MediaServer {
    base: String,
}

#[tauri::command]
fn media_base(server: State<MediaServer>) -> String {
    server.base.clone()
}

fn content_type_for(p: &Path) -> &'static str {
    match p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "ogv" => "video/ogg",
        _ => "application/octet-stream",
    }
}

/// Parse a `bytes=start-end` range against a known length. Supports an open
/// end (`start-`) and a suffix range (`-N` = last N bytes).
fn parse_range(header: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    if start_s.is_empty() {
        let n: u64 = end_s.parse().ok()?;
        if n == 0 {
            return None;
        }
        return Some((len.saturating_sub(n), len - 1));
    }
    let start: u64 = start_s.parse().ok()?;
    let end = if end_s.is_empty() {
        len - 1
    } else {
        end_s.parse::<u64>().ok()?.min(len - 1)
    };
    if start > end {
        return None;
    }
    Some((start, end))
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes())
        .expect("static header")
}

fn serve_media(req: tiny_http::Request) -> std::io::Result<()> {
    // Pull the `path` query parameter and percent-decode it.
    let url = req.url().to_string();
    let query = url.splitn(2, '?').nth(1).unwrap_or("");
    let raw = query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == "path").then_some(v)
    });
    let path = match raw {
        Some(v) => PathBuf::from(
            percent_encoding::percent_decode_str(v)
                .decode_utf8_lossy()
                .into_owned(),
        ),
        None => return req.respond(tiny_http::Response::empty(400)),
    };
    if !path.is_file() || !is_media(&path) {
        return req.respond(tiny_http::Response::empty(404));
    }

    let mut file = fs::File::open(&path)?;
    let len = file.metadata()?.len();
    let ctype = content_type_for(&path);
    let range = req
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .map(|h| h.value.as_str().to_string());

    let mut headers = vec![
        header("Content-Type", ctype),
        header("Accept-Ranges", "bytes"),
        header("Access-Control-Allow-Origin", "*"),
        header("Cache-Control", "no-store"),
    ];

    match range.and_then(|r| parse_range(&r, len)) {
        Some((start, end)) => {
            let chunk = end - start + 1;
            file.seek(SeekFrom::Start(start))?;
            headers.push(header(
                "Content-Range",
                &format!("bytes {start}-{end}/{len}"),
            ));
            let resp = tiny_http::Response::new(
                tiny_http::StatusCode(206),
                headers,
                file.take(chunk),
                Some(chunk as usize),
                None,
            );
            req.respond(resp)
        }
        None => {
            let resp = tiny_http::Response::new(
                tiny_http::StatusCode(200),
                headers,
                file,
                Some(len as usize),
                None,
            );
            req.respond(resp)
        }
    }
}

/// Bind the loopback server on an ephemeral port and serve in a background
/// thread. Returns the bound port.
fn spawn_media_server() -> std::io::Result<u16> {
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .unwrap_or(0);
    std::thread::spawn(move || {
        for req in server.incoming_requests() {
            if let Err(e) = serve_media(req) {
                eprintln!("media server error: {e}");
            }
        }
    });
    Ok(port)
}

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_player);

/// The window talks to the phone's player directly; this only makes it known.
#[cfg(mobile)]
fn phone_player<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let plugin = tauri::plugin::Builder::new("player");
    #[cfg(target_os = "ios")]
    let plugin = plugin.js_init_script(moved::for_window(&ios_folder().to_string_lossy()));
    plugin
        .setup(|_app, api| {
            #[cfg(target_os = "android")]
            api.register_android_plugin("uk.fizx.nplay", "PlayerPlugin")?;
            #[cfg(target_os = "ios")]
            api.register_ios_plugin(init_plugin_player)?;
            Ok(())
        })
        .build()
}

/// Correct the library if iOS has moved nplay's folder since last time.
#[cfg(target_os = "ios")]
fn follow_folder(app: &AppHandle) -> Result<(), String> {
    let (note, now) = (app_data_dir(app)?.join("folder.txt"), ios_folder().to_string_lossy().into_owned());
    let was = fs::read_to_string(&note).unwrap_or_default();
    if was == now {
        return Ok(());
    }
    if !was.is_empty() {
        let n = moved::follow(&open(app)?, &was, &now).map_err(|e| e.to_string())?;
        println!("nplay's folder has moved: {n} paths corrected");
    }
    fs::write(&note, now).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(mobile)]
    let builder = builder.plugin(phone_player());
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Android has no home folder: the suite's files go in the app's own.
            #[cfg(target_os = "android")]
            std::env::set_var("HOME", app_data_dir(app.handle())?);
            #[cfg(target_os = "ios")]
            follow_folder(app.handle())?;

            // Cache dir for ffmpeg-extracted video audio (disposable).
            let cache = app
                .path()
                .app_cache_dir()
                .map(|d| d.join("videoaudio"))
                .unwrap_or_else(|_| std::env::temp_dir().join("nplay-videoaudio"));
            let _ = fs::create_dir_all(&cache);
            let (tx, rx) = std::sync::mpsc::channel::<AudioCmd>();
            let shared = Arc::new(AudioShared::default());
            let spectrum = Arc::new(SpectrumShared::new());
            // On a phone its own player does this (Player.kt, and on iOS
            // Player.swift): it has to go on with the screen off.
            #[cfg(mobile)]
            drop((rx, cache));
            #[cfg(not(mobile))]
            spawn_audio_thread(rx, shared.clone(), spectrum.clone(), cache);
            spawn_spectrum_thread(spectrum.clone());
            app.manage(AudioState {
                tx: Mutex::new(tx),
                shared,
            });
            app.manage(spectrum);

            // Loopback server for webview <video> playback of local media.
            let media_port = spawn_media_server()?;
            app.manage(MediaServer {
                base: format!("http://127.0.0.1:{media_port}"),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_music_root,
            library_sources,
            library_collections,
            scan_library,
            list_albums,
            list_elsewhere,
            list_album_tracks,
            resolve_tracks,
            library_stats,
            list_all_tracks,
            refresh_catalogue,
            list_labels,
            read_text_file,
            write_text_file,
            track_lyrics,
            save_track_lyrics,
            track_ndj,
            save_track_ndj,
            cue_marks,
            set_cue_star,
            list_stars,
            save_listening,
            phone_follows,
            phone_look,
            phone_sync,
            phone_stop,
            wifi_pair,
            wifi_forget,
            wifi_wait,
            wifi_close,
            share_leave,
            share_take,
            share_look,
            share_send,
            share_send_discography,
            share_ask_for_scan,
            own_playlists,
            keep_playlist,
            save_discography,
            load_discography,
            load_listening,
            device_name,
            set_star,
            unplaced_stars,
            sound_shape,
            default_playlist_dir,
            library_db_path,
            track_bpm,
            library_health,
            acknowledge_files,
            audio_play,
            audio_pause,
            audio_resume,
            audio_toggle,
            audio_stop,
            audio_seek,
            audio_set_volume,
            audio_status,
            audio_position,
            audio_spectrum,
            media_base
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod collection_tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(place::SCHEMA).unwrap();
        c.execute_batch(
            "ALTER TABLE albums ADD COLUMN label TEXT;
             ALTER TABLE albums ADD COLUMN catalog TEXT;
             ALTER TABLE albums ADD COLUMN collections TEXT;
             INSERT INTO albums (artist, album, dir) VALUES
               ('B12', 'MOA055', '/m/B12/MOA055'), ('A', 'B', '/m/A/B');",
        )
        .unwrap();
        c
    }

    fn held(c: &Connection, dir: &str) -> Option<String> {
        c.query_row("SELECT collections FROM albums WHERE dir = ?1", params![dir], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn collections_join_by_folder_and_are_replaced_whole() {
        let c = db();
        let full = r##"{"collections":[{"id":2,"name":"Apple Music","color":"#fa2d48"},{"id":8,"name":"Móatún 7"}],
            "releases":[{"dir":"/m/B12/MOA055","collections":[2,8]},{"dir":"/m/A/B"}]}"##;
        assert_eq!(apply_catalogue_json(&c, full, &[]).unwrap(), 2);
        assert_eq!(held(&c, "/m/B12/MOA055").as_deref(), Some("[2,8]"));
        assert_eq!(held(&c, "/m/A/B"), None);
        let names: Vec<String> = collections_from(&c).into_iter().map(|x| x.name).collect();
        assert_eq!(names, ["Apple Music", "Móatún 7"]);
        let colors: Vec<_> = collections_from(&c).into_iter().map(|x| x.color).collect();
        assert_eq!(colors, [Some("#fa2d48".to_string()), None]);

        // Taken out of everything, and the release gone from ndisc.
        apply_catalogue_json(&c, r#"{"collections":[],"releases":[]}"#, &[]).unwrap();
        assert_eq!(held(&c, "/m/B12/MOA055"), None);
        assert!(collections_from(&c).is_empty());
    }

    #[test]
    fn a_folder_spelled_another_way_still_joins() {
        let c = db();
        // ndisc's name decomposed (o + U+0308), ours composed; and a case change.
        c.execute_batch(
            "INSERT INTO albums (artist, album, dir) VALUES
               ('Bj\u{f6}rk', 'Homogenic', '/m/Bj\u{f6}rk/Homogenic'), ('N', '#6', '/m/NISEN/#6');",
        )
        .unwrap();
        let json = "{\"collections\":[{\"id\":3,\"name\":\"Apple Music\"}],\"releases\":[\
            {\"dir\":\"/m/Bjo\u{308}rk/Homogenic\",\"collections\":[3]},\
            {\"dir\":\"/m/Nisen/#6\",\"collections\":[3]}]}";
        assert_eq!(apply_catalogue_json(&c, json, &[]).unwrap(), 2);
        assert_eq!(held(&c, "/m/Bj\u{f6}rk/Homogenic").as_deref(), Some("[3]"));
        assert_eq!(held(&c, "/m/NISEN/#6").as_deref(), Some("[3]"));
    }

    #[test]
    fn folders_that_differ_only_by_case_are_not_mixed_up() {
        let c = db();
        c.execute_batch(
            "INSERT INTO albums (artist, album, dir) VALUES
               ('X', 'Y', '/m/X/Y'), ('x', 'y', '/m/x/y'), ('a', 'b', '/m/a/b');",
        )
        .unwrap();
        let json = r#"{"releases":[{"dir":"/m/X/y","collections":[1]},
            {"dir":"/m/A/B","collections":[2]},{"dir":"/m/a/B","collections":[3]}]}"#;
        // /m/X/y fits two albums, so neither. /m/A/B is exact, and /m/a/b is
        // left for the other spelling.
        assert_eq!(apply_catalogue_json(&c, json, &[]).unwrap(), 2);
        assert_eq!(held(&c, "/m/X/Y"), None);
        assert_eq!(held(&c, "/m/x/y"), None);
        assert_eq!(held(&c, "/m/A/B").as_deref(), Some("[2]"));
        assert_eq!(held(&c, "/m/a/b").as_deref(), Some("[3]"));
    }

    #[test]
    fn an_older_ndisc_file_means_no_collections() {
        let c = db();
        let old = r#"{"version":2,"releases":[{"dir":"/m/A/B","label":"X"}]}"#;
        assert_eq!(apply_catalogue_json(&c, old, &[]).unwrap(), 1);
        assert!(collections_from(&c).is_empty());
    }
}

#[cfg(test)]
mod library_source_tests {
    use super::*;

    fn m(json: &str) -> SuiteRootsManifest {
        serde_json::from_str(json).unwrap()
    }

    const LIVE: &str = r#"{"version":1,"roots":{
        "music":       {"type":"source","paths":["/data/music"]},
        "music_clips": {"type":"output","paths":["/data/music_clips"],"mirrorOf":"music"},
        "music_mixes": {"type":"source","paths":["/data/music_mixes"],"collection":"Mixes"}
    }}"#;

    #[test]
    fn main_first_then_other_sources_never_outputs() {
        let s = library_sources_from("/data/music", &m(LIVE));
        let got: Vec<(&str, &str, bool)> =
            s.iter().map(|x| (x.name.as_str(), x.path.as_str(), x.primary)).collect();
        assert_eq!(got, vec![("music", "/data/music", true), ("music_mixes", "/data/music_mixes", false)]);
    }

    #[test]
    fn no_roots_json_is_the_main_library_alone() {
        let s = library_sources_from("/media/x", &SuiteRootsManifest::default());
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].name, "music");
        assert!(s[0].primary);
    }

    #[test]
    fn a_nested_source_is_not_walked_twice() {
        let s = library_sources_from(
            "/data/music",
            &m(r#"{"roots":{"inner":{"type":"source","paths":["/data/music/Live"]}}}"#),
        );
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn paths_resolve_to_their_source_component_wise() {
        let s = library_sources_from("/data/music", &m(LIVE));
        let at = |p: &str| source_for_path(&s, p).map(|x| x.name.as_str());
        assert_eq!(at("/data/music_mixes/SDEM/AMKS_live/a.mp3"), Some("music_mixes"));
        assert_eq!(at("/data/music/SDEM/Vortices/a.flac"), Some("music"));
        assert_eq!(at("/elsewhere/a.flac"), None);
    }

    #[test]
    fn a_source_that_walks_to_nothing_keeps_its_albums() {
        let indexed: HashMap<String, i64> =
            [("music".to_string(), 1400), ("music_apple".to_string(), 1322)].into();
        let found = vec![
            ("music".to_string(), 5200),
            ("music_apple".to_string(), 0),
            ("music_new".to_string(), 0),
        ];
        // Apple: empty walk, albums indexed -> kept. A new, empty source has
        // nothing to lose, so it is scanned as usual.
        assert_eq!(emptied_sources(&found, &indexed), vec!["music_apple".to_string()]);
        let found = vec![("music".to_string(), 5200), ("music_apple".to_string(), 4769)];
        assert!(emptied_sources(&found, &indexed).is_empty());
    }

    #[test]
    fn a_missing_or_unreadable_folder_is_not_there() {
        assert!(!source_readable(Path::new("/no/such/nplay/folder")));
        let tmp = std::env::temp_dir();
        assert!(source_readable(&tmp));
        let s = library_sources_from(
            tmp.to_str().unwrap(),
            &m(r#"{"roots":{"apple":{"type":"source","paths":["/no/such/Volume/Music"]}}}"#),
        );
        assert!(s[0].exists);
        assert!(!s[1].exists);
    }

    #[test]
    fn a_failed_track_names_its_source_only_when_that_source_is_gone() {
        let tmp = std::env::temp_dir();
        let main = tmp.to_str().unwrap().to_string();
        let s = library_sources_from(
            &main,
            &m(r#"{"roots":{"apple":{"type":"source","paths":["/no/such/Volume/Music"]}}}"#),
        );
        assert_eq!(
            offline_source_for(&s, "/no/such/Volume/Music/A/B/01 x.m4a"),
            Some("apple".to_string())
        );
        // A broken file in a library that is there is just skipped.
        assert_eq!(offline_source_for(&s, &format!("{main}/A/B/01 x.flac")), None);
        assert_eq!(offline_source_for(&s, "/elsewhere/a.flac"), None);
        assert_eq!(offline_source_for(&s, ""), None);
    }

    #[test]
    fn an_album_takes_its_cover_from_the_sources_cover_tree() {
        let base = std::env::temp_dir().join(format!("nplay-cover-tree-{}", std::process::id()));
        let lib = base.join("lib");
        let tree = base.join("covers");
        fs::create_dir_all(lib.join("Artist/Album")).unwrap();
        fs::create_dir_all(tree.join("Artist/Album")).unwrap();
        fs::write(tree.join("Artist/Album/cover.jpg"), b"x").unwrap();
        let s = library_sources_from(
            "/data/music",
            &m(&format!(
                r#"{{"roots":{{"apple":{{"type":"source","paths":["{}"],"covers":"{}"}}}}}}"#,
                lib.display(),
                tree.display()
            )),
        );
        let apple = &s[1];
        assert_eq!(apple.covers.as_deref(), Some(tree.to_str().unwrap()));
        assert_eq!(
            cover_from_tree(apple, &lib.join("Artist/Album")),
            Some(tree.join("Artist/Album/cover.jpg"))
        );
        // No cover in the tree, a folder outside the source, or no tree at all.
        assert_eq!(cover_from_tree(apple, &lib.join("Artist/Other")), None);
        assert_eq!(cover_from_tree(apple, Path::new("/elsewhere/Artist/Album")), None);
        assert_eq!(cover_from_tree(&s[0], &lib.join("Artist/Album")), None);
        let _ = fs::remove_dir_all(&base);
    }

    /// Decode a real file the way playback does: open, decode, seek, read.
    /// Needs a file, so it is ignored by default; point it at one with
    /// `NPLAY_TEST_AUDIO=/path/to/track.m4a cargo test --lib -- --ignored decodes_`.
    #[test]
    #[ignore]
    fn decodes_a_real_file_like_playback() {
        use rodio::Source;
        let Ok(path) = std::env::var("NPLAY_TEST_AUDIO") else {
            panic!("set NPLAY_TEST_AUDIO to an audio file");
        };
        let meta = read_meta(Path::new(&path));
        println!(
            "tags: codec={:?} rate={:?} duration={:?} playable={}",
            meta.codec, meta.sample_rate, meta.duration, meta.playable
        );
        assert!(meta.playable);
        let mut dec = open_for_playback(Path::new(&path)).expect("decode");
        println!(
            "decoder: {} Hz, {} ch, duration {:?}",
            dec.sample_rate(),
            dec.channels(),
            dec.total_duration()
        );
        // Ten seconds in, or halfway through a shorter file; a tenth of a
        // second of audio either side.
        let total = dec.total_duration().unwrap_or(std::time::Duration::from_secs(20));
        let to = total.min(std::time::Duration::from_secs(20)) / 2;
        let n = (dec.sample_rate() as usize * dec.channels() as usize) / 10;
        let head: Vec<i16> = dec.by_ref().take(n).collect();
        assert_eq!(head.len(), n, "too few samples at the start");
        dec.try_seek(to).expect("seek");
        let after: Vec<i16> = dec.by_ref().take(n).collect();
        assert_eq!(after.len(), n, "too few samples after seeking");
        assert!(after.iter().any(|&x| x != 0), "silence after seeking");
    }
}
