//! Tracks of a mix's tracklist the user starred: a star means "of interest".
//!
//! Stars exist nowhere else and no scan brings them back, so nothing here
//! deletes one: a star taken away is kept, marked off, with the time. The names
//! are what is kept. The keys that decide whether two names are one track are
//! worked out from them on every read, so better matching rules cannot lose a
//! star. See docs/ndj-sync-design-2026-12-29.md, § 8.

use crate::owned::{find, keys_of, normalize_field, Key, Owned, Wanted};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// `starred`, the table before this one, is only read: it stays as the copy, and
/// an older nplay still finds its stars there.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS stars (
  id         INTEGER PRIMARY KEY,
  artist     TEXT NOT NULL,
  title      TEXT NOT NULL,
  mix_path   TEXT NOT NULL,
  mix_artist TEXT,
  mix_title  TEXT,
  -- Where the line stood, for a track with no name to go by.
  line       INTEGER,
  line_count INTEGER,
  before     TEXT,
  after      TEXT,
  is_on      INTEGER NOT NULL DEFAULT 1,
  starred_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
  changed_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
  -- The row of `starred` it was copied from.
  old_key    TEXT UNIQUE
);
";

/// A mix: its file, and the names its tracklist gives it, if any.
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Mix {
    pub path: String,
    pub artist: Option<String>,
    pub title: Option<String>,
}

#[derive(Serialize)]
pub struct Mark {
    pub owned: Vec<Owned>,
    pub starred: bool,
}

/// A star as the list of them shows it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    pub id: i64,
    pub artist: String,
    pub title: String,
    pub mix: Mix,
    /// Has a name, so it is the same track in every mix.
    pub named: bool,
    pub owned: Vec<Owned>,
}

struct Star {
    id: i64,
    track: Wanted,
    mix: Mix,
    line: Option<usize>,
    line_count: Option<usize>,
    before: Option<String>,
    after: Option<String>,
    on: bool,
    keys: Vec<Key>,
}

fn text(t: &Wanted) -> String {
    format!("{} - {}", normalize_field(&t.artist), normalize_field(&t.title))
}

fn same_mix(a: &Mix, b: &Mix) -> bool {
    let name = |m: &Mix| {
        let n = |s: &Option<String>| s.as_deref().map(normalize_field).filter(|s| !s.is_empty());
        n(&m.artist).zip(n(&m.title))
    };
    a.path == b.path || (name(a).is_some() && name(a) == name(b))
}

/// Bring over the stars kept in the older table, once each. One the user has
/// since taken away has its row here already, so it does not come back.
fn bring_over(conn: &Connection) -> rusqlite::Result<()> {
    let mut stmt = conn.prepare(
        "SELECT key, artist, title, mix, starred_at FROM starred
          WHERE key NOT IN (SELECT old_key FROM stars WHERE old_key IS NOT NULL)",
    )?;
    let old = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (key, artist, title, mix, at) in old {
        // An unknown track was kept as `line:<index>:<path>`.
        let line: Option<i64> =
            key.strip_prefix("line:").and_then(|k| k.split_once(':')).and_then(|(n, _)| n.parse().ok());
        conn.execute(
            "INSERT OR IGNORE INTO stars (artist, title, mix_path, line, starred_at, changed_at, old_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
            params![artist, title, mix, line, at, key],
        )?;
    }
    Ok(())
}

fn load(conn: &Connection) -> Result<Vec<Star>, String> {
    let read = || -> rusqlite::Result<Vec<Star>> {
        bring_over(conn)?;
        let mut stmt = conn.prepare(
            "SELECT id, artist, title, mix_path, mix_artist, mix_title, line, line_count, before, after, is_on
               FROM stars ORDER BY starred_at DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let track = Wanted { artist: r.get(1)?, title: r.get(2)? };
            let place = |i: usize| r.get::<_, Option<i64>>(i).map(|n| n.and_then(|n| usize::try_from(n).ok()));
            Ok(Star {
                id: r.get(0)?,
                keys: keys_of(&track.artist, &track.title),
                track,
                mix: Mix { path: r.get(3)?, artist: r.get(4)?, title: r.get(5)? },
                line: place(6)?,
                line_count: place(7)?,
                before: r.get(8)?,
                after: r.get(9)?,
                on: r.get(10)?,
            })
        })?;
        rows.collect()
    };
    read().map_err(|e| e.to_string())
}

