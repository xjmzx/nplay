//! "My listening": stars, mix tracklists and chosen playlists in one file, to
//! carry to one's own other devices (docs/my-listening.md). Loading merges, and
//! never takes an absence for a deletion. The rules are in merge.rs.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::merge::{compare, empty_ndj, merge_ndj, same_ndj, timed, Step, Version, Why, PAST};
use crate::owned::normalize_field;
use crate::relink::{self, Entry};
use crate::{decode_text, map_track_row, ndj_file, stars, write_ndj, TrackRow, LYRICS_MAX_BYTES, TRACK_COLUMNS};

pub const SCHEMA: &str = "
-- Every text of a tracklist or playlist that was saved or loaded, by version.
CREATE TABLE IF NOT EXISTS listening_versions (
  id    TEXT PRIMARY KEY,
  after TEXT NOT NULL,
  text  TEXT NOT NULL,
  at    INTEGER NOT NULL DEFAULT (strftime('%s','now'))
);
-- The version each is at, and the file's own text then: while that is the same,
-- it has not been changed here.
CREATE TABLE IF NOT EXISTS listening_heads (
  kind  TEXT NOT NULL,
  key   TEXT NOT NULL,
  id    TEXT NOT NULL,
  local TEXT NOT NULL,
  PRIMARY KEY (kind, key)
);
-- Tracklists of mixes that aren't here, kept until they are, and passed on.
CREATE TABLE IF NOT EXISTS listening_held (
  key  TEXT PRIMARY KEY,
  list TEXT NOT NULL
);
";

