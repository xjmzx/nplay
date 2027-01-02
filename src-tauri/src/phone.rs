//! The Phone window: which music is on a phone (nref
//! docs/device-sync-plan.md, steps 8a, 8c and 8d). How it is reached is
//! store.rs's business.
//!
//! nplay removes only what it put there, all of it in its own folder.
//! `.nplay.json` there lists that, written before the first byte of an album is copied. Each
//! file is copied under another name and renamed once whole, so a copy that was
//! cut off never looks like a track.
//!
//! A release or track is put there by hand, and stays until it is taken off. A
//! playlist or collection is followed: what it holds now is what it brings. A
//! file goes only when nobody wants it any more.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::store::{plain, Store, HAND, MUSIC, NEW, PART, STOPPED};

const LIST: &str = ".nplay.json";
const KIND: &str = "nplay-phone";
/// 2 since it has `follows`. An older nplay would lose them, so it refuses.
const FORMAT: u32 = 2;
/// Never fill a phone to the brim.
const SPARE: u64 = 200 * 1024 * 1024;

/// One file of an album: where it goes inside the music folder, and its size.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Put {
    pub path: String,
    pub size: u64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct List {
    kind: String,
    version: u32,
    /// By the album's folder inside the music folder.
    albums: BTreeMap<String, Vec<Put>>,
    /// Of those files, the ones only a playlist or collection wants.
    unpicked: BTreeSet<String>,
    follows: Vec<Follow>,
}

/// A playlist or collection whose music is kept on the phone.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Follow {
    /// "playlist" or "collection".
    pub kind: String,
    /// The playlist's file, or ndisc's number for the collection.
    pub id: String,
    pub name: String,
    /// What it wanted at the last sync, for when it can't be read.
    files: BTreeSet<String>,
}

impl Follow {
    pub fn new(kind: &str, id: &str, name: &str) -> Self {
        Follow { kind: kind.into(), id: id.into(), name: name.into(), files: BTreeSet::new() }
    }
    fn is(&self, o: &Follow) -> bool {
        self.kind == o.kind && self.id == o.id
    }
}

/// An album on the computer, or some tracks of one, ready to go.
#[derive(Clone, Debug, Default)]
pub struct Album {
    /// Its folder on the phone.
    pub rel: String,
    pub files: Vec<(PathBuf, Put)>,
    /// Places of files that can't be read now, such as on a drive that isn't
    /// mounted. Not copied, and not taken off the phone either.
    pub absent: Vec<String>,
    /// All of it, rather than some tracks.
    pub whole: bool,
}

/// One followed, and what it holds now. `None` if that can't be told.
pub struct Asked {
    pub follow: Follow,
    pub albums: Option<Vec<Album>>,
    /// Its tracks that aren't in the library.
    pub missing: usize,
}

/// What is to be on the phone.
#[derive(Default)]
pub struct Choice {
    /// By hand, each under the name the window knows it by. `None` for one that
    /// isn't in the library.
    pub add: Vec<(String, Option<Album>)>,
    /// Albums put there by hand to take off.
    pub remove: Vec<String>,
    /// All of those followed from now on.
    pub follows: Vec<Asked>,
}

#[derive(Serialize, Default, Debug, PartialEq, Clone, Copy)]
pub struct Sum {
    pub tracks: usize,
    pub bytes: u64,
}

impl Sum {
    fn add(&mut self, path: &str, bytes: u64) {
        self.tracks += usize::from(crate::is_audio(Path::new(path)));
        self.bytes += bytes;
    }
}

#[derive(Serialize, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct OnPhone {
    pub rel: String,
    /// Audio files there.
    pub tracks: usize,
    pub bytes: u64,
    /// nplay put it there, so nplay may remove it.
    pub ours: bool,
    /// Files of it that never arrived.
    pub missing: usize,
    /// Some of it was put there by hand, and isn't only followed.
    pub picked: bool,
    /// The playlists and collections that want some of it.
    pub wanted_by: Vec<String>,
    /// Tracks of it that will go.
    pub going: usize,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub dir: String,
    /// Its folder on the phone.
    pub rel: String,
    /// Still to copy.
    pub bytes: u64,
    /// "add", or why not: "there", "stays" (there for a playlist, and now by
    /// itself), "yours" (copied by hand) or "gone" (not in the library, or its
    /// files aren't there now).
    pub what: &'static str,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Followed {
    pub kind: String,
    pub id: String,
    pub name: String,
    /// It can't be read here now, so its music stays as it is.
    pub lost: bool,
    pub tracks: usize,
    pub missing: usize,
    pub add: Sum,
    pub remove: Sum,
}

