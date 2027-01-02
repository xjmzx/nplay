//! Finding ndisc's releases in this library, and keeping the ones that aren't
//! in it (nref docs/device-sync-plan.md, step 2).
//!
//! `catalogue.json` names a release's folder twice: `dir`, the full path on the
//! computer that wrote it, and from ndisc 0.27.0 `root` + `relpath`, the named
//! library folder and the path inside that. On that computer `dir` is the
//! answer. Anywhere else only the inner path can match, and the folder it is
//! inside may have another name here.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};

use crate::{folder_cover, lone_image, loose_dir, AlbumRow, CatalogueRelease, LibrarySource};

/// Releases ndisc lists that have no music here. Apart from `albums`, so that
/// scans, playlists, stars and counts never meet them. Rebuilt with each join.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS elsewhere (
  id          INTEGER PRIMARY KEY,
  artist      TEXT NOT NULL,
  album       TEXT NOT NULL,
  year        INTEGER,
  dir         TEXT NOT NULL,
  label       TEXT,
  collections TEXT,
  cover_path  TEXT,
  source      TEXT NOT NULL DEFAULT '',
  mark        TEXT
);
";

/// Their ids as albums: far below the small negative ones a playlist gives a
/// track it can't find, so the two never meet.
const ID_BASE: i64 = -1_000_000;

fn norm(p: &str) -> PathBuf {
    PathBuf::from(p.trim().trim_end_matches(['/', '\\']))
}

/// The path of `dir` inside `source`, with `/` between its parts.
fn inside(source: &LibrarySource, dir: &str) -> Option<String> {
    let rel = Path::new(dir).strip_prefix(norm(&source.path)).ok()?;
    let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The library folder `dir` is in, by the deepest match.
fn source_of<'a>(sources: &'a [LibrarySource], dir: &str) -> Option<&'a LibrarySource> {
    sources
        .iter()
        .filter(|s| Path::new(dir).starts_with(norm(&s.path)))
        .max_by_key(|s| norm(&s.path).components().count())
}

/// For the releases `found` has no folder for: the album at the same place
/// inside one of this device's library folders. `roots` is the file's own.
///
/// A folder of the same name is tried first, then any other, as the names need
/// not match. An inner path of a single part says too little to go by in a
/// folder of another name, unless the longer ones have shown which folder that
/// is. Only a lone fit counts, and never an album that another release already
/// has.
pub fn by_place(
    releases: &[&CatalogueRelease],
    found: &mut [Option<String>],
    roots: &BTreeMap<String, String>,
    sources: &[LibrarySource],
    albums: &[String],
) {
    // Written for this very folder: `dir` has already said the album isn't here.
    let ours: HashSet<&str> = roots
        .iter()
        .filter(|(_, p)| sources.iter().any(|s| norm(&s.path) == norm(p)))
        .map(|(n, _)| n.as_str())
        .collect();
    let wanted: Vec<usize> = (0..releases.len())
        .filter(|&i| {
            let r = releases[i];
            found[i].is_none()
                && r.relpath.as_deref().is_some_and(|p| !p.is_empty())
                && r.root.as_deref().is_some_and(|n| !ours.contains(n))
        })
        .collect();
    if wanted.is_empty() {
        return;
    }
    let taken: HashSet<&str> = found.iter().flatten().map(String::as_str).collect();
    // None = more than one album there.
    let mut named: HashMap<(&str, String), Option<&String>> = HashMap::new();
    let mut any: HashMap<String, Option<&String>> = HashMap::new();
    for dir in albums.iter().filter(|d| !taken.contains(d.as_str())) {
        let Some((source, rel)) = source_of(sources, dir).and_then(|s| Some((s, inside(s, dir)?))) else { continue };
        let rel = loose_dir(&rel);
        named.entry((&source.name, rel.clone())).and_modify(|d| *d = None).or_insert(Some(dir));
        any.entry(rel).and_modify(|d| *d = None).or_insert(Some(dir));
    }
    let mut picked: Vec<(usize, &String)> = Vec::new();
    // Which folder here each of the file's turned out to be, by how many albums.
    let mut became: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    let mut short: Vec<(usize, &str, String)> = Vec::new();
    for i in wanted {
        let (Some(root), Some(rel)) = (&releases[i].root, &releases[i].relpath) else { continue };
        let key = loose_dir(rel);
        let fit = match named.get(&(root.as_str(), key.clone())) {
            Some(fit) => *fit,
            None if key.contains('/') => any.get(&key).copied().flatten(),
            None => {
                short.push((i, root, key));
                None
            }
        };
        if let Some(dir) = fit {
            picked.push((i, dir));
            if let Some(s) = source_of(sources, dir) {
                *became.entry(root).or_default().entry(&s.name).or_default() += 1;
            }
        }
    }
    for (i, root, key) in short {
        // One folder only, and more than a coincidence.
        let Some(folders) = became.get(root).filter(|f| f.len() == 1) else { continue };
        let Some((name, _)) = folders.iter().find(|(_, n)| **n >= 3) else { continue };
        if let Some(Some(dir)) = named.get(&(*name, key)) {
            picked.push((i, dir));
        }
    }
    // Two releases that fit one album: neither.
    let mut uses: HashMap<&String, usize> = HashMap::new();
    for (_, d) in &picked {
        *uses.entry(d).or_default() += 1;
    }
    for (i, d) in &picked {
        if uses[d] == 1 {
            found[*i] = Some((*d).clone());
        }
    }
}