const KIND: &str = "nplay-listening";
const FORMAT: u32 = 1;
/// Two copies of a mix further apart than this are different edits: the times
/// of one are wrong for the other.
const SAME_MIX: f64 = 2.0;

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct File {
    kind: String,
    version: u32,
    #[serde(default)]
    saved_at: i64,
    /// Whose it is: ndisc's id for the discography.
    #[serde(default)]
    discography: Option<String>,
    #[serde(default)]
    stars: Vec<stars::Said>,
    #[serde(default)]
    tracklists: Vec<Tracklist>,
    #[serde(default)]
    playlists: Vec<Playlist>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Tracklist {
    /// The mix by its names and length, never its path.
    mix: Entry,
    #[serde(flatten)]
    at: Version,
    #[serde(default)]
    past: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Playlist {
    name: String,
    /// The text is its entries, as JSON.
    #[serde(flatten)]
    at: Version,
    #[serde(default)]
    past: BTreeMap<String, String>,
}

/// A playlist file chosen to travel, as read by the window.
#[derive(Deserialize, Clone, Debug)]
pub struct Chosen {
    pub path: String,
    /// The file as it is, to see whether it changed.
    pub text: String,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Same,
    /// The file's copy is older.
    Older,
    New,
    Updated,
    /// Both changed, and both sets of changes are in it now.
    Merged,
    /// The mix isn't on this device. Kept until it is.
    Waiting,
    /// Here the mix has another length, so the times would be wrong.
    OtherEdit,
    Ask,
    /// A playlist changed on both: theirs is put beside this one.
    Beside,
    Failed,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub key: String,
    pub name: String,
    pub what: What,
    pub why: Option<Why>,
    /// Tracks with a time and all tracks, here and in the file.
    pub mine: Option<(usize, usize)>,
    pub theirs: Option<(usize, usize)>,
    pub error: Option<String>,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub saved_at: i64,
    pub stars: stars::Merged,
    pub tracklists: Vec<Item>,
    pub playlists: Vec<Item>,
    /// Where the playlists that arrived were written.
    pub playlist_paths: Vec<String>,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub stars: usize,
    /// Stars on unknown tracks, which have no name to travel by.
    pub stars_left: usize,
    pub tracklists: usize,
    pub playlists: usize,
}

/// Where a load may write, besides beside the mixes.
pub struct Places {
    /// What a load replaces is put here first.
    pub replaced: PathBuf,
    pub playlists: PathBuf,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Run {
    /// Say what would happen, and change nothing.
    Preview,
    Apply,
    /// After a scan: only give mixes that turned up the tracklist kept for them.
    Arrived,
}

fn sql(e: rusqlite::Error) -> String {
    e.to_string()
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// --- Versions ----------------------------------------------------------------

fn version(conn: &Connection, id: &str) -> Result<Option<Version>, String> {
    conn.query_row("SELECT after, text FROM listening_versions WHERE id = ?1", [id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })
    .optional()
    .map_err(sql)
    .map(|v| v.map(|(after, text)| Version { id: id.into(), after: serde_json::from_str(&after).unwrap_or_default(), text }))
}

fn remember(conn: &Connection, v: &Version) -> Result<(), String> {
    let after = serde_json::to_string(&v.after).map_err(|e| e.to_string())?;
    conn.execute("INSERT OR IGNORE INTO listening_versions (id, after, text) VALUES (?1, ?2, ?3)", params![v.id, after, v.text])
        .map(|_| ())
        .map_err(sql)
}

fn set_head(conn: &Connection, kind: &str, key: &str, v: &Version, local: &str) -> Result<(), String> {
    remember(conn, v)?;
    conn.execute("INSERT OR REPLACE INTO listening_heads (kind, key, id, local) VALUES (?1, ?2, ?3, ?4)", params![kind, key, v.id, local])
        .map(|_| ())
        .map_err(sql)
}

/// The version a local file is at: the last one while it is unchanged, else a
/// new one that follows it. `text` is what would travel.
fn at_now(
    conn: &Connection,
    kind: &str,
    key: &str,
    local: &str,
    same: fn(&str, &str) -> bool,
    text: impl FnOnce() -> Result<String, String>,
) -> Result<Version, String> {
    let head: Option<(String, String)> = conn
        .query_row("SELECT id, local FROM listening_heads WHERE kind = ?1 AND key = ?2", [kind, key], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(sql)?;
    let was = match &head {
        Some((id, _)) => version(conn, id)?,
        None => None,
    };
    match (head, was) {
        (Some((_, seen)), Some(v)) if seen == local => Ok(v),
        (_, was) => {
            let text = text()?;
            let v = match was {
                Some(v) if same(&v.text, &text) => v,
                Some(v) => v.then(&text),
                None => Version::first(&text),
            };
            set_head(conn, kind, key, &v, local)?;
            Ok(v)
        }
    }
}

fn past_of(conn: &Connection, v: &Version) -> Result<BTreeMap<String, String>, String> {
    let mut past = BTreeMap::new();
    for id in v.after.iter().rev().take(PAST) {
        if let Some(p) = version(conn, id)? {
            past.insert(p.id, p.text);
        }
    }
    Ok(past)
}

// --- Tracklists --------------------------------------------------------------

fn entry_of(t: &TrackRow) -> Entry {
    Entry {
        path: String::new(),
        title: t.title.clone(),
        artist: Some(t.artist.clone()),
        album: Some(t.album.clone()),
        track_no: t.track_no,
        disc_no: t.disc_no,
        duration: t.duration,
    }
}

/// What tells one mix from another on this device; never sent.
fn key_of(e: &Entry) -> String {
    let n = |s: &str| Some(normalize_field(s)).filter(|n| !n.is_empty()).unwrap_or_else(|| s.trim().to_lowercase());
    let o = |s: &Option<String>| n(s.as_deref().unwrap_or(""));
    format!("{}|{}|{}|{:?}|{:?}", o(&e.artist), o(&e.album), n(&e.title), e.disc_no, e.track_no)
}

fn mix_name(e: &Entry) -> String {
    match e.artist.as_deref().filter(|a| !a.is_empty()) {
        Some(a) => format!("{a} - {}", e.title),
        None => e.title.clone(),
    }
}

fn read_ndj(track: &Path) -> Result<Option<String>, String> {
    let side = ndj_file(track);
    match fs::metadata(&side) {
        Ok(m) if m.is_file() && m.len() <= LYRICS_MAX_BYTES => {}
        _ => return Ok(None),
    }
    fs::read(&side).map(|b| Some(decode_text(&b))).map_err(|e| format!("{}: {e}", side.display()))
}

fn held(conn: &Connection) -> Result<Vec<(String, Tracklist)>, String> {
    let mut stmt = conn.prepare("SELECT key, list FROM listening_held ORDER BY key").map_err(sql)?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(sql)?;
    rows.map(|r| r.map_err(sql).and_then(|(k, l)| Ok((k, serde_json::from_str(&l).map_err(|e| e.to_string())?)))).collect()
}

/// Keep a tracklist whose mix isn't here, unless the one kept already is newer.
fn hold(conn: &Connection, key: &str, list: &Tracklist) -> Result<(), String> {
    let kept = held(conn)?.into_iter().find(|(k, _)| k == key);
    if kept.is_some_and(|(_, k)| k.at.after.contains(&list.at.id)) {
        return Ok(());
    }
    let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
    conn.execute("INSERT OR REPLACE INTO listening_held (key, list) VALUES (?1, ?2)", params![key, json]).map(|_| ()).map_err(sql)
}

/// Every mix here with a tracklist beside it, each name once.
fn tracklists_here(conn: &Connection) -> Result<Vec<(String, TrackRow, String)>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {TRACK_COLUMNS} FROM tracks t JOIN albums a ON a.id = t.album_id ORDER BY t.path"))
        .map_err(sql)?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in stmt.query_map([], map_track_row).map_err(sql)? {
        let t = t.map_err(sql)?;
        let Some(text) = read_ndj(Path::new(&t.path))? else { continue };
        let key = key_of(&entry_of(&t));
        if !empty_ndj(&text) && seen.insert(key.clone()) {
            out.push((key, t, text));
        }
    }
    Ok(out)
}

// --- Playlists ---------------------------------------------------------------

fn playlist_name(path: &str) -> String {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let cut = file.len().saturating_sub(5);
    if file.is_char_boundary(cut) && file[cut..].eq_ignore_ascii_case(".xspf") { &file[..cut] } else { file }.to_string()
}

/// A file name made of a name from elsewhere: it can't leave the folder.
fn safe_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let s = s.trim().trim_start_matches('.').trim().to_string();
    if s.is_empty() { "Playlist".into() } else { s }
}

fn entries(text: &str) -> Vec<Entry> {
    serde_json::from_str(text).unwrap_or_default()
}

/// The same tracks in the same order. Each device spells them as its own files do.
fn same_playlist(a: &str, b: &str) -> bool {
    let names = |t: &str| {
        entries(t)
            .iter()
            .map(|e| match e.title.trim() {
                "" => e.path.to_lowercase(),
                t => format!("{}|{}", normalize_field(e.artist.as_deref().unwrap_or("")), normalize_field(t)),
            })
            .collect::<Vec<_>>()
    };
    names(a) == names(b)
}

/// The entries by name. One with no names, and not here, keeps the end of its
/// path, which may still say artist, album and title.
fn by_name(conn: &Connection, list: &[Entry]) -> Result<String, String> {
    let found = relink::find(conn, list).map_err(sql)?;
    let named: Vec<Entry> = list
        .iter()
        .zip(found)
        .map(|(e, t)| match t {
            Some(t) => entry_of(&t),
            None => {
                let parts: Vec<&str> = e.path.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
                let told = !e.title.is_empty() && e.artist.is_some() && e.album.is_some();
                let path = if told { String::new() } else { parts[parts.len().saturating_sub(3)..].join("/") };
                Entry { path, ..e.clone() }
            }
        })
        .collect();
    serde_json::to_string(&named).map_err(|e| e.to_string())
}

/// The playlist as a file for this device. A track that isn't here keeps its
/// names, and is found once it is.
fn xspf(conn: &Connection, name: &str, list: &[Entry]) -> Result<String, String> {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    const PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let found = relink::find(conn, list).map_err(sql)?;
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<playlist version=\"1\" xmlns=\"http://xspf.org/ns/0/\">\n  <title>{}</title>\n  <trackList>\n",
        esc(name)
    );
    for (e, t) in list.iter().zip(found) {
        let (path, e) = match t {
            Some(t) => (t.path.clone(), entry_of(&t)),
            None if !e.path.is_empty() => (e.path.clone(), e.clone()),
            None => {
                let part = |s: &Option<String>| safe_name(s.as_deref().unwrap_or("Unknown"));
                (format!("{}/{}/{}", part(&e.artist), part(&e.album), safe_name(&e.title)), e.clone())
            }
        };
        out.push_str(&format!("    <track>\n      <location>{}</location>\n", utf8_percent_encode(&path, PATH)));
        let mut tag = |name: &str, v: Option<String>| {
            if let Some(v) = v.filter(|v| !v.is_empty()) {
                out.push_str(&format!("      <{name}>{}</{name}>\n", esc(&v)));
            }
        };
        tag("title", Some(e.title));
        tag("creator", e.artist);
        tag("album", e.album);
        tag("trackNum", e.track_no.filter(|n| *n > 0).map(|n| n.to_string()));
        tag("duration", e.duration.map(|d| ((d * 1000.0).round() as i64).to_string()));
        out.push_str("    </track>\n");
    }
    out.push_str("  </trackList>\n</playlist>\n");
    Ok(out)
}

/// Temp file and rename, so that a crash leaves the old one or the new one.
pub fn write_whole(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, path)).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

/// A path in `dir` that nothing has yet.
fn free(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let at = |n: usize| dir.join(if n == 1 { format!("{name}.{ext}") } else { format!("{name} ({n}).{ext}") });
    (1..).map(at).find(|p| !p.exists()).unwrap()
}

fn put_aside(places: &Places, name: &str, ext: &str, text: &str) -> Result<(), String> {
    write_whole(&free(&places.replaced, &format!("{} {}", safe_name(name), now()), ext), text)
}

/// The playlists kept in nplay's own folder, as a phone does.
pub fn own_playlists(dir: &Path) -> Vec<String> {
    let Ok(files) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<String> = files
        .flatten()
        .map(|f| f.path().to_string_lossy().into_owned())
        .filter(|p| p.to_lowercase().ends_with(".xspf"))
        .collect();
    out.sort_by_key(|p| p.to_lowercase());
    out
}

/// Save one there by name. Names differing by case alone are one playlist, as
/// they are to a load.
pub fn keep_playlist(dir: &Path, name: &str, text: &str) -> Result<String, String> {
    let name = safe_name(name);
    let same = own_playlists(dir).into_iter().find(|p| playlist_name(p).to_lowercase() == name.to_lowercase());
    let path = same.map(PathBuf::from).unwrap_or_else(|| dir.join(format!("{name}.xspf")));
    write_whole(&path, text)?;
    Ok(path.to_string_lossy().into_owned())
}

// --- Save --------------------------------------------------------------------

/// Loading and saving read before they write, and SQLite lets only one that said
/// so at the start wait for another: the Phone window may be looking meanwhile.
fn turn(conn: &Connection) -> Result<Transaction<'_>, String> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql)
}

