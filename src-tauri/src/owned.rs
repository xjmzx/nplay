//! Which tracks of a tracklist are in the user's library. That means exact matches only: artist and title must be the same
//! once spelling differences that mean nothing are gone. A near miss, such as
//! another remix, is not a match.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Names that stand for "not known", so two of them being equal says nothing.
const PLACEHOLDERS: &[&str] = &["", "id", "unknown", "untitled", "unknown artist", "various artists"];

#[derive(Deserialize)]
pub struct Wanted {
    pub artist: String,
    pub title: String,
}

/// A release in the library that holds the track. Label and catalogue number
/// come from ndisc's catalogue, where it has them.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Owned {
    pub artist: String,
    pub album: String,
    pub label: Option<String>,
    pub catalog: Option<String>,
}

/// ndisc's `master_key::normalize_field`, copied, so that the two agree on when
/// a name is the same. Accents, case and punctuation go, `&` and `+` are "and",
/// and `feat` and a leading `the` are dropped. Remix names stay.
pub fn normalize_field(s: &str) -> String {
    let base: String = s.nfkd().filter(|&c| !is_combining_mark(c)).collect();
    let mut cleaned = String::with_capacity(base.len());
    for c in base.to_lowercase().chars() {
        if c == '&' || c == '+' {
            cleaned.push_str(" and ");
        } else if c.is_alphanumeric() {
            cleaned.push(c);
        } else {
            cleaned.push(' ');
        }
    }
    let mut toks: Vec<&str> = cleaned
        .split_whitespace()
        .filter(|t| !["feat", "ft", "featuring"].contains(t))
        .collect();
    if toks.first() == Some(&"the") {
        toks.remove(0);
    }
    toks.join(" ")
}

/// The same people in either order: "Link & E621" is "E621 & Link". A "v" is a
/// "vs", but only between two names.
fn same_people(artist: &str) -> String {
    let toks: Vec<&str> = artist.split(' ').collect();
    let mut names: Vec<String> = vec![String::new()];
    for (i, t) in toks.iter().enumerate() {
        if ["and", "vs", "v", "versus"].contains(t) && i > 0 && i + 1 < toks.len() {
            names.push(String::new());
        } else {
            names.last_mut().unwrap().push_str(t);
        }
    }
    names.sort();
    names.join(" and ")
}