/// Where a release's folder would be on this device, if it can be said: a
/// record's folder may hold its cover and no music.
fn folder_here(
    r: &CatalogueRelease,
    roots: &BTreeMap<String, String>,
    sources: &[LibrarySource],
) -> Option<(String, PathBuf)> {
    let (Some(root), Some(rel)) = (&r.root, &r.relpath) else { return None };
    let written = roots.get(root).map(|p| norm(p));
    let source = sources
        .iter()
        .find(|s| written.as_ref() == Some(&norm(&s.path)))
        .or_else(|| sources.iter().find(|s| s.name == *root))?;
    Some((source.name.clone(), norm(&source.path).join(rel)))
}

/// Replace the list with these releases, the ones no album here belongs to.
pub fn keep_elsewhere(
    conn: &Connection,
    releases: &[&CatalogueRelease],
    roots: &BTreeMap<String, String>,
    sources: &[LibrarySource],
) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM elsewhere", [])?;
    let mut stmt = conn.prepare(
        "INSERT INTO elsewhere (artist, album, year, dir, label, collections, cover_path, source)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    for r in releases {
        let held = (!r.collections.is_empty())
            .then(|| serde_json::to_string(&r.collections).unwrap_or_default());
        let (source, dir) = folder_here(r, roots, sources).unzip();
        let cover = dir
            .and_then(|d| folder_cover(&d).or_else(|| lone_image(&d)))
            .map(|p| p.to_string_lossy().into_owned());
        stmt.execute(params![
            r.artist,
            r.title,
            r.year,
            r.dir,
            r.label,
            held,
            cover,
            source.unwrap_or_default()
        ])?;
    }
    Ok(())
}

