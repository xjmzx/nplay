use super::*;
use crate::{album_tracks, albums_of, apply_catalogue_json, owned, relink, SCHEMA};

/// (title, disc, number, length)
type T<'a> = (&'a str, Option<i64>, i64, f64);

fn library(albums: &[(&str, &[T])]) -> Connection {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(SCHEMA).unwrap();
    c.execute_batch(place::SCHEMA).unwrap();
    for col in ["label", "catalog", "collections", "mark", "source"] {
        c.execute(&format!("ALTER TABLE albums ADD COLUMN {col} TEXT"), []).unwrap();
    }
    for (dir, ts) in albums {
        c.execute(
            "INSERT INTO albums (artist, album, dir, track_count) VALUES ('A', ?1, ?1, ?2)",
            params![dir, ts.len() as i64],
        )
        .unwrap();
        let id = c.last_insert_rowid();
        for (title, disc, no, len) in *ts {
            c.execute(
                "INSERT INTO tracks (album_id, path, title, disc_no, track_no, duration) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, format!("{dir}/{no:02} {title}"), title, disc, no, len],
            )
            .unwrap();
        }
    }
    c
}

fn file(release: &str, copies: &[&str]) -> String {
    let copies: Vec<_> = copies.iter().map(|d| serde_json::json!({"dir": d})).collect();
    serde_json::json!({"version": 2, "releases": [{"dir": release, "label": "L", "mergedFolders": copies}]}).to_string()
}

fn shown(c: &Connection, album: usize) -> Vec<String> {
    let a = &albums_of(c, "music").unwrap()[album];
    let ts = album_tracks(c, a.id).unwrap();
    assert_eq!(ts.len() as i64, a.track_count);
    assert!(ts.iter().all(|t| t.album_id == a.id));
    ts.into_iter().map(|t| t.path).collect()
}

#[test]
fn the_other_copy_fills_what_the_kept_one_lacks() {
    let c = library(&[
        ("/m/Ob", &[("One", None, 1, 100.0), ("Three", None, 3, 300.0)]),
        ("/a/Ob", &[("one", Some(1), 1, 100.1), ("Two", Some(1), 2, 200.0)]),
        ("/a/Other", &[("One", Some(1), 1, 100.0)]),
    ]);
    apply_catalogue_json(&c, &file("/m/Ob", &["/a/Ob"]), &[]).unwrap();
    assert_eq!(albums_of(&c, "music").unwrap().len(), 2);
    // In the order of the numbers, though only Apple's name a disc.
    assert_eq!(shown(&c, 1), ["/m/Ob/01 One", "/a/Ob/02 Two", "/m/Ob/03 Three"]);
    assert_eq!(albums_of(&c, "music").unwrap()[1].copies, [2]);
    // Joining again changes nothing; an ndisc that no longer says so undoes it.
    apply_catalogue_json(&c, &file("/m/Ob", &["/a/Ob"]), &[]).unwrap();
    assert_eq!(shown(&c, 1).len(), 3);
    apply_catalogue_json(&c, &file("/m/Ob", &[]), &[]).unwrap();
    assert_eq!(albums_of(&c, "music").unwrap().len(), 3);
    assert_eq!(c.query_row("SELECT SUM(spare) FROM tracks", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn a_track_is_left_out_only_when_it_is_surely_the_same() {
    let c = library(&[
        ("/m/F", &[("Œillet", None, 1, 373.2), ("Untitled", None, 2, 60.0), ("Mix", None, 3, 200.0), ("Short", None, 4, 50.0)]),
        ("/a/F", &[("Oeillet", Some(1), 1, 373.3), ("Untitled", Some(1), 2, 60.0), ("Untitled", Some(1), 5, 60.0),
                   ("Mix", Some(1), 3, 260.0), ("Else", Some(1), 4, 53.0)]),
    ]);
    apply_catalogue_json(&c, &file("/m/F", &["/a/F"]), &[]).unwrap();
    let extra: Vec<String> = shown(&c, 0).into_iter().filter(|p| p.starts_with("/a")).collect();
    assert_eq!(extra, ["/a/F/03 Mix", "/a/F/04 Else", "/a/F/05 Untitled"]);
}

#[test]
fn an_unplayable_kept_file_hides_nothing_and_two_copies_add_a_track_once() {
    let c = library(&[
        ("/m/X", &[("One", None, 1, 100.0)]),
        ("/a/X", &[("One", None, 1, 100.0), ("Two", None, 2, 200.0)]),
        ("/b/X", &[("Two", None, 2, 200.0)]),
    ]);
    c.execute("UPDATE tracks SET playable = 0 WHERE id = 1", []).unwrap();
    apply_catalogue_json(&c, &file("/m/X", &["/a/X", "/b/X"]), &[]).unwrap();
    assert_eq!(shown(&c, 0), ["/a/X/01 One", "/m/X/01 One", "/a/X/02 Two"]);
}

#[test]
fn a_copy_never_takes_a_releases_own_album_or_joins_one_that_is_not_here() {
    let one: &[T] = &[("One", None, 1, 100.0)];
    let c = library(&[("/m/X", one), ("/m/Y", one), ("/a/Z", one)]);
    let json = r#"{"releases":[{"dir":"/m/X","mergedFolders":[{"dir":"/m/Y"},{"dir":"/m/X"},{"dir":"/gone"}]},
        {"dir":"/m/Y"},{"dir":"/m/Z","mergedFolders":[{"dir":"/a/Z"}]}]}"#;
    apply_catalogue_json(&c, json, &[]).unwrap();
    assert_eq!(albums_of(&c, "music").unwrap().len(), 3);
}

#[test]
fn another_devices_copies_are_found_by_their_place() {
    let one: &[T] = &[("One", None, 1, 100.0)];
    let source = |name: &str, path: &str| LibrarySource {
        name: name.into(), path: path.into(), primary: false, exists: true, covers: None,
    };
    let json = r#"{"roots":{"music":"/data/music","apple":"/data/apple"},"releases":[
        {"dir":"/data/music/A/X","root":"music","relpath":"A/X",
         "mergedFolders":[{"dir":"/data/apple/A/X","root":"apple","relpath":"A/X"}]}]}"#;
    let both = library(&[("/h/lib/A/X", one), ("/h/apple/A/X", one)]);
    let s = [source("music", "/h/lib"), source("apple", "/h/apple")];
    assert_eq!(apply_catalogue_json(&both, json, &s).unwrap(), 1);
    assert_eq!(shown(&both, 0), ["/h/lib/A/X/01 One"]);
    // Only one folder there, which fits them both: it is the release.
    let c = library(&[("/h/lib/A/X", one)]);
    assert_eq!(apply_catalogue_json(&c, json, &s[..1]).unwrap(), 1);
    assert_eq!(shown(&c, 0).len(), 1);
}