pub fn save(conn: &Connection, chosen: &[Chosen], discography: Option<String>) -> Result<(String, Saved), String> {
    let tx = turn(conn)?;
    let (stars, stars_left) = stars::said(&tx)?;
    let mut tracklists = Vec::new();
    for (key, t, text) in tracklists_here(&tx)? {
        let at = at_now(&tx, "ndj", &key, &text, same_ndj, || Ok(text.clone()))?;
        tracklists.push(Tracklist { mix: entry_of(&t), past: past_of(&tx, &at)?, at });
    }
    let here: HashSet<String> = tracklists.iter().map(|t| key_of(&t.mix)).collect();
    tracklists.extend(held(&tx)?.into_iter().filter(|(k, _)| !here.contains(k)).map(|(_, t)| t));
    let mut playlists = Vec::new();
    for c in chosen.iter().filter(|c| !c.entries.is_empty()) {
        let name = playlist_name(&c.path);
        let at = at_now(&tx, "xspf", &name.to_lowercase(), &c.text, same_playlist, || by_name(&tx, &c.entries))?;
        playlists.push(Playlist { name, past: past_of(&tx, &at)?, at });
    }
    let saved = Saved {
        stars: stars.iter().filter(|s| s.on).count(),
        stars_left,
        tracklists: tracklists.len(),
        playlists: playlists.len(),
    };
    let file = File { kind: KIND.into(), version: FORMAT, saved_at: now(), discography, stars, tracklists, playlists };
    let json = serde_json::to_string_pretty(&file).map_err(|e| e.to_string())?;
    tx.commit().map_err(sql)?;
    Ok((json, saved))
}