pub fn list_elsewhere(conn: &Connection) -> rusqlite::Result<Vec<AlbumRow>> {
    conn.prepare(
        "SELECT id, artist, album, year, cover_path, label, source, mark, collections, dir
           FROM elsewhere
          ORDER BY artist COLLATE NOCASE, year, album COLLATE NOCASE",
    )?
    .query_map([], |r| {
        let json = |i: usize| r.get::<_, Option<String>>(i);
        Ok(AlbumRow {
            id: ID_BASE - r.get::<_, i64>(0)?,
            artist: r.get(1)?,
            album: r.get(2)?,
            year: r.get(3)?,
            track_count: 0,
            has_video: false,
            cover_path: r.get(4)?,
            label: r.get(5)?,
            source: r.get(6)?,
            mark: json(7)?.and_then(|m| serde_json::from_str(&m).ok()),
            collections: json(8)?.and_then(|c| serde_json::from_str(&c).ok()).unwrap_or_default(),
            dir: r.get(9)?,
            here: false,
            copies: Vec::new(),
        })
    })?
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apply_catalogue_json, apply_cover_marks_json, SCHEMA as LIBRARY};

    /// A library with these sources (name, path) and album folders.
    fn library(sources: &[(&str, &str)], dirs: &[&str]) -> (Connection, Vec<LibrarySource>) {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(LIBRARY).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        for col in ["label", "catalog", "collections", "mark"] {
            c.execute(&format!("ALTER TABLE albums ADD COLUMN {col} TEXT"), []).unwrap();
        }
        for d in dirs {
            c.execute("INSERT INTO albums (artist, album, dir) VALUES ('', '', ?1)", params![d]).unwrap();
        }
        let sources = sources
            .iter()
            .map(|(n, p)| LibrarySource {
                name: n.to_string(),
                path: p.to_string(),
                primary: false,
                exists: true,
                covers: None,
            })
            .collect();
        (c, sources)
    }

    /// ndisc's file from a computer with /data/music and /data/music_mixes:
    /// (artist, title) under `music` unless the title begins with "mix ".
    fn file(releases: &[(&str, &str)]) -> String {
        let rel: Vec<_> = releases
            .iter()
            .map(|(a, t)| {
                let root = if t.starts_with("mix ") { "music_mixes" } else { "music" };
                serde_json::json!({"artist": a, "title": t, "year": 1999, "label": format!("{a} {t}"),
                    "dir": format!("/data/{root}/{a}/{t}"), "root": root, "relpath": format!("{a}/{t}")})
            })
            .collect();
        serde_json::json!({"version": 2, "releases": rel,
            "roots": {"music": "/data/music", "music_mixes": "/data/music_mixes"}})
        .to_string()
    }

    fn label(c: &Connection, dir: &str) -> Option<String> {
        c.query_row("SELECT label FROM albums WHERE dir = ?1", params![dir], |r| r.get(0)).unwrap()
    }

    fn missing(c: &Connection) -> Vec<String> {
        list_elsewhere(c).unwrap().into_iter().map(|a| a.album).collect()
    }

    #[test]
    fn another_devices_folders_match_by_the_path_inside() {
        // The same names elsewhere, one under another name, an accent and a case
        // written differently, and a drive's folder with a trailing slash.
        let (c, s) = library(
            &[("music", "/Users/a/Music/lib"), ("sets", "/Volumes/Disk/sets/")],
            &["/Users/a/Music/lib/Bjo\u{308}rk/Debut", "/Users/a/Music/lib/LFO/FREQUENCIES", "/Volumes/Disk/sets/A/mix 1"],
        );
        let f = file(&[("Bj\u{f6}rk", "Debut"), ("LFO", "Frequencies"), ("A", "mix 1"), ("B", "Gone")]);
        assert_eq!(apply_catalogue_json(&c, &f, &s).unwrap(), 3);
        assert_eq!(label(&c, "/Volumes/Disk/sets/A/mix 1").as_deref(), Some("A mix 1"));
        assert_eq!(missing(&c), ["Gone"]);
    }

    #[test]
    fn on_the_computer_that_wrote_it_only_the_full_path_counts() {
        // The album is gone from music, and the same path in mixes is another.
        let (c, s) = library(
            &[("music", "/data/music"), ("music_mixes", "/data/music_mixes")],
            &["/data/music_mixes/A/B"],
        );
        assert_eq!(apply_catalogue_json(&c, &file(&[("A", "B")]), &s).unwrap(), 0);
        assert_eq!(missing(&c), ["B"]);
    }

    #[test]
    fn a_doubtful_fit_is_no_fit() {
        let (c, s) = library(&[("one", "/x/one"), ("two", "/x/two")], &["/x/one/A/B", "/x/two/A/B", "/x/one/Solo"]);
        let mut v: serde_json::Value = serde_json::from_str(&file(&[("A", "B"), ("", "Solo")])).unwrap();
        v["releases"][1]["relpath"] = "Solo".into();
        // In both folders, and a single name in a folder called something else.
        assert_eq!(apply_catalogue_json(&c, &v.to_string(), &s).unwrap(), 0);
        assert_eq!(missing(&c).len(), 2);
        // Two releases for one album.
        let (c, s) = library(&[("one", "/x/one")], &["/x/one/A/B"]);
        assert_eq!(apply_catalogue_json(&c, &file(&[("A", "B"), ("a", "b")]), &s).unwrap(), 0);
    }

    #[test]
    fn a_single_name_counts_once_the_folder_is_known() {
        let solo = |others: &[(&str, &str)], dirs: &[&str]| {
            let (c, s) = library(&[("lib", "/x/lib"), ("sets", "/x/sets")], dirs);
            let mut v: serde_json::Value = serde_json::from_str(&file(others)).unwrap();
            v["releases"].as_array_mut().unwrap().push(serde_json::json!({"artist": "Photek",
                "title": "Photek", "dir": "/data/music_mixes/Photek", "root": "music_mixes", "relpath": "Photek"}));
            apply_catalogue_json(&c, &v.to_string(), &s).unwrap();
            !missing(&c).contains(&"Photek".to_string())
        };
        let three = [("A", "mix 1"), ("B", "mix 2"), ("C", "mix 3")];
        let here = ["/x/sets/A/mix 1", "/x/sets/B/mix 2", "/x/sets/C/mix 3", "/x/sets/Photek"];
        assert!(solo(&three, &here));
        assert!(!solo(&three[..2], &here), "two could be chance");
        // The same name in the other folder isn't it.
        assert!(!solo(&three, &["/x/sets/A/mix 1", "/x/sets/B/mix 2", "/x/sets/C/mix 3", "/x/lib/Photek"]));
        // The mixes are in both folders, so neither is the one.
        assert!(!solo(
            &[("A", "mix 1"), ("B", "mix 2"), ("C", "mix 3"), ("D", "mix 4")],
            &["/x/sets/A/mix 1", "/x/sets/B/mix 2", "/x/sets/C/mix 3", "/x/lib/D/mix 4", "/x/sets/Photek"],
        ));
    }

    #[test]
    fn what_is_not_here_keeps_what_ndisc_says_and_leaves_when_it_arrives() {
        let (c, s) = library(&[("music", "/Users/a/lib")], &[]);
        let mut v: serde_json::Value = serde_json::from_str(&file(&[("A", "B")])).unwrap();
        v["releases"][0]["collections"] = serde_json::json!([4]);
        v["withoutFolder"] = serde_json::json!([{"artist": "A", "title": "Vinyl only", "year": 1998}]);
        apply_catalogue_json(&c, &v.to_string(), &s).unwrap();
        let marks = r#"{"releases":[{"dir":"/data/music/A/B","physical":true}]}"#;
        apply_cover_marks_json(&c, marks, Some(&v.to_string()), &s).unwrap();
        let list = list_elsewhere(&c).unwrap();
        assert_eq!(list.len(), 2);
        let vinyl = list.iter().find(|a| a.album == "Vinyl only").unwrap();
        assert_eq!((vinyl.year, vinyl.here), (Some(1998), false));
        let b = list.iter().find(|a| a.album == "B").unwrap();
        assert_eq!((b.year, b.collections.clone(), b.label.as_deref()), (Some(1999), vec![4], Some("A B")));
        assert_eq!(b.mark.as_ref().unwrap()["physical"], true);
        assert!(list.iter().all(|a| a.id < ID_BASE));

        // Copied over and scanned: an album like any other, with its mark.
        c.execute("INSERT INTO albums (artist, album, dir) VALUES ('A', 'B', '/Users/a/lib/A/B')", []).unwrap();
        apply_catalogue_json(&c, &v.to_string(), &s).unwrap();
        assert_eq!(apply_cover_marks_json(&c, marks, Some(&v.to_string()), &s).unwrap(), 1);
        assert_eq!(missing(&c), ["Vinyl only"]);
    }

    #[test]
    fn a_folder_with_only_a_cover_shows_it() {
        let root = std::env::temp_dir().join(format!("nplay-elsewhere-{}", std::process::id()));
        let dir = root.join("A/B");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cover.jpg"), b"x").unwrap();
        let (c, s) = library(&[("music", root.to_str().unwrap())], &[]);
        apply_catalogue_json(&c, &file(&[("A", "B")]), &s).unwrap();
        let cover = list_elsewhere(&c).unwrap()[0].cover_path.clone();
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(cover.as_deref(), dir.join("cover.jpg").to_str());
    }

    /// Against a COPY of a real library: NPLAY_TEST_DB, NPLAY_CATALOGUE,
    /// NPLAY_ROOTS ("name=path,…").
    #[test]
    #[ignore]
    fn on_a_copied_library() {
        let c = Connection::open(std::env::var("NPLAY_TEST_DB").unwrap()).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        let given = std::env::var("NPLAY_ROOTS").unwrap();
        let pairs: Vec<(&str, &str)> = given.split(',').filter_map(|p| p.split_once('=')).collect();
        let (_, s) = library(&pairs, &[]);
        let raw = std::fs::read_to_string(std::env::var("NPLAY_CATALOGUE").unwrap()).unwrap();
        let t = std::time::Instant::now();
        let n = apply_catalogue_json(&c, &raw, &s).unwrap();
        println!("matched {n} elsewhere {} in {:?}", missing(&c).len(), t.elapsed());
        for a in list_elsewhere(&c).unwrap().iter().take(20) {
            println!("  {} | {} | cover {}", a.artist, a.album, a.cover_path.is_some());
        }
    }
}