/// What Sync would do.
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub albums: Vec<OnPhone>,
    pub wanted: Vec<Wanted>,
    pub follows: Vec<Followed>,
    pub add: Sum,
    pub remove: Sum,
    /// There is something to do, if only to remember.
    pub changes: bool,
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    /// Tracks.
    pub added: usize,
    pub removed: usize,
    /// Files left alone: they are no longer the ones nplay put there.
    pub kept: usize,
    pub stopped: bool,
}

/// The phone's storage, as the desktop shows it over the cable.
pub enum Cable {
    None,
    /// Plugged in, but it shares no files: locked, or only charging.
    Closed,
    Open(PathBuf),
}

/// `mounts` is where GNOME puts what it opens.
pub fn find(mounts: &Path) -> Cable {
    let Ok(found) = fs::read_dir(mounts) else { return Cable::None };
    let mut phones: Vec<PathBuf> = found
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("mtp"))
        .map(|e| e.path())
        .collect();
    phones.sort();
    let any = !phones.is_empty();
    let mut stores: Vec<PathBuf> = phones
        .iter()
        .filter_map(|p| fs::read_dir(p).ok())
        .flat_map(|d| d.flatten().map(|e| e.path()))
        .collect();
    stores.sort();
    // An SD card comes as a second store: the one with a music folder first.
    match stores.into_iter().find(|s| s.join(HAND).is_dir()) {
        Some(s) => Cable::Open(s),
        None if any => Cable::Closed,
        None => Cable::None,
    }
}

/// Android keeps to what a memory card allows in a name.
fn clean(part: &str) -> String {
    let s: String = part
        .nfc()
        .map(|c| if c.is_control() || r#":?"*<>|\"#.contains(c) { '_' } else { c })
        .collect();
    let end = s.trim_end_matches(['.', ' ']).len();
    format!("{}{}", &s[..end], "_".repeat(s.len() - end))
}

/// The place inside the phone's music folder for a path inside a library folder.
pub fn place(inside: &Path) -> String {
    let parts: Vec<String> = inside
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(clean(&s.to_string_lossy())),
            _ => None,
        })
        .collect();
    parts.join("/")
}

/// The phone's storage ignores case.
pub fn key(rel: &str) -> String {
    rel.nfc().collect::<String>().to_lowercase()
}

/// The place in the storage of a path from the list. That is a file on a phone,
/// so it may say anything: only ever one inside nplay's music.
fn at(rel: &str) -> Option<String> {
    plain(rel).then(|| format!("{MUSIC}/{rel}"))
}

fn read_list(store: &dyn Store) -> Result<List, String> {
    let main = format!("{MUSIC}/{LIST}");
    // Cut off between the two steps of a save: the new one is whole.
    let text = match store.read(&main)? {
        Some(t) => t,
        None => match store.read(&format!("{main}{NEW}"))? {
            Some(t) => t,
            None => return Ok(List::default()),
        },
    };
    match serde_json::from_slice::<List>(&text) {
        Ok(l) if l.kind == KIND && l.version <= FORMAT => Ok(l),
        Ok(l) if l.kind == KIND => Err("a newer nplay manages this phone".into()),
        _ => Err(format!("nplay's list on the phone ({LIST}) can't be read, so nothing was changed")),
    }
}

fn write_list(store: &dyn Store, list: &mut List) -> Result<(), String> {
    list.kind = KIND.into();
    list.version = FORMAT;
    let main = format!("{MUSIC}/{LIST}");
    // Nothing of nplay's left: no list either.
    if list.albums.is_empty() && list.follows.is_empty() {
        store.remove(&format!("{main}{NEW}"))?;
        return store.remove(&main);
    }
    store.write(&main, &serde_json::to_vec(list).map_err(|e| e.to_string())?)
}