/// The place in this mix's list of a star on an unknown track, or `None` when
/// that is not certain: a wrong track starred is worse than a star with no place.
fn place(star: &Star, mix: &Mix, texts: &[String]) -> Option<usize> {
    if !same_mix(&star.mix, mix) {
        return None;
    }
    let own = text(&star.track);
    let same: Vec<usize> = (0..texts.len()).filter(|&i| texts[i] == own).collect();
    let (Some(before), Some(after)) = (&star.before, &star.after) else {
        // From the older table: the line number is all there is.
        return star.line.filter(|i| same.contains(i));
    };
    let (prev, next) = (|i: usize| around(texts, i).0, |i: usize| around(texts, i).1);
    let both: Vec<usize> = same.iter().copied().filter(|&i| prev(i) == *before && next(i) == *after).collect();
    match both[..] {
        [i] => return Some(i),
        // Alike on every side, as in a run of unknowns. The number settles it
        // only while no line was added or taken away.
        [_, ..] => return star.line.filter(|i| both.contains(i) && star.line_count == Some(texts.len())),
        [] => {}
    }
    // One neighbour was corrected or moved. The other must say something.
    let one: Vec<usize> = same
        .into_iter()
        .filter(|&i| (prev(i) == *before && *before != own) || (next(i) == *after && *after != own))
        .collect();
    if let [i] = one[..] { Some(i) } else { None }
}

/// The lines before and after, empty at either end of the list.
fn around(texts: &[String], i: usize) -> (String, String) {
    let at = |j: Option<usize>| j.and_then(|j| texts.get(j)).cloned().unwrap_or_default();
    (at(i.checked_sub(1)), at(Some(i + 1)))
}

fn shares_key(a: &[Key], b: &[Key]) -> bool {
    a.iter().any(|k| b.contains(k))
}

/// Which stars stand for line `i`.
fn on_line<'a>(stars: &'a [Star], mix: &'a Mix, texts: &'a [String], keys: &'a [Key], i: usize) -> impl Iterator<Item = &'a Star> {
    stars.iter().filter(move |s| {
        if s.keys.is_empty() { keys.is_empty() && place(s, mix, texts) == Some(i) } else { shares_key(&s.keys, keys) }
    })
}

/// For each line of a mix, the releases that hold the track, and its star.
pub fn marks(conn: &Connection, mix: &Mix, lines: Vec<Wanted>) -> Result<Vec<Mark>, String> {
    let stars = load(conn)?;
    // Older stars know their mix by its file only: give them its names too.
    if mix.title.is_some() && stars.iter().any(|s| s.mix.path == mix.path && s.mix.title.is_none()) {
        let _ = conn.execute(
            "UPDATE stars SET mix_artist = ?1, mix_title = ?2 WHERE mix_path = ?3 AND mix_title IS NULL",
            params![mix.artist, mix.title, mix.path],
        );
    }
    let on: Vec<Star> = stars.into_iter().filter(|s| s.on).collect();
    let texts: Vec<String> = lines.iter().map(text).collect();
    let starred: Vec<bool> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| on_line(&on, mix, &texts, &keys_of(&l.artist, &l.title), i).next().is_some())
        .collect();
    let owned = find(conn, &lines)?;
    Ok(owned.into_iter().zip(starred).map(|(owned, starred)| Mark { owned, starred }).collect())
}

