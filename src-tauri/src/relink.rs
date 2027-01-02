//! Finding a playlist's tracks in this library (nref docs/device-sync-plan.md,
//! step 3).
//!
//! An entry's path is the answer where the file is still there. Anywhere else,
//! or once a folder was renamed or a file replaced by a better one, the track is
//! found by its names, as a star's is (`owned.rs`). A playlist plays what it
//! finds, so a doubtful fit is none: the entry stays, shown as missing.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::owned::{keys_of, normalize_field, Key};
use crate::{map_track_row, TrackRow, TRACK_COLUMNS};

/// Lengths of one recording differ this much between files at most, in seconds.
pub const SAME_LENGTH: f64 = 2.0;

/// What a saved entry says of its track. Older ones have a path and a title;
/// those from another player may have the path alone.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_no: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disc_no: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

/// The names looked for.
struct Named {
    artist: String,
    album: String,
    title: String,
    track_no: Option<i64>,
    disc_no: Option<i64>,
    duration: Option<f64>,
    video: bool,
    /// The artist is only the name of a folder, which may be "Compilations".
    guessed: bool,
    keys: Vec<Key>,
}

fn is_video(path: &str) -> bool {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    ["mp4", "m4v", "mkv", "webm", "mov", "avi"].contains(&ext.as_str())
}

/// Two names alike. One made of signs only, such as "!!!", has nothing left to
/// compare once they are taken out, so it is compared as written.
pub fn alike(a: &str, b: &str) -> bool {
    let (x, y) = (normalize_field(a), normalize_field(b));
    if x.is_empty() || y.is_empty() {
        let raw = |s: &str| s.trim().to_lowercase();
        return !raw(a).is_empty() && raw(a) == raw(b);
    }
    x == y
}

/// `01 Untold`, `1-01 Untold`, `01. Untold`: the numbers, and the title.
pub fn split_number(stem: &str) -> (Option<i64>, Option<i64>, &str) {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let n = digits(stem);
    if n == 0 || n > 3 {
        return (None, None, stem);
    }
    let (first, mut rest) = stem.split_at(n);
    let (mut disc, mut no) = (None, first.parse().ok());
    if let Some(after) = rest.strip_prefix(['-', '.']) {
        let m = digits(after);
        if (1..=3).contains(&m) {
            (disc, no) = (no, after[..m].parse().ok());
            rest = &after[m..];
        }
    }
    let title = rest.trim_start_matches([' ', '.', '-', '_']);
    if title.is_empty() || title.len() == rest.len() {
        return (None, None, stem);
    }
    (disc, no, title)
}

