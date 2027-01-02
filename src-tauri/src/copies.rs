//! Showing the copies of one release as one album.
//!
//! nplay makes an album of each folder. Where ndisc merged two copies of a
//! release, such as one from Bandcamp and one from Apple Music, both folders are
//! still there, and `catalogue.json` names the other one under the release
//! (`mergedFolders`, ndisc 0.29.0). Its album then points at the release's
//! (`albums.merged_into`), and its tracks are listed there, except those the
//! release's own folder already has (`tracks.spare`). Nothing is removed from
//! the index, so a file's path still finds it.

use std::collections::BTreeMap;

use rusqlite::{params, Connection};

use crate::relink::{alike, split_number, SAME_LENGTH};
use crate::{match_dirs, place, CatalogueRelease, LibrarySource};

/// Two files with the same number on two copies of a release are one track, even
/// if it is spelled another way, when their lengths differ by less than this.
const SAME_NUMBERED: f64 = 1.0;

/// The albums of the folders merged into other releases, as (copy, release).
/// `found` is where each release is; one that isn't here has nothing to join.
pub fn locate(
    conn: &Connection,
    releases: &[&CatalogueRelease],
    found: &[Option<String>],
    roots: &BTreeMap<String, String>,
    sources: &[LibrarySource],
    albums: &[String],
) -> Result<Vec<(String, String)>, String> {
    let copies: Vec<(CatalogueRelease, &String)> = releases
        .iter()
        .zip(found)
        .filter_map(|(r, dir)| Some((r, dir.as_ref()?)))
        .flat_map(|(r, into)| {
            r.merged_folders.iter().map(move |f| {
                let f = CatalogueRelease {
                    dir: f.dir.clone(),
                    root: f.root.clone(),
                    relpath: f.relpath.clone(),
                    ..Default::default()
                };
                (f, into)
            })
        })
        .collect();
    if copies.is_empty() {
        return Ok(Vec::new());
    }
    // After the releases and beside them, so that a copy never takes an album
    // that is a release's own.
    let wanted: Vec<&str> = copies.iter().map(|(c, _)| c.dir.as_str()).collect();
    let own = |d: &String| found.iter().flatten().any(|f| f == d);
    let mut dirs = found.to_vec();
    dirs.extend(match_dirs(conn, &wanted)?.into_iter().map(|d| d.filter(|d| !own(d))));
    let all: Vec<&CatalogueRelease> = releases.iter().copied().chain(copies.iter().map(|(c, _)| c)).collect();
    place::by_place(&all, &mut dirs, roots, sources, albums);
    Ok(dirs
        .drain(..)
        .skip(releases.len())
        .zip(&copies)
        .filter_map(|(dir, (_, into))| Some((dir.filter(|d| !own(d))?, (*into).clone())))
        .collect())
}

struct Track {
    id: i64,
    title: String,
    no: Option<i64>,
    disc: i64,
    length: Option<f64>,
    video: bool,
    playable: bool,
}

fn tracks(conn: &Connection, album: i64) -> rusqlite::Result<Vec<Track>> {
    conn.prepare(
        "SELECT id, title, track_no, disc_no, duration, is_video, playable, path
           FROM tracks WHERE album_id = ?1 ORDER BY path",
    )?
    .query_map(params![album], |r| {
        let mut title: String = r.get(1)?;
        if title.trim().is_empty() {
            let path: String = r.get(7)?;
            let stem = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned());
            title = split_number(&stem.unwrap_or_default()).2.to_string();
        }
        Ok(Track {
            id: r.get(0)?,
            title,
            no: r.get(2)?,
            // Bandcamp leaves out the disc of a single one; Apple writes 1.
            disc: r.get::<_, Option<i64>>(3)?.unwrap_or(1),
            length: r.get::<_, Option<f64>>(4)?.filter(|d| *d > 0.0),
            video: r.get(5)?,
            playable: r.get(6)?,
        })
    })?
    .collect()
}

/// Whether the album's `have` makes the copy's `t` unneeded. When in doubt it
/// doesn't: a track shown twice is better than one that can't be found.
fn stands_for(have: &Track, t: &Track, same_number_only: bool) -> bool {
    if have.video != t.video || (t.playable && !have.playable) {
        return false;
    }
    let numbered = have.no.is_some() && have.no == t.no && have.disc == t.disc;
    if same_number_only && !numbered {
        return false;
    }
    let titled = alike(&have.title, &t.title);
    match have.length.zip(t.length).map(|(a, b)| (a - b).abs()) {
        Some(d) => (titled && d <= SAME_LENGTH) || (numbered && d <= SAME_NUMBERED),
        None => titled && numbered,
    }
}

/// No album is a copy of another. Before ids are handed out afresh, as well as
/// before each join.
pub fn clear(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute("UPDATE albums SET merged_into = NULL WHERE merged_into IS NOT NULL", [])?;
    conn.execute("UPDATE tracks SET spare = 0 WHERE spare <> 0", [])?;
    Ok(())
}

/// Replace what is joined with these (copy, release) folders.
pub fn join(conn: &Connection, pairs: &[(String, String)]) -> rusqlite::Result<()> {
    clear(conn)?;
    let id = |dir: &str| conn.query_row("SELECT id FROM albums WHERE dir = ?1", params![dir], |r| r.get::<_, i64>(0));
    // What each album shows so far: its own, then what earlier copies added.
    let mut shown: BTreeMap<i64, Vec<Track>> = BTreeMap::new();
    for (copy, into) in pairs {
        let (copy, into) = (id(copy)?, id(into)?);
        let have = match shown.entry(into) {
            std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::btree_map::Entry::Vacant(e) => e.insert(tracks(conn, into)?),
        };
        let mut left = tracks(conn, copy)?;
        // Each track stands for one of the copy's at most, the one with its
        // number first, so that two called "Untitled" stay two.
        let mut used = vec![false; have.len()];
        for same_number_only in [true, false] {
            let mut rest = Vec::new();
            for t in left {
                match (0..have.len()).find(|&i| !used[i] && stands_for(&have[i], &t, same_number_only)) {
                    Some(i) => {
                        used[i] = true;
                        conn.execute("UPDATE tracks SET spare = 1 WHERE id = ?1", params![t.id])?;
                    }
                    None => rest.push(t),
                }
            }
            left = rest;
        }
        have.extend(left);
        conn.execute("UPDATE albums SET merged_into = ?1 WHERE id = ?2", params![into, copy])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