// --- Load --------------------------------------------------------------------

/// Read a file, or say why it is not for this device.
pub fn read(raw: &str, discography: Option<&str>) -> Result<File, String> {
    let head: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| "This isn't a file saved by My listening.".to_string())?;
    if head["kind"] != KIND {
        return Err("This isn't a file saved by My listening.".into());
    }
    if head["version"].as_u64().is_none_or(|v| v > FORMAT as u64) {
        return Err("This was saved by a newer nplay. Update nplay here first.".into());
    }
    let file: File = serde_json::from_value(head).map_err(|e| format!("The file can't be read: {e}"))?;
    if let (Some(theirs), Some(mine)) = (&file.discography, discography) {
        if theirs != mine {
            return Err("This is someone else's listening: it goes with another discography. Nothing was loaded.".into());
        }
    }
    Ok(file)
}

/// Load a file, or say what loading it would do. `choices`: for an item that was
/// asked about, whether to keep this device's copy ("mine") or the file's.
pub fn load(
    conn: &Connection,
    file: &File,
    chosen: &[Chosen],
    choices: &HashMap<String, String>,
    places: &Places,
    run: Run,
) -> Result<Outcome, String> {
    let tx = turn(conn)?;
    let mut out = Outcome { saved_at: file.saved_at, ..Default::default() };
    if run != Run::Arrived {
        out.stars = stars::merge(&tx, &file.stars, now())?;
    }

    // The file's tracklists, then those kept from before.
    let mut lists: Vec<(String, Tracklist)> = file.tracklists.iter().map(|t| (key_of(&t.mix), t.clone())).collect();
    for (key, t) in held(&tx)? {
        let newer = lists.iter().any(|(k, l)| *k == key && (l.at.id == t.at.id || l.at.after.contains(&t.at.id)));
        if !newer {
            lists.push((key, t));
        }
    }
    let mixes: Vec<Entry> = lists.iter().map(|(_, t)| Entry { path: String::new(), ..t.mix.clone() }).collect();
    let found = relink::find(&tx, &mixes).map_err(sql)?;
    for ((key, list), track) in lists.iter().zip(found) {
        let mut item = Item {
            key: key.clone(),
            name: mix_name(&list.mix),
            what: What::Same,
            why: None,
            mine: None,
            theirs: Some(timed(&list.at.text)),
            error: None,
        };
        let choice = choices.get(key).map(String::as_str);
        if let Err(e) = tracklist(&tx, list, track, choice, places, run, &mut item) {
            (item.what, item.error) = (What::Failed, Some(e));
        }
        match item.what {
            What::Waiting | What::OtherEdit => hold(&tx, key, list)?,
            What::Ask | What::Failed => {}
            _ => {
                tx.execute("DELETE FROM listening_held WHERE key = ?1", [key]).map_err(sql)?;
            }
        }
        out.tracklists.push(item);
    }

    for list in &file.playlists {
        let count = entries(&list.at.text).len();
        let mut item = Item {
            key: list.name.to_lowercase(),
            name: list.name.clone(),
            what: What::Same,
            why: None,
            mine: None,
            theirs: Some((count, count)),
            error: None,
        };
        match playlist(&tx, list, chosen, places, run, &mut item) {
            Ok(path) => out.playlist_paths.extend(path),
            Err(e) => (item.what, item.error) = (What::Failed, Some(e)),
        }
        out.playlists.push(item);
    }
    // A preview is the same work, taken back.
    if run == Run::Preview { tx.rollback() } else { tx.commit() }.map_err(sql)?;
    Ok(out)
}