/// The phone as it was when it was read.
#[derive(Clone)]
pub struct Phone {
    /// The store it was read from.
    pub id: String,
    list: List,
    /// Every file, by its key: its path and size. One in the phone's own music
    /// folder is at the same place as nplay's would be.
    there: BTreeMap<String, (String, u64)>,
}

/// What a choice comes to.
struct Plan {
    /// Only the files still to copy.
    copy: Vec<Album>,
    /// nplay's own that nobody wants, by album.
    drop: BTreeMap<String, Vec<Put>>,
    picked: BTreeSet<String>,
    follows: Vec<Follow>,
}

impl Phone {
    pub fn read(store: &dyn Store) -> Result<Self, String> {
        let list = read_list(store)?;
        let mut there = BTreeMap::new();
        for dir in [HAND, MUSIC] {
            there.extend(store.list(dir)?.into_iter().map(|(p, s)| (key(&p), (p, s))));
        }
        Ok(Phone { id: store.id(), list, there })
    }

    /// Those followed on it now.
    pub fn follows(&self) -> &[Follow] {
        &self.list.follows
    }

    fn has(&self, p: &Put) -> bool {
        self.there.get(&key(&p.path)).is_some_and(|(_, s)| *s == p.size)
    }

    fn ours(&self) -> BTreeSet<String> {
        self.list.albums.values().flatten().map(|p| key(&p.path)).collect()
    }

    /// Copied there by hand, so not nplay's to touch.
    fn yours(&self, ours: &BTreeSet<String>, a: &Album) -> bool {
        let hand = |p: &Put| self.there.contains_key(&key(&p.path)) && !ours.contains(&key(&p.path));
        if a.whole {
            !self.list.albums.keys().any(|r| key(r) == key(&a.rel)) && a.files.iter().any(|(_, p)| hand(p))
        } else {
            a.files.iter().filter(|(_, p)| crate::is_audio(Path::new(&p.path))).all(|(_, p)| hand(p))
        }
    }

    fn plan(&self, c: &Choice) -> Plan {
        let ours = self.ours();
        let free = |k: &String| ours.contains(k) || !self.there.contains_key(k);
        let gone: BTreeSet<String> = c.remove.iter().map(|r| key(r)).collect();
        let mut picked: BTreeSet<String> = self
            .list
            .albums
            .iter()
            .filter(|(r, _)| !gone.contains(&key(r)))
            .flat_map(|(_, puts)| puts.iter().map(|p| key(&p.path)))
            .filter(|k| !self.list.unpicked.contains(k))
            .collect();
        let mut from: Vec<&Album> = Vec::new();
        for a in c.add.iter().filter_map(|(_, a)| a.as_ref()).filter(|a| !self.yours(&ours, a)) {
            picked.extend(a.files.iter().map(|(_, p)| key(&p.path)).filter(free));
            from.push(a);
        }
        let follows: Vec<Follow> = c
            .follows
            .iter()
            .map(|f| {
                let files = match &f.albums {
                    Some(albums) => {
                        from.extend(albums);
                        albums
                            .iter()
                            .flat_map(|a| a.files.iter().map(|(_, p)| key(&p.path)).chain(a.absent.iter().map(|p| key(p))))
                            .filter(free)
                            .collect()
                    }
                    None => self.list.follows.iter().find(|o| o.is(&f.follow)).map(|o| o.files.clone()).unwrap_or_default(),
                };
                Follow { files, ..f.follow.clone() }
            })
            .collect();

        let mut copy: Vec<Album> = Vec::new();
        let mut at: BTreeMap<String, usize> = BTreeMap::new();
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for a in from {
            for (path, p) in &a.files {
                let k = key(&p.path);
                if self.has(p) || !free(&k) || !seen.insert(k) {
                    continue;
                }
                let i = *at.entry(key(&a.rel)).or_insert_with(|| {
                    copy.push(Album { rel: a.rel.clone(), ..Default::default() });
                    copy.len() - 1
                });
                copy[i].files.push((path.clone(), p.clone()));
            }
        }
        let mut drop: BTreeMap<String, Vec<Put>> = BTreeMap::new();
        for (rel, puts) in &self.list.albums {
            for p in puts {
                let k = key(&p.path);
                if !picked.contains(&k) && !follows.iter().any(|f| f.files.contains(&k)) {
                    drop.entry(rel.clone()).or_default().push(p.clone());
                }
            }
        }
        Plan { copy, drop, picked, follows }
    }

