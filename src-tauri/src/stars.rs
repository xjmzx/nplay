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
    starred_at: i64,
    changed_at: i64,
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
            "SELECT id, artist, title, mix_path, mix_artist, mix_title, line, line_count, before, after, is_on,
                    starred_at, changed_at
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
                starred_at: r.get(11)?,
                changed_at: r.get(12)?,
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

/// A star as it travels to one's other devices: names, never a path or a key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    artist: String,
    title: String,
    mix_artist: Option<String>,
    mix_title: Option<String>,
    /// A star taken away travels too, or it would come back.
    pub on: bool,
    starred_at: i64,
    changed_at: i64,
}

#[derive(Serialize, Default, Clone, Debug, PartialEq)]
pub struct Merged {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// The stars that can travel, and how many of those on can't: one on an unknown
/// track has no name to go by.
pub fn said(conn: &Connection) -> Result<(Vec<Said>, usize), String> {
    let (named, unknown): (Vec<Star>, Vec<Star>) = load(conn)?.into_iter().partition(|s| !s.keys.is_empty());
    let file = |path: &str| {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        Some(name.rsplit_once('.').map_or(name, |(n, _)| n).to_string()).filter(|n| !n.is_empty())
    };
    let out = named
        .into_iter()
        .map(|s| Said {
            artist: s.track.artist,
            title: s.track.title,
            mix_title: s.mix.title.or_else(|| file(&s.mix.path)),
            mix_artist: s.mix.artist,
            on: s.on,
            starred_at: s.starred_at,
            changed_at: s.changed_at,
        })
        .collect();
    Ok((out, unknown.iter().filter(|s| s.on).count()))
}

/// Bring in another device's stars: for each track the latest change wins. One
/// that isn't in `said` is left as it is.
pub fn merge(conn: &Connection, said: &[Said], now: i64) -> Result<Merged, String> {
    let mut stars = load(conn)?;
    let mut out = Merged::default();
    let sql = |e: rusqlite::Error| e.to_string();
    for s in said {
        let keys = keys_of(&s.artist, &s.title);
        if keys.is_empty() {
            continue;
        }
        // A clock that runs ahead must not win for ever.
        let at = s.changed_at.min(now);
        let name = if s.artist.is_empty() { s.title.clone() } else { format!("{} - {}", s.artist, s.title) };
        let here: Vec<usize> = (0..stars.len()).filter(|&i| shares_key(&stars[i].keys, &keys)).collect();
        let Some(&newest) = here.iter().max_by_key(|&&i| stars[i].changed_at) else {
            conn.execute(
                "INSERT INTO stars (artist, title, mix_path, mix_artist, mix_title, is_on, starred_at, changed_at)
                 VALUES (?1, ?2, '', ?3, ?4, ?5, ?6, ?7)",
                params![s.artist, s.title, s.mix_artist, s.mix_title, s.on, s.starred_at.min(now), at],
            )
            .map_err(sql)?;
            if s.on {
                out.added.push(name);
            }
            stars.push(Star {
                id: conn.last_insert_rowid(),
                track: Wanted { artist: s.artist.clone(), title: s.title.clone() },
                mix: Mix { path: String::new(), artist: s.mix_artist.clone(), title: s.mix_title.clone() },
                line: None,
                line_count: None,
                before: None,
                after: None,
                on: s.on,
                starred_at: s.starred_at,
                changed_at: at,
                keys,
            });
            continue;
        };
        let on = here.iter().any(|&i| stars[i].on);
        let was = stars[newest].changed_at;
        // At the same moment, the star stays.
        if at < was || (at == was && (on || !s.on)) {
            continue;
        }
        // Off is for every row of the track, on for one of them.
        let rows = if s.on { vec![newest] } else { here };
        for i in rows {
            conn.execute("UPDATE stars SET is_on = ?2, changed_at = ?3 WHERE id = ?1", params![stars[i].id, s.on, at]).map_err(sql)?;
            (stars[i].on, stars[i].changed_at) = (s.on, at);
        }
        match (on, s.on) {
            (false, true) => out.added.push(name),
            (true, false) => out.removed.push(name),
            _ => {}
        }
    }
    Ok(out)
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
    fn stars_from_another_device_join_and_the_latest_change_wins() {
        let (pc, phone) = (db(), db());
        let at = |c: &Connection, title: &str, on: bool, t: i64| {
            c.execute("DELETE FROM stars WHERE title = ?1", [title]).unwrap();
            c.execute("INSERT INTO stars (artist, title, mix_path, is_on, starred_at, changed_at) VALUES ('a', ?1, '/m/Mix 1.mp3', ?2, 50, ?3)", params![title, on, t]).unwrap();
        };
        let on = |c: &Connection| {
            let mut v: Vec<String> = list(c).unwrap().into_iter().map(|s| s.title).collect();
            v.sort();
            v
        };
        for (title, here, there) in [
            ("both", Some((true, 100)), Some((true, 200))),
            ("gone there", Some((true, 100)), Some((false, 200))),
            ("gone there first", Some((true, 200)), Some((false, 100))),
            ("same moment", Some((true, 100)), Some((false, 100))),
            ("only here", Some((true, 100)), None),
            ("only there", None, Some((true, 100))),
            ("gone, never here", None, Some((false, 100))),
        ] {
            if let Some((o, t)) = here { at(&pc, title, o, t) }
            if let Some((o, t)) = there { at(&phone, title, o, t) }
        }
        phone.execute("INSERT INTO stars (artist, title, mix_path) VALUES ('ID', 'ID', '/m/x.mp3')", []).unwrap();
        let (from_phone, left) = said(&phone).unwrap();
        assert_eq!((from_phone.len(), left), (6, 1));
        assert_eq!(from_phone[0].mix_title.as_deref(), Some("Mix 1"), "no path, its name");
        let got = merge(&pc, &from_phone, 1000).unwrap();
        assert_eq!((got.added, got.removed), (vec!["a - only there".to_string()], vec!["a - gone there".to_string()]));
        let want = ["both", "gone there first", "only here", "only there", "same moment"];
        assert_eq!(on(&pc), want);
        assert_eq!(merge(&pc, &from_phone, 1000).unwrap(), Merged::default(), "twice is once");
        // An empty device takes everything and removes nothing.
        assert_eq!(merge(&pc, &[], 1000).unwrap(), Merged::default());
        merge(&phone, &said(&pc).unwrap().0, 1000).unwrap();
        phone.execute("DELETE FROM stars WHERE title = 'ID'", []).unwrap();
        assert_eq!(on(&phone), want);
        // A device whose clock is ahead doesn't win for ever.
        let ahead = Said { changed_at: 9_999_999, on: false, ..said(&pc).unwrap().0.into_iter().find(|s| s.title == "both").unwrap() };
        merge(&pc, &[ahead], 1000).unwrap();
        at(&phone, "both", true, 1001);
        assert_eq!(merge(&pc, &said(&phone).unwrap().0, 1002).unwrap().added, ["a - both"]);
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