fn learn(conn: &Connection, at: &Version, past: &BTreeMap<String, String>) -> Result<(), String> {
    for (id, text) in past {
        // What came before one of these isn't known, and isn't needed: only its
        // text is ever asked for.
        remember(conn, &Version { id: id.clone(), after: Vec::new(), text: text.clone() })?;
    }
    remember(conn, at)
}

fn text_of(conn: &Connection, id: &str) -> Option<String> {
    version(conn, id).ok().flatten().map(|v| v.text)
}

fn tracklist(
    conn: &Connection,
    list: &Tracklist,
    track: Option<TrackRow>,
    choice: Option<&str>,
    places: &Places,
    run: Run,
    item: &mut Item,
) -> Result<(), String> {
    // Not here, or on a drive that isn't.
    let Some(track) = track.filter(|t| Path::new(&t.path).is_file()) else {
        item.what = What::Waiting;
        return Ok(());
    };
    if list.mix.duration.zip(track.duration).is_some_and(|(a, b)| (a - b).abs() > SAME_MIX) {
        item.what = What::OtherEdit;
        return Ok(());
    }
    if empty_ndj(&list.at.text) {
        return Ok(());
    }
    let path = Path::new(&track.path);
    let key = key_of(&entry_of(&track));
    let local = read_ndj(path)?;
    let Some(local) = local.filter(|t| !empty_ndj(t)) else {
        item.what = What::New;
        if run != Run::Preview {
            write_ndj(path, &list.at.text)?;
        }
        learn(conn, &list.at, &list.past)?;
        return set_head(conn, "ndj", &key, &list.at, &list.at.text);
    };
    item.mine = Some(timed(&local));
    if run == Run::Arrived {
        // It has one already: leave that for a load, where it is shown first.
        item.what = What::Ask;
        return Ok(());
    }
    let mine = at_now(conn, "ndj", &key, &local, same_ndj, || Ok(local.clone()))?;
    learn(conn, &list.at, &list.past)?;
    let step = compare(&mine, &list.at, same_ndj, empty_ndj, |id| text_of(conn, id), merge_ndj);
    let (what, version) = match step {
        Step::Same if mine.id == list.at.id => (What::Same, None),
        Step::Same => (What::Same, Some(mine.settled(&list.at, &mine.text))),
        Step::Keep => (What::Older, None),
        Step::Take => (What::Updated, Some(list.at.clone())),
        Step::Both(text) => (What::Merged, Some(mine.settled(&list.at, &text))),
        Step::Ask(why) => match choice {
            Some("mine") => (What::Older, Some(mine.settled(&list.at, &mine.text))),
            Some("theirs") => (What::Updated, Some(mine.settled(&list.at, &list.at.text))),
            _ => {
                item.why = Some(why);
                (What::Ask, None)
            }
        },
    };
    if let Some(v) = version {
        let text = if same_ndj(&v.text, &local) { local } else {
            if run != Run::Preview {
                put_aside(places, &item.name, "ndj", &local)?;
                write_ndj(path, &v.text)?;
            }
            v.text.clone()
        };
        set_head(conn, "ndj", &key, &v, &text)?;
    }
    item.what = what;
    Ok(())
}