    pub fn look(&self, c: &Choice) -> Look {
        let plan = self.plan(c);
        let mut out = Look::default();
        let copying: BTreeMap<String, &Put> = plan.copy.iter().flat_map(|a| &a.files).map(|(_, p)| (key(&p.path), p)).collect();
        let dropping: BTreeMap<String, &Put> = plan.drop.values().flatten().map(|p| (key(&p.path), p)).collect();
        copying.values().for_each(|p| out.add.add(&p.path, p.size));
        dropping.values().filter(|p| self.has(p)).for_each(|p| out.remove.add(&p.path, p.size));

        for (a, f) in c.follows.iter().zip(&plan.follows) {
            let before = self.list.follows.iter().find(|o| o.is(f)).map(|o| o.files.clone()).unwrap_or_default();
            let mut row = Followed {
                kind: f.kind.clone(),
                id: f.id.clone(),
                name: f.name.clone(),
                lost: a.albums.is_none(),
                tracks: f.files.iter().filter(|k| crate::is_audio(Path::new(k))).count(),
                missing: a.missing,
                add: Sum::default(),
                remove: Sum::default(),
            };
            f.files.iter().filter_map(|k| copying.get(k)).for_each(|p| row.add.add(&p.path, p.size));
            before.difference(&f.files).filter_map(|k| dropping.get(k)).filter(|p| self.has(p)).for_each(|p| row.remove.add(&p.path, p.size));
            out.follows.push(row);
        }

        let same = |a: &[Follow], b: &[Follow]| a.len() == b.len() && a.iter().all(|x| b.contains(x));
        let was: BTreeSet<String> = self.ours().difference(&self.list.unpicked).cloned().collect();
        out.changes = !plan.copy.is_empty() || !plan.drop.is_empty() || !same(&plan.follows, &self.list.follows) || was != plan.picked;

        let ours = self.ours();
        out.wanted = c
            .add
            .iter()
            .map(|(dir, a)| {
                let Some(a) = a else { return Wanted { dir: dir.clone(), rel: String::new(), bytes: 0, what: "gone" } };
                let bytes: u64 = a.files.iter().filter(|(_, p)| !self.has(p)).map(|(_, p)| p.size).sum();
                let what = if self.yours(&ours, a) {
                    "yours"
                } else if bytes > 0 {
                    "add"
                } else if a.files.iter().any(|(_, p)| self.list.unpicked.contains(&key(&p.path))) {
                    "stays"
                } else {
                    "there"
                };
                Wanted { dir: dir.clone(), rel: a.rel.clone(), bytes, what }
            })
            .collect();
        out.albums = self.albums(&plan, &dropping);
        out
    }

    fn albums(&self, plan: &Plan, dropping: &BTreeMap<String, &Put>) -> Vec<OnPhone> {
        let mut out = Vec::new();
        for (rel, puts) in &self.list.albums {
            let mut a = OnPhone { rel: rel.clone(), ours: true, ..Default::default() };
            for p in puts {
                let k = key(&p.path);
                let Some((_, size)) = self.there.get(&k) else {
                    a.missing += 1;
                    continue;
                };
                let audio = usize::from(crate::is_audio(Path::new(&p.path)));
                a.bytes += size;
                a.tracks += audio;
                a.going += if dropping.contains_key(&k) { audio } else { 0 };
                a.picked |= !self.list.unpicked.contains(&k);
                for f in plan.follows.iter().filter(|f| f.files.contains(&k)) {
                    if !a.wanted_by.contains(&f.name) {
                        a.wanted_by.push(f.name.clone());
                    }
                }
            }
            // All gone: removed on the phone itself.
            if a.missing < puts.len() {
                out.push(a);
            }
        }
        let ours = self.ours();
        let mut hand: BTreeMap<String, OnPhone> = BTreeMap::new();
        for (k, (path, bytes)) in &self.there {
            if ours.contains(k) || !crate::is_audio(Path::new(path)) {
                continue;
            }
            let rel = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            let a = hand.entry(rel.clone()).or_insert(OnPhone { rel, ..Default::default() });
            a.tracks += 1;
            a.bytes += bytes;
        }
        out.extend(hand.into_values());
        out.sort_by_key(|a| key(&a.rel));
        out
    }
}