/// Star line `index` of a mix, or take its star away.
pub fn set(conn: &Connection, mix: &Mix, lines: &[Wanted], index: usize, on: bool) -> Result<(), String> {
    let line = lines.get(index).ok_or("no such line")?;
    let stars = load(conn)?;
    let texts: Vec<String> = lines.iter().map(text).collect();
    let keys = keys_of(&line.artist, &line.title);
    let there: Vec<&Star> = on_line(&stars, mix, &texts, &keys, index).collect();
    if !on {
        return there.iter().filter(|s| s.on).try_for_each(|s| switch(conn, s.id, false));
    }
    if there.iter().any(|s| s.on) {
        return Ok(());
    }
    if let Some(s) = there.first() {
        return switch(conn, s.id, true);
    }
    let (before, after) = around(&texts, index);
    conn.execute(
        "INSERT INTO stars (artist, title, mix_path, mix_artist, mix_title, line, line_count, before, after)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            line.artist, line.title, mix.path, mix.artist, mix.title,
            index as i64, lines.len() as i64, before, after
        ],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

fn switch(conn: &Connection, id: i64, on: bool) -> Result<(), String> {
    conn.execute("UPDATE stars SET is_on = ?2, changed_at = strftime('%s','now') WHERE id = ?1", params![id, on])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Every star, the newest first, each track once.
pub fn list(conn: &Connection) -> Result<Vec<Listed>, String> {
    let mut seen: HashSet<Key> = HashSet::new();
    let stars: Vec<Star> = load(conn)?
        .into_iter()
        .filter(|s| s.on)
        .filter(|s| {
            let again = s.keys.iter().any(|k| seen.contains(k));
            seen.extend(s.keys.iter().cloned());
            !again
        })
        .collect();
    let wanted: Vec<Wanted> =
        stars.iter().map(|s| Wanted { artist: s.track.artist.clone(), title: s.track.title.clone() }).collect();
    let owned = find(conn, &wanted)?;
    Ok(stars
        .into_iter()
        .zip(owned)
        .map(|(s, owned)| Listed {
            id: s.id,
            artist: s.track.artist,
            title: s.track.title,
            mix: s.mix,
            named: !s.keys.is_empty(),
            owned,
        })
        .collect())
}

/// Star or unstar from the list, where a track may stand for more than one row.
pub fn set_by_id(conn: &Connection, id: i64, on: bool) -> Result<(), String> {
    let stars = load(conn)?;
    let star = stars.iter().find(|s| s.id == id).ok_or("no such star")?;
    if on {
        return switch(conn, id, true);
    }
    stars
        .iter()
        .filter(|s| s.on && (s.id == id || shares_key(&s.keys, &star.keys)))
        .try_for_each(|s| switch(conn, s.id, false))
}

/// The stars on unknown tracks of this mix that no longer have a sure place.
pub fn unplaced(conn: &Connection, mix: &Mix, lines: &[Wanted]) -> Result<Vec<i64>, String> {
    let texts: Vec<String> = lines.iter().map(text).collect();
    Ok(load(conn)?
        .iter()
        .filter(|s| s.on && s.keys.is_empty() && same_mix(&s.mix, mix) && place(s, mix, &texts).is_none())
        .map(|s| s.id)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::SCHEMA).unwrap();
        c.execute_batch(SCHEMA).unwrap();
        c.execute_batch(
            "ALTER TABLE albums ADD COLUMN label TEXT; ALTER TABLE albums ADD COLUMN catalog TEXT;
             INSERT INTO albums (artist, album, dir) VALUES ('The Tuss', 'Confederation Trough', 'd');
             INSERT INTO tracks (album_id, title, path) VALUES (last_insert_rowid(), 'Alspacka', 'p');",
        )
        .unwrap();
        c
    }

    fn mix(path: &str) -> Mix {
        Mix { path: path.into(), artist: None, title: None }
    }

    fn named(path: &str) -> Mix {
        Mix { path: path.into(), artist: Some("Rob Hall".into()), title: Some("White Knuckle".into()) }
    }

    /// `artist - title` lines.
    fn lines(list: &[&str]) -> Vec<Wanted> {
        list.iter()
            .map(|l| {
                let (a, t) = l.split_once(" - ").unwrap_or(("", l));
                Wanted { artist: a.into(), title: t.into() }
            })
            .collect()
    }

    /// The numbers of the starred lines.
    fn starred(c: &Connection, m: &Mix, list: &[&str]) -> Vec<usize> {
        let got = marks(c, m, lines(list)).unwrap();
        (0..got.len()).filter(|&i| got[i].starred).collect()
    }

    fn rows(c: &Connection) -> i64 {
        c.query_row("SELECT count(*) FROM stars", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_named_star_shows_in_every_mix_and_beside_the_disc() {
        let c = db();
        let one = ["Doc Scott - Surgery", "The Tuss - Alspacka"];
        set(&c, &mix("/1"), &lines(&one), 0, true).unwrap();
        set(&c, &mix("/1"), &lines(&one), 0, true).unwrap();
        set(&c, &mix("/1"), &lines(&one), 1, true).unwrap();
        assert_eq!(rows(&c), 2, "starring twice is one star");
        assert_eq!(starred(&c, &mix("/2"), &["x - y", "doc scott - surgery"]), [1]);
        let both = marks(&c, &mix("/2"), lines(&["the tuss - alspacka"])).unwrap();
        assert_eq!((both[0].owned.len(), both[0].starred), (1, true));
    }

    #[test]
    fn a_star_taken_away_is_kept_and_can_come_back() {
        let c = db();
        let l = ["Doc Scott - Surgery"];
        set(&c, &mix("/1"), &lines(&l), 0, true).unwrap();
        set(&c, &mix("/2"), &lines(&l), 0, false).unwrap();
        assert_eq!((starred(&c, &mix("/1"), &l), list(&c).unwrap().len(), rows(&c)), (vec![], 0, 1));
        set(&c, &mix("/1"), &lines(&l), 0, true).unwrap();
        assert_eq!((starred(&c, &mix("/1"), &l), rows(&c)), (vec![0], 1));
    }

    #[test]
    fn a_remix_worded_another_way_has_the_same_star() {
        let c = db();
        set(&c, &mix("/1"), &lines(&["a - b (c mix)"]), 0, true).unwrap();
        assert_eq!(starred(&c, &mix("/2"), &["a - b (remixed by c)", "a - b", "a - b (d mix)"]), [0]);
        set(&c, &mix("/2"), &lines(&["a - b (remixed by c)"]), 0, false).unwrap();
        assert!(starred(&c, &mix("/1"), &["a - b (c mix)"]).is_empty());
    }

    #[test]
    fn an_unknown_star_moves_with_its_line_and_its_mix() {
        let c = db();
        let was = ["a - b", "ID - ID", "c - d", "ID - ID", "e - f"];
        set(&c, &named("/old/9.mp3"), &lines(&was), 3, true).unwrap();
        assert_eq!(starred(&c, &named("/old/9.mp3"), &was), [3]);
        assert_eq!(starred(&c, &named("/new/9.mp3"), &was), [3], "the file moved");
        assert!(starred(&c, &mix("/other"), &was).is_empty(), "another mix");
        let m = named("/old/9.mp3");
        let added = ["new - one", "a - b", "ID - ID", "c - d", "ID - ID", "e - f"];
        assert_eq!(starred(&c, &m, &added), [4]);
        let fixed = ["a - b", "ID - ID", "c - dd", "ID - ID", "e - f"];
        assert_eq!(starred(&c, &m, &fixed), [3], "a neighbour's name was corrected");
    }

    #[test]
    fn an_unknown_star_with_no_sure_place_is_listed_not_moved() {
        let c = db();
        let m = named("/9.mp3");
        let was = ["a - b", "ID - ID", "c - d", "ID - ID"];
        set(&c, &m, &lines(&was), 1, true).unwrap();
        assert!(unplaced(&c, &m, &lines(&was)).unwrap().is_empty());
        let found = ["a - b", "Doc Scott - Surgery", "c - d", "ID - ID"];
        assert!(starred(&c, &m, &found).is_empty());
        assert_eq!(unplaced(&c, &m, &lines(&found)).unwrap().len(), 1);
        assert_eq!(list(&c).unwrap().len(), 1);
    }

    #[test]
    fn in_a_run_of_unknowns_the_number_counts_only_while_nothing_was_added() {
        let c = db();
        let m = named("/9.mp3");
        let run = ["a - b", "ID", "ID", "ID", "ID", "c - d"];
        set(&c, &m, &lines(&run), 2, true).unwrap();
        assert_eq!(starred(&c, &m, &run), [2]);
        assert!(starred(&c, &m, &["x - y", "a - b", "ID", "ID", "ID", "ID", "c - d"]).is_empty());
    }

    #[test]
    fn older_stars_come_over_once_and_their_table_is_left_alone() {
        let c = db();
        c.execute_batch(
            "INSERT INTO starred (key, artist, title, mix, starred_at) VALUES
               ('an old rule', 'Doc Scott', 'Surgery', '/1', 100),
               ('line:1:/1', 'ID', 'ID', '/1', 200);",
        )
        .unwrap();
        let l = ["Doc Scott - Surgery", "ID - ID", "ID - ID"];
        let m = Mix { path: "/1".into(), ..named("") };
        assert_eq!(starred(&c, &m, &l), [0, 1]);
        assert_eq!(list(&c).unwrap()[0].mix, m, "the mix's names were added");
        set(&c, &m, &lines(&l), 0, false).unwrap();
        assert_eq!(starred(&c, &m, &l), [1], "one taken away does not come back");
        let old: i64 = c.query_row("SELECT count(*) FROM starred", [], |r| r.get(0)).unwrap();
        assert_eq!((old, rows(&c)), (2, 2));
    }

    #[test]
    fn the_list_has_each_track_once_and_unstars_all_of_it() {
        let c = db();
        c.execute_batch(
            "INSERT INTO stars (artist, title, mix_path) VALUES
               ('a', 'b (c mix)', '/1'), ('a', 'b (remixed by c)', '/2'), ('The Tuss', 'Alspacka', '/1');",
        )
        .unwrap();
        let all = list(&c).unwrap();
        assert_eq!(all.iter().map(|s| s.owned.len()).collect::<Vec<_>>(), [1, 0]);
        set_by_id(&c, all[1].id, false).unwrap();
        assert_eq!(list(&c).unwrap().len(), 1);
        set_by_id(&c, all[1].id, true).unwrap();
        assert_eq!(list(&c).unwrap().len(), 2);
    }
}