/// The same number however it is written: "Pt. II" is "Part 2". A title that
/// opens with the numeral keeps it, and a lone I, V or X is too often a letter.
fn same_number(title: &str) -> String {
    title
        .split(' ')
        .enumerate()
        .map(|(i, t)| match t {
            "pt" => "part",
            _ if i == 0 => t,
            "ii" => "2",
            "iii" => "3",
            "iv" => "4",
            "vi" => "6",
            "vii" => "7",
            "viii" => "8",
            "ix" => "9",
            t => t,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn key(artist: &str, title: &str) -> Option<(String, String)> {
    let k = (same_people(&normalize_field(artist)), same_number(&normalize_field(title)));
    let known = |s: &String| !PLACEHOLDERS.contains(&s.as_str());
    // Then without the spaces, as ndisc's duplicate check compares: "wheres" is
    // "where's", which the step above leaves as two words.
    (known(&k.0) && known(&k.1)).then(|| (k.0.replace(' ', ""), k.1.replace(' ', "")))
}

/// The same remix in other words: "(Boards of Canada Mix)" is "(Remixed By Boards
/// of Canada)". What is in brackets at the end is compared as a set of words,
/// without those that only say it is a remix; all the others must agree. The "("
/// in the key keeps it apart from those `key` makes.
fn key_of_version(artist: &str, title: &str) -> Option<(String, String)> {
    let inside = title.trim_end().strip_suffix([')', ']'])?;
    let (base, version) = inside.split_once(['(', '['])?;
    let (artist, base) = key(artist, base)?;
    let version = same_number(&normalize_field(version));
    let mut words: Vec<&str> =
        version.split_whitespace().filter(|w| !["mix", "remix", "remixed", "by"].contains(w)).collect();
    words.sort();
    words.dedup();
    (!words.is_empty()).then(|| (artist, format!("{base}({}", words.join(" "))))
}

/// The track as a tracklist names it by its record: "SKA 028 A1" is A1 on SKA028.
/// The rest must still be a real title. A catalogue number with no digit in it
/// is left out, being a plain word that could open any title.
fn key_with_catalog(artist: &str, catalog: &str, title: &str) -> Option<(String, String)> {
    key(artist, title)?;
    if !catalog.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    key(artist, &format!("{catalog} {title}"))
}

/// Artist and title as compared.
pub type Key = (String, String);

/// What a track goes by; none for one with no real name, such as "ID - ID".
pub fn keys_of(artist: &str, title: &str) -> Vec<Key> {
    [key(artist, title), key_of_version(artist, title)].into_iter().flatten().collect()
}

/// For each wanted track, the releases that hold it; empty when there is none.
pub fn find(conn: &Connection, wanted: &[Wanted]) -> Result<Vec<Vec<Owned>>, String> {
    let keys: Vec<Vec<Key>> = wanted.iter().map(|w| keys_of(&w.artist, &w.title)).collect();
    let mut found: HashMap<(String, String), Vec<Owned>> =
        keys.iter().flatten().map(|k| (k.clone(), Vec::new())).collect();
    if found.is_empty() {
        return Ok(vec![Vec::new(); wanted.len()]);
    }
    let mut stmt = conn
        .prepare(
            "SELECT t.title, a.artist, a.album, a.label, a.catalog, t.artist
               FROM tracks t JOIN albums f ON f.id = t.album_id
                             JOIN albums a ON a.id = COALESCE(f.merged_into, f.id)
              ORDER BY a.year, a.album COLLATE NOCASE, t.id",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        let col = |i: usize| r.get::<_, Option<String>>(i).map_err(|e| e.to_string());
        let title = col(0)?.unwrap_or_default();
        let owned = Owned {
            artist: col(1)?.unwrap_or_default(),
            album: col(2)?.unwrap_or_default(),
            label: col(3)?.filter(|s| !s.trim().is_empty()),
            catalog: col(4)?.filter(|s| !s.trim().is_empty()),
        };
        // A compilation is under "Various Artists" and a remix collection under
        // the remixer, so the track's own artist counts as well: from its tag,
        // or from a title kept as "Artist - Title".
        let own = col(5)?;
        let names = [
            Some((owned.artist.as_str(), title.as_str())),
            own.as_deref().map(|a| (a, title.as_str())),
            title.split_once(" - "),
        ];
        let catalog = owned.catalog.as_deref().unwrap_or("");
        let keys = names.into_iter().flatten().flat_map(|(a, t)| {
            [key(a, t), key_with_catalog(a, catalog, t), key_of_version(a, t)]
        });
        for k in keys.flatten() {
            if let Some(list) = found.get_mut(&k) {
                if !list.contains(&owned) {
                    list.push(owned.clone());
                }
            }
        }
    }
    Ok(keys
        .into_iter()
        .map(|ks| {
            let mut all: Vec<Owned> = Vec::new();
            for o in ks.iter().filter_map(|k| found.get(k)).flatten() {
                if !all.contains(o) {
                    all.push(o.clone());
                }
            }
            all
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn library(tracks: &[(&str, &str, &str)]) -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::SCHEMA).unwrap();
        c.execute_batch("ALTER TABLE albums ADD COLUMN label TEXT; ALTER TABLE albums ADD COLUMN catalog TEXT;")
            .unwrap();
        for (i, (artist, album, title)) in tracks.iter().enumerate() {
            c.execute(
                "INSERT INTO albums (artist, album, label, dir) VALUES (?1, ?2, '', ?3)",
                params![artist, album, i.to_string()],
            )
            .unwrap();
            c.execute(
                "INSERT INTO tracks (album_id, title, path) VALUES (last_insert_rowid(), ?1, ?2)",
                params![title, i.to_string()],
            )
            .unwrap();
        }
        c
    }

    fn albums(c: &Connection, artist: &str, title: &str) -> Vec<String> {
        let w = [Wanted { artist: artist.into(), title: title.into() }];
        find(c, &w).unwrap().remove(0).into_iter().map(|o| o.album).collect()
    }

    #[test]
    fn spelling_that_means_nothing_is_ignored() {
        let c = library(&[
            ("The Tuss", "Confederation Trough", "Alspacka"),
            ("Aleksi Perälä", "Project V", "Black Leicester"),
            ("\u{b5}-Ziq", "Lunatic Harness", "Hasty Boom Alert"),
            ("Bam Bam", "Where's Your Child", "Where's Your Child"),
        ]);
        assert_eq!(albums(&c, "bam bam", "wheres your child?"), ["Where's Your Child"]);
        assert_eq!(albums(&c, "the tuss", "alspacka"), ["Confederation Trough"]);
        assert_eq!(albums(&c, "aleksi perala", "black leicester"), ["Project V"]);
        assert_eq!(albums(&c, "\u{3bc}\u{2010}Ziq", "hasty boom alert"), ["Lunatic Harness"]);
    }

    #[test]
    fn a_compilation_track_is_found_by_its_own_artist() {
        let c = library(&[("Various Artists", "Soundboy Punishments", "Appleblim - Gold And Silver")]);
        assert_eq!(albums(&c, "appleblim", "gold and silver"), ["Soundboy Punishments"]);
        assert!(albums(&c, "shackleton", "gold and silver").is_empty());
    }

    #[test]
    fn a_track_is_found_under_its_own_artist_as_well_as_the_albums() {
        let c = library(&[("Aphex Twin", "26 Mixes For Cash", "Falling Free (Aphex Twin Remix)")]);
        c.execute("UPDATE tracks SET artist = 'Curve'", []).unwrap();
        for artist in ["curve", "aphex twin"] {
            assert_eq!(albums(&c, artist, "falling free (aphex twin remix)"), ["26 Mixes For Cash"]);
        }
        assert!(albums(&c, "curve", "falling free").is_empty());
    }

    #[test]
    fn names_in_either_order_and_numbers_in_either_style_match() {
        let c = library(&[
            ("E621 & Link", "Antacid", "Antacid"),
            ("E621 & Link", "Antacid", "Antacid II"),
            ("E621 & Link", "Remixes", "Antacid II (Jedi Knights Remix)"),
            ("Surgeon", "Whose Bad Hands Are These?", "Bad Hands, Pt. 2"),
            ("Ad Vanz v Gescom", "Split Series #2", "Viral"),
        ]);
        assert_eq!(albums(&c, "link & e621", "antacid 2"), ["Antacid"]);
        assert_eq!(albums(&c, "link + e621", "antacid 2 (jedi knights remix)"), ["Remixes"]);
        assert_eq!(albums(&c, "surgeon", "bad hands part ii"), ["Whose Bad Hands Are These?"]);
        assert_eq!(albums(&c, "gescom vs ad vanz", "viral"), ["Split Series #2"]);
        assert!(albums(&c, "link & e621", "antacid 3").is_empty());
        assert!(albums(&c, "link", "antacid 2").is_empty(), "one of two names is not both");
        assert!(albums(&c, "surgeon", "bad hands").is_empty());
    }

    #[test]
    fn a_catalogue_number_before_the_title_is_understood() {
        let c = library(&[
            ("Gescom", "A1 - D1", "A1"),
            ("Gescom", "Other", "A2"),
            ("Gescom", "Blank", "Untitled"),
            ("Pendle Coven", "Trig Point EP", "Angel"),
        ]);
        c.execute("UPDATE albums SET catalog = 'SKA028' WHERE artist = 'Gescom' AND album <> 'Other'", []).unwrap();
        c.execute("UPDATE albums SET catalog = 'LOVE' WHERE artist = 'Pendle Coven'", []).unwrap();
        for title in ["ska 028 a1", "SKA028.A1", "ska-028: a1", "a1"] {
            assert_eq!(albums(&c, "gescom", title), ["A1 - D1"], "{title}");
        }
        assert!(albums(&c, "gescom", "ska 028 a2").is_empty(), "A2 is on another record");
        assert!(albums(&c, "gescom", "ska 029 a1").is_empty());
        assert!(albums(&c, "gescom", "ska 028").is_empty(), "never by the number alone");
        assert!(albums(&c, "autechre", "ska 028 a1").is_empty());
        assert!(albums(&c, "gescom", "ska 028 untitled").is_empty());
        assert!(albums(&c, "pendle coven", "love angel").is_empty());
    }

    #[test]
    fn a_remix_is_the_same_however_it_is_worded() {
        let c = library(&[
            ("Mira Calix", "Pin Skeeling", "Sandsings (Remixed By Boards of Canada)"),
            ("Mira Calix", "Pin Skeeling 2", "Sandsings (Stylophone Mix)"),
            ("Mira Calix", "Pin Skeeling 3", "Sandsings"),
            ("Scorn", "Ellipsis", "Falling (Autechre - 'FR 13' Mix)"),
            ("Seefeel", "Pure, Impure", "Time to Find Me [AFX Slow mix]"),
            ("A", "Blank", "Untitled (Female Mix)"),
            ("B", "Plain", "Song (Remix)"),
        ]);
        assert_eq!(albums(&c, "mira calix", "sandsings (boards of canada mix)"), ["Pin Skeeling"]);
        assert_eq!(albums(&c, "scorn", "falling (fr 13 mix by autechre)"), ["Ellipsis"]);
        assert_eq!(albums(&c, "seefeel", "time to find me (slow afx remix)"), ["Pure, Impure"]);
        assert!(albums(&c, "seefeel", "time to find me (afx fast mix)").is_empty());
        assert!(albums(&c, "scorn", "falling (autechre mix)").is_empty(), "every word must agree");
        assert!(albums(&c, "a", "untitled (mix by female)").is_empty());
        assert!(albums(&c, "b", "song (mix)").is_empty(), "nothing says whose remix");
        assert_eq!(albums(&c, "mira calix", "sandsings"), ["Pin Skeeling 3"]);
    }

    #[test]
    fn a_letter_is_not_taken_for_a_number_or_a_versus() {
        assert_ne!(key("a", "planet v"), key("a", "planet 5"));
        assert_ne!(key("a", "iv"), key("a", "4"));
        assert_ne!(key("v vliezwei", "x"), key("vliezwei", "x"));
    }

    #[test]
    fn another_version_is_not_a_match() {
        let c = library(&[("Machinedrum", "A", "Machinedrum"), ("Gescom", "Key Nell", "Key Nell 2")]);
        assert!(albums(&c, "machinedrum", "machinedrum (brothomstates remix)").is_empty());
        assert!(albums(&c, "gescom", "key nell 3").is_empty());
    }

    #[test]
    fn a_placeholder_name_matches_nothing() {
        let c = library(&[("Mr. 76ix", "3", "Untitled"), ("ID", "X", "ID")]);
        assert!(albums(&c, "mr 76ix", "untitled").is_empty());
        assert!(albums(&c, "ID", "ID").is_empty());
    }

    #[test]
    fn answers_line_up_with_the_questions_and_list_every_release() {
        let c = library(&[("A", "One", "T"), ("A", "Two", "T"), ("B", "Three", "U")]);
        let w = |a: &str, t: &str| Wanted { artist: a.into(), title: t.into() };
        let got = find(&c, &[w("x", "y"), w("b", "u"), w("a", "t")]).unwrap();
        assert_eq!(got.iter().map(Vec::len).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(got[1][0].label, None, "an empty label is no label");
    }

    /// Against a real library and tracklist, read-only:
    /// `NPLAY_DB=… NPLAY_NDJ=… cargo test real_library -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_library() {
        let db = std::env::var("NPLAY_DB").expect("NPLAY_DB");
        let ndj = std::fs::read_to_string(std::env::var("NPLAY_NDJ").expect("NPLAY_NDJ")).unwrap();
        let c = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let wanted: Vec<Wanted> = ndj
            .lines()
            .map(|l| l.split_once(']').map_or(l, |(_, rest)| rest))
            .filter_map(|l| l.split_once(" - "))
            .map(|(a, t)| Wanted { artist: a.into(), title: t.into() })
            .collect();
        let began = std::time::Instant::now();
        let got = find(&c, &wanted).unwrap();
        println!("{} tracks in {:?}", wanted.len(), began.elapsed());
        for (w, o) in wanted.iter().zip(&got).filter(|(_, o)| !o.is_empty()) {
            println!("  {} - {} => {o:?}", w.artist, w.title);
        }
    }
}