/// Gives how many tracks went, and how many files were left alone.
fn remove_files(store: &dyn Store, puts: &[Put]) -> Result<(usize, usize), String> {
    let (mut went, mut kept) = (0, 0);
    let mut dirs = BTreeSet::new();
    for p in puts {
        let Some(path) = at(&p.path) else { continue };
        store.remove(&format!("{path}{PART}"))?;
        match store.size(&path)? {
            Some(s) if s == p.size => {
                store.remove(&path)?;
                went += usize::from(crate::is_audio(Path::new(&path)));
            }
            Some(_) => kept += 1,
            None => {}
        }
        dirs.extend(path.rsplit_once('/').map(|(d, _)| d.to_string()));
    }
    // The deepest first.
    for d in dirs.iter().rev() {
        store.tidy(d, MUSIC)?;
    }
    Ok((went, kept))
}

/// Remove, then add. `step` is told of every stretch copied, with the album's
/// folder, and says whether to go on.
pub fn sync(
    store: &dyn Store,
    phone: Phone,
    free: Option<u64>,
    choice: &Choice,
    step: &mut dyn FnMut(&str, u64) -> bool,
) -> Result<Done, String> {
    // One that is to go isn't added again.
    if choice.add.iter().filter_map(|(_, a)| a.as_ref()).any(|a| choice.remove.iter().any(|r| key(r) == key(&a.rel))) {
        return Err("The same album is to be added and removed.".into());
    }
    let plan = phone.plan(choice);
    let mut done = Done::default();

    // Said before anything is touched.
    let need: u64 = plan.copy.iter().flat_map(|a| &a.files).map(|(_, p)| p.size).sum();
    let freed: u64 = plan.drop.values().flatten().filter(|p| phone.has(p)).map(|p| p.size).sum();
    if need > 0 && free.is_some_and(|f| need + SPARE > f + freed) {
        return Err("There isn't enough room on the phone for that. Nothing was changed.".into());
    }

    let Phone { mut list, there, .. } = phone;
    let picked = plan.picked;
    let write = |list: &mut List| {
        list.unpicked = list.albums.values().flatten().map(|p| key(&p.path)).filter(|k| !picked.contains(k)).collect();
        write_list(store, list)
    };
    // First, so that what a cut-off sync leaves is finished by the next.
    if !list.albums.is_empty() || !plan.follows.is_empty() {
        list.follows = plan.follows;
        write(&mut list)?;
    }

    for (rel, puts) in &plan.drop {
        let (went, kept) = remove_files(store, puts)?;
        done.removed += went;
        done.kept += kept;
        if let Some(left) = list.albums.get_mut(rel) {
            left.retain(|p| !puts.contains(p));
            if left.is_empty() {
                list.albums.remove(rel);
            }
        }
        write(&mut list)?;
    }

    for a in &plan.copy {
        if !step(&a.rel, 0) {
            done.stopped = true;
            return Ok(done);
        }
        // What is there of it already stays listed.
        let mut puts: Vec<Put> = a.files.iter().map(|(_, p)| p.clone()).collect();
        let known = list.albums.keys().find(|r| key(r) == key(&a.rel)).cloned();
        if let Some(old) = known.and_then(|r| list.albums.remove(&r)) {
            let now: BTreeSet<String> = puts.iter().map(|p| key(&p.path)).collect();
            puts.extend(old.into_iter().filter(|p| !now.contains(&key(&p.path)) && there.contains_key(&key(&p.path))));
        }
        list.albums.insert(a.rel.clone(), puts);
        write(&mut list)?;
        for (from, p) in &a.files {
            let to = at(&p.path).ok_or_else(|| format!("not a place on the phone: {}", p.path))?;
            match store.put(from, &to, p.size, &mut |n| step(&a.rel, n)) {
                Ok(()) => done.added += usize::from(crate::is_audio(from)),
                Err(e) if e == STOPPED => {
                    done.stopped = true;
                    return Ok(done);
                }
                Err(e) => return Err(e),
            }
        }
    }
    Ok(done)
}

#[cfg(test)]
#[path = "phone_tests.rs"]
mod tests;