fn name(e: &Entry) -> Named {
    let path = Path::new(&e.path);
    let part = |p: Option<&Path>| {
        p.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let given = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    // What the entry doesn't say, its path may: Artist/Album/01 Title.flac.
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (disc, no, from_path) = split_number(&stem);
    let title = if e.title.trim().is_empty() { from_path.to_string() } else { e.title.trim().to_string() };
    let told = given(&e.artist);
    let guessed = told.is_none();
    let artist = told.unwrap_or_else(|| part(path.parent().and_then(Path::parent)));
    Named {
        keys: keys_of(&artist, &title),
        album: given(&e.album).unwrap_or_else(|| part(path.parent())),
        artist,
        title,
        track_no: e.track_no.or(no),
        disc_no: e.disc_no.or(disc),
        duration: e.duration.filter(|d| *d > 0.0),
        video: is_video(&e.path),
        guessed,
    }
}

struct Candidate {
    row: TrackRow,
    album_artist: String,
    own_artist: Option<String>,
}

/// How well a track with the right names fits, the higher the better. None when
/// it may be another recording.
fn fit(w: &Named, c: &Candidate) -> Option<(bool, bool, bool, bool)> {
    let folder = Path::new(&c.row.path).parent().and_then(Path::file_name).map(|n| n.to_string_lossy());
    let same_album = alike(&w.album, &c.row.album) || folder.is_some_and(|f| alike(&w.album, &f));
    let agree = |a: Option<i64>, b: Option<i64>| a.zip(b).map(|(a, b)| a == b);
    let number = agree(w.track_no, c.row.track_no);
    let disc = agree(w.disc_no, c.row.disc_no);
    let length = w.duration.zip(c.row.duration).map(|(a, b)| (a - b).abs() <= SAME_LENGTH);
    let same_number = number == Some(true) && disc != Some(false);
    let fits = match length {
        // The same recording, on this release or another.
        Some(true) => true,
        // Another version on the same release has another number.
        Some(false) => same_album && same_number,
        // Nothing but names: the release must be the same, and the number.
        None => same_album && number != Some(false) && disc != Some(false),
    };
    // A title that names nothing, such as "Untitled", needs its place as well.
    let placed = !w.keys.is_empty() || (same_album && same_number);
    (fits && placed).then_some((same_album, same_number, w.video == c.row.is_video, length == Some(true)))
}

/// The track of an entry whose artist is only a folder's name: the one with that
/// release, number and title, if a single artist has it.
fn under_another_artist(w: &Named, all: &[Candidate], by_title: &HashMap<String, Vec<usize>>) -> Option<usize> {
    if !w.guessed || w.keys.is_empty() || normalize_field(&w.album) == "unknown album" {
        return None;
    }
    let fits: Vec<_> = by_title
        .get(&normalize_field(&w.title))?
        .iter()
        .filter_map(|&c| Some((fit(w, &all[c])?, std::cmp::Reverse(c))))
        .filter(|((same_album, same_number, ..), _)| *same_album && *same_number)
        .collect();
    let artist = normalize_field(&all[fits.first()?.1 .0].album_artist);
    if fits.iter().any(|(_, c)| normalize_field(&all[c.0].album_artist) != artist) {
        return None;
    }
    fits.into_iter().max().map(|(_, c)| c.0)
}

/// For each entry, its track in this library.
pub fn find(conn: &Connection, entries: &[Entry]) -> rusqlite::Result<Vec<Option<TrackRow>>> {
    let mut found: Vec<Option<TrackRow>> = Vec::with_capacity(entries.len());
    let mut by_path = conn.prepare(&format!(
        "SELECT {TRACK_COLUMNS} FROM tracks t JOIN albums a ON a.id = t.album_id WHERE t.path = ?1"
    ))?;
    for e in entries {
        found.push(by_path.query_map([&e.path], map_track_row)?.next().transpose()?);
    }
    let wanted: Vec<(usize, Named)> =
        entries.iter().enumerate().filter(|(i, _)| found[*i].is_none()).map(|(i, e)| (i, name(e))).collect();
    if wanted.is_empty() {
        return Ok(found);
    }

    // Only the tracks some entry could mean are kept.
    let keys: HashSet<&Key> = wanted.iter().flat_map(|(_, w)| &w.keys).collect();
    let by_title_too = |w: &Named| w.keys.is_empty() || w.guessed;
    let titles: HashSet<String> =
        wanted.iter().filter(|(_, w)| by_title_too(w)).map(|(_, w)| normalize_field(&w.title)).collect();
    let mut all: Vec<Candidate> = Vec::new();
    let mut by_key: HashMap<Key, Vec<usize>> = HashMap::new();
    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    let mut stmt = conn.prepare(&format!(
        "SELECT {TRACK_COLUMNS}, a.artist AS album_artist, t.artist AS own_artist
           FROM tracks t JOIN albums a ON a.id = t.album_id ORDER BY t.spare, t.path"
    ))?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let c = Candidate { row: map_track_row(r)?, album_artist: r.get("album_artist")?, own_artist: r.get("own_artist")? };
        let title = c.row.title.as_str();
        let mut ks: Vec<Key> = [Some((c.album_artist.as_str(), title)), c.own_artist.as_deref().map(|a| (a, title)), title.split_once(" - ")]
            .into_iter()
            .flatten()
            .flat_map(|(a, t)| keys_of(a, t))
            .filter(|k| keys.contains(k))
            .collect();
        ks.sort();
        ks.dedup();
        let plain = normalize_field(title);
        let titled = titles.contains(&plain);
        if ks.is_empty() && !titled {
            continue;
        }
        let at = all.len();
        all.push(c);
        for k in ks {
            by_key.entry(k).or_default().push(at);
        }
        if titled {
            by_title.entry(plain).or_default().push(at);
        }
    }

    for (i, w) in wanted {
        let some: Vec<usize> = if w.keys.is_empty() {
            by_title
                .get(&normalize_field(&w.title))
                .into_iter()
                .flatten()
                .copied()
                .filter(|&c| {
                    let c = &all[c];
                    alike(&w.title, &c.row.title)
                        && (alike(&w.artist, &c.album_artist)
                            || c.own_artist.as_deref().is_some_and(|a| alike(&w.artist, a)))
                })
                .collect()
        } else {
            w.keys.iter().filter_map(|k| by_key.get(k)).flatten().copied().collect()
        };
        // Of equals one that is shown in its album, then the first by path, so that
        // it is the same one every time.
        let best = some.into_iter().filter_map(|c| Some((fit(&w, &all[c])?, std::cmp::Reverse(c)))).max();
        let best = best.map(|(_, c)| c.0).or_else(|| under_another_artist(&w, &all, &by_title));
        found[i] = best.map(|c| all[c].row.clone());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    /// (artist, album, track artist, number, title, length); the path is made of them.
    type T<'a> = (&'a str, &'a str, &'a str, i64, &'a str, f64);

    fn library(tracks: &[T]) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::SCHEMA).unwrap();
        let _ = c.execute("ALTER TABLE tracks ADD COLUMN artist TEXT", []);
        for (artist, album, own, no, title, len) in tracks {
            let dir = format!("/here/{artist}/{album}");
            c.execute("INSERT OR IGNORE INTO albums (artist, album, dir) VALUES (?1, ?2, ?3)", params![artist, album, dir]).unwrap();
            c.execute(
                "INSERT INTO tracks (album_id, path, title, track_no, duration, artist)
                 VALUES ((SELECT id FROM albums WHERE dir = ?1), ?2, ?3, ?4, ?5, NULLIF(?6, ''))",
                params![dir, format!("{dir}/{no:02} {title}.flac"), title, no, len, own],
            )
            .unwrap();
        }
        c
    }

    fn entry(artist: &str, album: &str, no: i64, title: &str, len: f64) -> Entry {
        Entry {
            path: format!("/there/x/{no}.m4a"),
            title: title.into(),
            artist: Some(artist.into()),
            album: Some(album.into()),
            track_no: Some(no),
            duration: Some(len),
            ..Default::default()
        }
    }

    fn got(c: &Connection, e: Entry) -> Option<String> {
        find(c, &[e]).unwrap().remove(0).map(|t| t.path.trim_start_matches("/here/").to_string())
    }

    #[test]
    fn the_path_is_the_answer_where_it_is_there() {
        let c = library(&[("A", "B", "", 1, "One", 100.0), ("A", "B", "", 2, "Two", 200.0)]);
        let e = Entry { path: "/here/A/B/02 Two.flac".into(), ..entry("A", "B", 1, "One", 100.0) };
        assert_eq!(got(&c, e).as_deref(), Some("A/B/02 Two.flac"));
    }

    #[test]
    fn names_find_it_in_another_folder_or_on_another_release() {
        let c = library(&[
            ("Autechre", "Amber", "", 1, "Foil", 364.0),
            ("Various Artists", "Collected", "Autechre", 7, "Foil", 364.6),
        ]);
        assert_eq!(got(&c, entry("autechre", "Amber", 1, "Foil", 363.1)).as_deref(), Some("Autechre/Amber/01 Foil.flac"));
        // That album isn't here, but the recording is.
        assert!(got(&c, entry("Autechre", "Amber - Reissue", 1, "Foil", 364.5)).is_some());
        // By the compilation's own track, under the track's artist.
        assert_eq!(got(&c, entry("Autechre", "Collected", 7, "Foil", 364.0)).as_deref(), Some("Various Artists/Collected/07 Foil.flac"));
    }

    #[test]
    fn another_recording_is_not_taken() {
        let c = library(&[("A", "Live", "", 3, "Song", 500.0), ("A", "B", "", 1, "Song", 200.0), ("A", "B", "", 9, "Song", 300.0)]);
        assert_eq!(got(&c, entry("A", "Other", 1, "Song", 400.0)), None);
        assert_eq!(got(&c, entry("A", "Other", 1, "Song (X Remix)", 200.0)), None);
        assert_eq!(got(&c, entry("Z", "B", 1, "Song", 200.0)), None);
        // Two versions on one release: by number, by length.
        assert_eq!(got(&c, entry("A", "B", 9, "Song", 300.0)).as_deref(), Some("A/B/09 Song.flac"));
        assert_eq!(got(&c, Entry { track_no: None, ..entry("A", "B", 0, "Song", 300.0) }).as_deref(), Some("A/B/09 Song.flac"));
        // Without a length, only on the same release.
        let bare = |album: &str| Entry { duration: None, ..entry("A", album, 3, "Song", 0.0) };
        assert_eq!(got(&c, bare("Live")).as_deref(), Some("A/Live/03 Song.flac"));
        assert_eq!(got(&c, bare("Other")), None);
    }

    #[test]
    fn a_title_that_names_nothing_needs_its_place() {
        let c = library(&[("A", "B", "", 1, "Untitled", 100.0), ("A", "B", "", 2, "Untitled", 100.0), ("!!!", "!!!", "", 1, "!!!", 90.0)]);
        assert_eq!(got(&c, entry("A", "B", 2, "Untitled", 100.0)).as_deref(), Some("A/B/02 Untitled.flac"));
        assert_eq!(got(&c, entry("A", "C", 2, "Untitled", 100.0)), None);
        assert!(got(&c, entry("!!!", "!!!", 1, "!!!", 90.0)).is_some());
        assert_eq!(got(&c, entry("???", "!!!", 1, "!!!", 90.0)), None);
    }

    #[test]
    fn a_path_alone_says_enough() {
        let c = library(&[("B12", "Bokide 325", "", 2, "Descension", 300.0), ("808 State", "Ninety", "", 1, "Magical Dream", 200.0)]);
        let e = |p: &str| Entry { path: p.into(), ..Default::default() };
        assert_eq!(got(&c, e("/old/B12/Bokide 325/02  Descension.m4a")).as_deref(), Some("B12/Bokide 325/02 Descension.flac"));
        assert_eq!(got(&c, e("/old/B12/Bokide 325/1-02. Descension.m4a")).as_deref(), Some("B12/Bokide 325/02 Descension.flac"));
        assert_eq!(got(&c, e("/old/B12/Bokide 325/03 Descension.m4a")), None, "another number");
        assert_eq!(got(&c, e("/old/B12/Bokide/02 Descension.m4a")), None, "another release");
        assert_eq!(got(&c, e("")), None);
        assert_eq!(split_number("808 State"), (None, Some(808), "State"));
        assert_eq!(split_number("1984"), (None, None, "1984"));
        assert_eq!(split_number("4th Floor"), (None, None, "4th Floor"));
    }

    #[test]
    fn a_folder_that_is_not_the_artist_is_looked_past() {
        let c = library(&[
            ("Roedelius", "Inlandish", "", 1, "as it were", 305.0),
            ("A", "Remixes", "", 1, "Song", 200.0),
            ("B", "Remixes", "", 1, "Song", 200.0),
            ("C", "Unknown Album", "", 1, "Lone", 200.0),
        ]);
        let e = |p: &str| Entry { path: p.into(), ..Default::default() };
        assert_eq!(got(&c, e("/m/Compilations/Inlandish/01 As It Were.m4a")).as_deref(), Some("Roedelius/Inlandish/01 as it were.flac"));
        assert_eq!(got(&c, e("/m/Compilations/Inlandish/02 As It Were.m4a")), None, "another number");
        assert_eq!(got(&c, e("/m/Compilations/Inlandish/As It Were.m4a")), None, "no number");
        assert_eq!(got(&c, e("/m/Compilations/Other/01 As It Were.m4a")), None, "another release");
        assert_eq!(got(&c, e("/m/Compilations/Remixes/01 Song.m4a")), None, "either could be meant");
        assert_eq!(got(&c, e("/m/Z/Unknown Album/01 Lone.m4a")), None);
        // An entry that names its artist means it.
        let told = Entry { artist: Some("Z".into()), ..e("/m/Z/Inlandish/01 As It Were.m4a") };
        assert_eq!(got(&c, told), None);
    }

    fn live() -> Connection {
        let at = format!("file:{}?mode=ro", std::env::var("NPLAY_TEST_DB").unwrap());
        Connection::open_with_flags(at, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI).unwrap()
    }

    /// Every track of a real library, looked up by name as if from another
    /// device. NPLAY_TEST_DB.
    #[test]
    #[ignore]
    fn real_library_by_name() {
        let c = live();
        let all: Vec<TrackRow> = c
            .prepare(&format!("SELECT {TRACK_COLUMNS} FROM tracks t JOIN albums a ON a.id = t.album_id"))
            .unwrap()
            .query_map([], map_track_row)
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let entries: Vec<Entry> = all
            .iter()
            .map(|t| Entry {
                path: format!("/elsewhere{}", t.path),
                title: t.title.clone(),
                artist: Some(t.artist.clone()),
                album: Some(t.album.clone()),
                track_no: t.track_no,
                disc_no: t.disc_no,
                duration: t.duration,
            })
            .collect();
        let t0 = std::time::Instant::now();
        let got = find(&c, &entries).unwrap();
        let (mut same, mut none, mut other) = (0, Vec::new(), Vec::new());
        for (t, g) in all.iter().zip(&got) {
            match g {
                Some(g) if g.path == t.path => same += 1,
                Some(g) => other.push((t, g)),
                None => none.push(t),
            }
        }
        println!("{} tracks: itself {same}, another file {}, none {} in {:?}", all.len(), other.len(), none.len(), t0.elapsed());
        let off = |t: &TrackRow, g: &TrackRow| t.duration.zip(g.duration).is_none_or(|(a, b)| (a - b).abs() > 0.1);
        let odd: Vec<_> = other.iter().filter(|(t, g)| off(t, g) || !alike(&t.title, &g.title)).collect();
        println!("of the others, not plainly a copy: {}", odd.len());
        odd.iter().for_each(|(t, g)| println!("  {} ({:?})\n    -> {} ({:?})", t.path, t.duration, g.path, g.duration));
        other.iter().step_by(other.len() / 15 + 1).for_each(|(t, g)| println!("  {} ({:?})\n    -> {} ({:?})", t.path, t.duration, g.path, g.duration));
        none.iter().step_by(none.len() / 15 + 1).for_each(|t| println!("  none: {} | {} | {}", t.artist, t.title, t.path));
    }

    /// A folder's playlists, as paths one per line in NPLAY_TEST_PATHS.
    #[test]
    #[ignore]
    fn real_playlists_by_path() {
        let c = live();
        let raw = std::fs::read_to_string(std::env::var("NPLAY_TEST_PATHS").unwrap()).unwrap();
        let entries: Vec<Entry> = serde_json::from_str(&raw).unwrap();
        let t0 = std::time::Instant::now();
        let got = find(&c, &entries).unwrap();
        let by_name: Vec<_> = entries.iter().zip(&got).filter_map(|(e, g)| g.as_ref().filter(|g| g.path != e.path).map(|g| (e, g))).collect();
        println!("{} entries, found {}, of those by name {} in {:?}", entries.len(), got.iter().flatten().count(), by_name.len(), t0.elapsed());
        let moved: Vec<_> = by_name.iter().filter(|(e, g)| !alike(&name(e).artist, &g.artist)).collect();
        println!("under another artist {}", moved.len());
        moved.iter().step_by(moved.len() / 40 + 1).for_each(|(e, g)| println!("  {}\n    -> {}", e.path, g.path));
    }
}