/// Returns where it was written, if it was.
fn playlist(
    conn: &Connection,
    list: &Playlist,
    chosen: &[Chosen],
    places: &Places,
    run: Run,
    item: &mut Item,
) -> Result<Option<String>, String> {
    let theirs = entries(&list.at.text);
    if theirs.is_empty() {
        return Ok(None);
    }
    let key = list.name.to_lowercase();
    let write = |path: &Path| -> Result<(String, String), String> {
        let text = xspf(conn, &playlist_name(&path.to_string_lossy()), &theirs)?;
        if run == Run::Apply {
            write_whole(path, &text)?;
        }
        Ok((path.to_string_lossy().into_owned(), text))
    };
    let Some(here) = chosen.iter().find(|c| playlist_name(&c.path).to_lowercase() == key) else {
        // One of that name may be in the folder without having been chosen.
        let path = free(&places.playlists, &safe_name(&list.name), "xspf");
        let (at, text) = write(&path)?;
        learn(conn, &list.at, &list.past)?;
        item.what = What::New;
        item.name = playlist_name(&at);
        set_head(conn, "xspf", &item.name.to_lowercase(), &list.at, &text)?;
        return Ok(Some(at));
    };
    item.mine = Some((here.entries.len(), here.entries.len()));
    let mine = at_now(conn, "xspf", &key, &here.text, same_playlist, || by_name(conn, &here.entries))?;
    learn(conn, &list.at, &list.past)?;
    let empty = |t: &str| entries(t).is_empty();
    // Two orders of tracks have no sure middle: both are kept.
    match compare(&mine, &list.at, same_playlist, empty, |id| text_of(conn, id), |_, _, _| Err(Why::Lines)) {
        Step::Same => {
            if mine.id != list.at.id {
                set_head(conn, "xspf", &key, &mine.settled(&list.at, &mine.text), &here.text)?;
            }
            Ok(None)
        }
        Step::Keep => {
            item.what = What::Older;
            Ok(None)
        }
        Step::Take => {
            item.what = What::Updated;
            if run == Run::Apply {
                put_aside(places, &item.name, "xspf", &here.text)?;
            }
            let (_, text) = write(Path::new(&here.path))?;
            set_head(conn, "xspf", &key, &list.at, &text)?;
            Ok(None)
        }
        Step::Both(_) | Step::Ask(_) => {
            item.what = What::Beside;
            let dir = Path::new(&here.path).parent().unwrap_or(&places.playlists);
            let path = free(dir, &format!("{} (other copy)", safe_name(&list.name)), "xspf");
            let (at, text) = write(&path)?;
            let name = playlist_name(&at).to_lowercase();
            set_head(conn, "xspf", &name, &Version::first(&list.at.text), &text)?;
            set_head(conn, "xspf", &key, &mine.settled(&list.at, &mine.text), &here.text)?;
            Ok(Some(at))
        }
    }
}

#[cfg(test)]
#[path = "listening_tests.rs"]
mod tests;