#[test]
fn playlists_and_tracklists_see_one_album() {
    let c = library(&[("/m/X", &[("One", None, 1, 100.0)]), ("/a/X", &[("One", None, 1, 100.0)])]);
    apply_catalogue_json(&c, &file("/m/X", &["/a/X"]), &[]).unwrap();
    let find = |path: &str| {
        let e = relink::Entry {
            path: path.into(), title: "One".into(), artist: Some("A".into()), duration: Some(100.0), ..Default::default()
        };
        relink::find(&c, &[e]).unwrap().remove(0).unwrap()
    };
    // The very file where it is named, in the album it is shown in; by name, the
    // one that is listed, though the other's path comes first.
    assert_eq!((find("/a/X/01 One").path.as_str(), find("/a/X/01 One").album_id), ("/a/X/01 One", 1));
    assert_eq!(find("/gone").path, "/m/X/01 One");
    let w = owned::Wanted { artist: "A".into(), title: "One".into() };
    assert_eq!(owned::find(&c, &[w]).unwrap()[0].len(), 1);
}

/// A COPY of a real library: NPLAY_TEST_DB, and NPLAY_TEST_CATALOGUE.
#[test]
#[ignore]
fn on_a_copied_library() {
    let c = Connection::open(std::env::var("NPLAY_TEST_DB").unwrap()).unwrap();
    for q in ["ALTER TABLE albums ADD COLUMN merged_into INTEGER", "ALTER TABLE tracks ADD COLUMN spare INTEGER NOT NULL DEFAULT 0"] {
        let _ = c.execute(q, []);
    }
    let raw = std::fs::read_to_string(std::env::var("NPLAY_TEST_CATALOGUE").unwrap()).unwrap();
    let before = albums_of(&c, "music").unwrap().len();
    let t = std::time::Instant::now();
    apply_catalogue_json(&c, &raw, &[]).unwrap();
    println!("join {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let after = albums_of(&c, "music").unwrap();
    println!("list {:?}; {before} -> {} albums", t.elapsed(), after.len());
    for a in after.iter().filter(|a| !a.copies.is_empty()) {
        println!("{} / {}: {} tracks", a.artist, a.album, a.track_count);
        for t in album_tracks(&c, a.id).unwrap() {
            println!("  {:?} {} {:?}", t.track_no, t.title, t.codec);
        }
    }
}
